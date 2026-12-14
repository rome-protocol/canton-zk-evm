// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Support for the frame transaction tests: a small chain (an in-memory state), the EVM the guest builds for a block, frame
//! transactions made from their frames and signed with real ML-DSA keys, and a few hand-assembled contracts. Nothing here is
//! the code under test: the expected values in the tests are written out from the EIP and from Osaka's gas schedule.
#![allow(dead_code)]

use alloy_evm::{Evm, EvmEnv, EvmFactory};
use alloy_primitives::{keccak256, Address, Bytes, B256, U256};
use guest_reth::frame::{
    run::FrameOutcome,
    tx::{keccak_parts, FrameTransaction},
    OstiaGuestFactory,
};
use libcrux_ml_dsa::{ml_dsa_65, ml_dsa_87};
use ostia_frames::{encode, encoded_len, sig_hash, Frame, FrameTx, Mode, RuleEntry, Settings};
use revm::{
    bytecode::Bytecode,
    context::{BlockEnv, CfgEnv},
    context_interface::result::{EVMError, InvalidTransaction},
    database::CacheDB,
    database_interface::EmptyDB,
    primitives::hardfork::SpecId,
    state::AccountInfo,
    DatabaseCommit,
};

/// The time the first rule set starts, and the time `0x14` is served from.
pub const T: u64 = 1_000;
pub const CHAIN_ID: u64 = 770_101;
pub const BASE_FEE: u64 = 7;
pub const COINBASE: Address = Address::new([0xc0; 20]);

pub fn mldsa_settings() -> ostia_mldsa::Settings {
    ostia_mldsa::Settings {
        time: 0,
        base44: 39_168,
        base65: 65_720,
        per_word: 42,
        l87: Some(ostia_mldsa::Level87 { time87: 0, base87: 112_000 }),
    }
}

pub fn frame_settings() -> Settings {
    let entry = RuleEntry { rev: 1, time: T, gas: [Some(66_200), Some(112_600), None] };
    let blank = RuleEntry { rev: 0, time: 0, gas: [None; 3] };
    Settings { len: 1, entries: [entry, blank, blank, blank] }
}

pub fn factory() -> OstiaGuestFactory {
    OstiaGuestFactory::new(Some(mldsa_settings())).with_frames(Some(frame_settings()))
}

/// A rule set 2 that holds `0x7713` only, from `T`.
pub fn factory_without_87() -> OstiaGuestFactory {
    let entry = RuleEntry { rev: 2, time: T, gas: [Some(66_200), None, None] };
    let blank = RuleEntry { rev: 0, time: 0, gas: [None; 3] };
    OstiaGuestFactory::new(Some(mldsa_settings())).with_frames(Some(Settings { len: 1, entries: [entry, blank, blank, blank] }))
}

pub fn env_at(timestamp: u64) -> EvmEnv {
    let mut cfg = CfgEnv::new().with_chain_id(CHAIN_ID).with_spec_and_mainnet_gas_params(SpecId::OSAKA);
    cfg.tx_gas_limit_cap = Some(16_777_216);
    let block = BlockEnv {
        number: U256::from(100),
        beneficiary: COINBASE,
        timestamp: U256::from(timestamp),
        gas_limit: 30_000_000,
        basefee: BASE_FEE,
        ..Default::default()
    };
    EvmEnv { cfg_env: cfg, block_env: block }
}

pub fn addr(b: u8) -> Address {
    Address::new([b; 20])
}

/// The state of the chain between transactions.
#[derive(Clone, Default)]
pub struct Chain {
    pub db: CacheDB<EmptyDB>,
}

impl Chain {
    pub fn new() -> Self {
        Self::default()
    }

    /// An account with a balance, a nonce and code.
    pub fn account(&mut self, a: Address, nonce: u64, balance: u128, code: &[u8]) {
        let code = if code.is_empty() { None } else { Some(Bytecode::new_legacy(Bytes::copy_from_slice(code))) };
        let mut info = AccountInfo { balance: U256::from(balance), nonce, ..Default::default() };
        if let Some(c) = code {
            info.code_hash = c.hash_slow();
            info.code = Some(c);
        }
        self.db.insert_account_info(a, info);
    }

    /// An account whose code is an EIP-7702 delegation to `to`.
    pub fn delegated(&mut self, a: Address, to: Address, balance: u128) {
        let code = Bytecode::new_eip7702(to);
        let info = AccountInfo { balance: U256::from(balance), nonce: 1, code_hash: code.hash_slow(), code: Some(code), ..Default::default() };
        self.db.insert_account_info(a, info);
    }

    pub fn set_storage(&mut self, a: Address, slot: u64, v: u64) {
        self.db.insert_account_storage(a, U256::from(slot), U256::from(v)).unwrap();
    }

    /// A transaction of the types the guest already ran, on the guest's EVM at a block time: its result and its state changes.
    pub fn stock(&mut self, timestamp: u64, tx: revm::context::TxEnv) -> revm::context_interface::result::ResultAndState {
        let mut evm = factory().create_evm(self.db.clone(), env_at(timestamp));
        evm.transact_raw(tx).expect("a transaction the stock handler runs")
    }

    pub fn balance(&mut self, a: Address) -> U256 {
        use revm::Database;
        self.db.basic(a).unwrap().map(|i| i.balance).unwrap_or_default()
    }

    pub fn nonce(&mut self, a: Address) -> u64 {
        use revm::Database;
        self.db.basic(a).unwrap().map(|i| i.nonce).unwrap_or_default()
    }

    pub fn storage(&mut self, a: Address, slot: u64) -> U256 {
        use revm::Database;
        self.db.storage(a, U256::from(slot)).unwrap()
    }

    /// Runs a frame transaction at a block time, as the next transaction of a block that has used `block_gas_used`, and commits
    /// its state; the invalid-transaction text if it is refused.
    pub fn run_at(&mut self, timestamp: u64, tx: &Tx, block_gas_used: u64) -> Result<FrameOutcome, String> {
        self.run_with(&factory(), timestamp, tx, block_gas_used)
    }

    /// The same under the rules of the given factory.
    pub fn run_with(&mut self, f: &OstiaGuestFactory, timestamp: u64, tx: &Tx, block_gas_used: u64) -> Result<FrameOutcome, String> {
        let ftx = FrameTransaction::new(Bytes::from(tx.encode()));
        let mut evm = f.create_evm(self.db.clone(), env_at(timestamp));
        match evm.transact_frame_tx(&ftx, tx.sender, block_gas_used) {
            Ok(out) => {
                let mut db = evm.into_db();
                db.commit(out.result.state.clone());
                self.db = db;
                Ok(out)
            }
            Err(EVMError::Transaction(InvalidTransaction::Str(s))) => Err(s.to_string()),
            Err(e) => panic!("not a rule's refusal: {e:?}"),
        }
    }

    /// At a time when the first rule set is in force.
    pub fn run(&mut self, tx: &Tx) -> Result<FrameOutcome, String> {
        self.run_at(T, tx, 0)
    }
}

/// One frame of a transaction, owning its data.
#[derive(Clone, Debug)]
pub struct F {
    pub mode: Mode,
    pub flags: u8,
    pub target: Option<Address>,
    pub exec: u64,
    pub value: u64,
    pub data: Vec<u8>,
}

impl F {
    pub fn new(mode: Mode, flags: u8, target: Option<Address>, exec: u64, data: &[u8]) -> Self {
        Self { mode, flags, target, exec, value: 0, data: data.to_vec() }
    }

    /// A VERIFY frame of the sender, approving execution and payment.
    pub fn verify() -> Self {
        Self::new(Mode::Verify, 3, None, 100_000, &[])
    }

    /// A SENDER frame calling `target`.
    pub fn call(target: Address, exec: u64) -> Self {
        Self::new(Mode::Sender, 0, Some(target), exec, &[])
    }

    /// The same, by any address.
    pub fn call_to(target: Address, exec: u64) -> Self {
        Self::call(target, exec)
    }

    pub fn with_value(mut self, v: u64) -> Self {
        self.value = v;
        self
    }

    pub fn with_flags(mut self, f: u8) -> Self {
        self.flags = f;
        self
    }
}

#[derive(Clone, Debug)]
pub struct Tx {
    pub chain_id: u64,
    pub nonce: u64,
    pub sender: Address,
    pub frames: Vec<F>,
    pub max_fee: u128,
    pub tip: u128,
    /// Blob hash bytes (33 bytes each), for the profile's refusal of blobs.
    pub blob_raw: Vec<u8>,
    pub state_limit: u64,
}

impl Tx {
    pub fn new(sender: Address, nonce: u64, frames: Vec<F>) -> Self {
        Self { chain_id: CHAIN_ID, nonce, sender, frames, max_fee: 1_000_000_000_000, tip: 2, blob_raw: vec![], state_limit: 0 }
    }

    pub fn encode(&self) -> Vec<u8> {
        self.with_core(|t| {
            let mut out = vec![0u8; encoded_len(t)];
            let n = encode(t, &mut out).expect("a tx that encodes");
            out.truncate(n);
            out
        })
    }

    pub fn sig_hash(&self) -> [u8; 32] {
        self.with_core(|t| sig_hash(t, keccak_parts).expect("a sig hash"))
    }

    fn with_core<R>(&self, f: impl FnOnce(&FrameTx<'_>) -> R) -> R {
        let mut core = FrameTx::new(ostia_frames::U256::from_u64(self.chain_id), self.nonce, self.sender.0 .0);
        for (i, fr) in self.frames.iter().enumerate() {
            core.frames[i] = Frame {
                mode: fr.mode,
                flags: fr.flags,
                target: fr.target.map(|a| a.0 .0),
                exec_limit: fr.exec,
                state_limit: self.state_limit,
                value: ostia_frames::U256::from_u64(fr.value),
                data: &fr.data,
            };
        }
        core.n_frames = self.frames.len();
        core.max_fee = u128_core(self.max_fee);
        core.max_priority_fee_per_gas = u128_core(self.tip);
        core.blob_count = self.blob_raw.len() / 33;
        core.blob_raw = &self.blob_raw;
        f(&core)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    L65,
    L87,
}

impl Level {
    pub fn verifier(self) -> Address {
        match self {
            Level::L65 => Address::new(hex7713()),
            Level::L87 => Address::new(hex7714()),
        }
    }

    pub fn gas(self) -> u64 {
        match self {
            Level::L65 => 66_200,
            Level::L87 => 112_600,
        }
    }

    /// The proof frame's limit: the verifier's gas and the warm access of 100.
    pub fn limit(self) -> u64 {
        self.gas() + 100
    }

    pub fn proof_len(self) -> usize {
        match self {
            Level::L65 => 5_261,
            Level::L87 => 7_219,
        }
    }

    pub fn pk_len(self) -> usize {
        match self {
            Level::L65 => 1_952,
            Level::L87 => 2_592,
        }
    }
}

fn hex7713() -> [u8; 20] {
    let mut a = [0u8; 20];
    a[18] = 0x77;
    a[19] = 0x13;
    a
}

fn hex7714() -> [u8; 20] {
    let mut a = [0u8; 20];
    a[18] = 0x77;
    a[19] = 0x14;
    a
}

/// An ML-DSA key.
pub struct Pq {
    pub level: Level,
    pub pk: Vec<u8>,
    sk65: Option<ml_dsa_65::MLDSA65SigningKey>,
    sk87: Option<ml_dsa_87::MLDSA87SigningKey>,
}

impl Pq {
    pub fn new(level: Level, seed: u8) -> Self {
        match level {
            Level::L65 => {
                let kp = ml_dsa_65::generate_key_pair([seed; 32]);
                Self { level, pk: kp.verification_key.as_ref().to_vec(), sk65: Some(kp.signing_key), sk87: None }
            }
            Level::L87 => {
                let kp = ml_dsa_87::generate_key_pair([seed; 32]);
                Self { level, pk: kp.verification_key.as_ref().to_vec(), sk65: None, sk87: Some(kp.signing_key) }
            }
        }
    }

    pub fn key_hash(&self) -> B256 {
        keccak256(&self.pk)
    }

    pub fn sign(&self, msg: &[u8]) -> Vec<u8> {
        match self.level {
            Level::L65 => ml_dsa_65::sign(self.sk65.as_ref().unwrap(), msg, b"", [7u8; 32]).unwrap().as_ref().to_vec(),
            Level::L87 => ml_dsa_87::sign(self.sk87.as_ref().unwrap(), msg, b"", [7u8; 32]).unwrap().as_ref().to_vec(),
        }
    }

    /// The data of a proof frame, `key || 0 || pk || signature` over the signature hash of `tx`, which has the proof frame at `idx`
    /// with placeholder bytes of the right length (the hash does not cover them).
    pub fn proof_data(&self, tx: &Tx, idx: usize) -> Vec<u8> {
        let mut tx = tx.clone();
        let mut d = self.key_hash().to_vec();
        d.extend_from_slice(&[0u8; 32]);
        d.extend_from_slice(&vec![0u8; self.level.proof_len()]);
        tx.frames[idx].data = d;
        let msg = tx.sig_hash();
        let mut d = self.key_hash().to_vec();
        d.extend_from_slice(&[0u8; 32]);
        d.extend_from_slice(&self.pk);
        d.extend_from_slice(&self.sign(&msg));
        d
    }
}

fn u128_core(v: u128) -> ostia_frames::U256 {
    let mut w = [0u8; 32];
    w[16..].copy_from_slice(&v.to_be_bytes());
    ostia_frames::U256::from_be_bytes(&w)
}

/// A leading proof frame (a placeholder: `sign` fills it).
pub fn proof_frame(level: Level) -> F {
    F::new(Mode::Proof, 0, Some(level.verifier()), level.limit(), &[])
}

/// Fills in the proof frame at `idx`.
pub fn sign(tx: &mut Tx, pq: &Pq, idx: usize) {
    tx.frames[idx].data = pq.proof_data(tx, idx);
}

/// The test account: approves a VERIFY frame only on a claim `(verifier, key hash, signature hash)` that the transaction proves, with
/// the scope the frame's flags allow. Straight-line, as the real one will be.
pub fn account_code(level: Level, key_hash: B256) -> Vec<u8> {
    let mut c = vec![];
    c.extend_from_slice(&[0x60, 0x08, 0xb0]); // PUSH1 8, TXPARAM: the signature hash
    c.push(0x7f); // PUSH32 key hash
    c.extend_from_slice(key_hash.as_slice());
    c.push(0x61); // PUSH2 verifier
    c.extend_from_slice(&level.verifier().0 .0[18..]);
    c.push(0xb4); // HASCLAIM
    c.push(0x15); // ISZERO
    let jump_at = c.len();
    c.extend_from_slice(&[0x60, 0x00, 0x57]); // PUSH1 dest, JUMPI (dest patched)
    // The scope the frame's flags allow: FRAMEPARAM(current index, 6).
    c.extend_from_slice(&[0x60, 0x06, 0x60, 0x0a, 0xb0, 0xb3]); // PUSH1 6 (param), PUSH1 0xa, TXPARAM (the index), FRAMEPARAM
    c.extend_from_slice(&[0x60, 0x00, 0x60, 0x00]); // PUSH1 0 (length), PUSH1 0 (offset)
    c.push(0xaa); // APPROVE (offset on top, then length, then scope)
    let dest = c.len();
    c.extend_from_slice(&[0x5b, 0x60, 0x00, 0x60, 0x00, 0xfd]); // JUMPDEST, PUSH1 0, PUSH1 0, REVERT
    c[jump_at + 1] = dest as u8;
    c
}

/// A contract that does `SSTORE(slot, value)` and stops.
pub fn sstore(slot: u8, value: u8) -> Vec<u8> {
    vec![0x60, value, 0x60, slot, 0x55, 0x00]
}

/// A tiny assembler.
#[derive(Clone, Default)]
pub struct Asm(pub Vec<u8>);

pub const STOP: u8 = 0x00;
pub const SSTORE: u8 = 0x55;
pub const SLOAD: u8 = 0x54;
pub const TSTORE: u8 = 0x5d;
pub const TLOAD: u8 = 0x5c;
pub const CALL: u8 = 0xf1;
pub const DELEGATECALL: u8 = 0xf4;
pub const STATICCALL: u8 = 0xfa;
pub const REVERT: u8 = 0xfd;
pub const INVALID: u8 = 0xfe;
pub const POP: u8 = 0x50;
pub const ORIGIN: u8 = 0x32;
pub const GASPRICE: u8 = 0x3a;
pub const BALANCE: u8 = 0x31;
pub const LOG0: u8 = 0xa0;
pub const APPROVE: u8 = 0xaa;
pub const TXPARAM: u8 = 0xb0;
pub const FRAMEDATALOAD: u8 = 0xb1;
pub const FRAMEDATACOPY: u8 = 0xb2;
pub const FRAMEPARAM: u8 = 0xb3;
pub const HASCLAIM: u8 = 0xb4;
pub const ISZERO: u8 = 0x15;
pub const MLOAD: u8 = 0x51;
pub const MSTORE: u8 = 0x52;
pub const ADDRESS: u8 = 0x30;
pub const CALLVALUE: u8 = 0x34;
pub const GAS: u8 = 0x5a;
pub const SELFBALANCE: u8 = 0x47;
pub const CALLER: u8 = 0x33;
pub const SELFDESTRUCT: u8 = 0xff;
pub const BLOBHASH: u8 = 0x49;

impl Asm {
    pub fn new() -> Self {
        Self(vec![])
    }

    pub fn op(mut self, b: u8) -> Self {
        self.0.push(b);
        self
    }

    pub fn p1(mut self, v: u8) -> Self {
        self.0.extend_from_slice(&[0x60, v]);
        self
    }

    pub fn p2(mut self, v: u16) -> Self {
        self.0.push(0x61);
        self.0.extend_from_slice(&v.to_be_bytes());
        self
    }

    pub fn addr(mut self, a: Address) -> Self {
        self.0.push(0x73);
        self.0.extend_from_slice(a.as_slice());
        self
    }

    pub fn p32(mut self, w: &[u8; 32]) -> Self {
        self.0.push(0x7f);
        self.0.extend_from_slice(w);
        self
    }

    /// Stores the value on top of the stack in `slot`.
    pub fn store(self, slot: u8) -> Self {
        self.p1(slot).op(SSTORE)
    }

    pub fn code(self) -> Vec<u8> {
        self.0
    }
}

/// An account that approves a VERIFY frame unconditionally, with the scope its flags allow (the test-only variant of the design's account
/// that approves with no claim).
pub fn approve_all() -> Vec<u8> {
    Asm::new().p1(6).p1(0x0a).op(TXPARAM).op(FRAMEPARAM).p1(0).p1(0).op(APPROVE).code()
}

/// A world with the no-claim account at `addr(SENDER)` and a bare chain around it.
pub fn plain_chain() -> Chain {
    let mut c = Chain::new();
    // An account that has sent one transaction.
    let sent = c.nonce(addr(0x51)) + 1;
    c.account(addr(0x51), sent, 10u128.pow(18), &approve_all());
    c
}

pub const ENTRY: u64 = 100; // a warm access
pub const COLD: u64 = 2_600; // a cold account access
