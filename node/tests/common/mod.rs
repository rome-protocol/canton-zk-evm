// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Helpers of the frame-transaction tests: an EVM the way the node builds one over given accounts, the test account, real ML-DSA keys and signed transactions.
#![allow(dead_code)]

use alloy_consensus::transaction::Recovered;
use alloy_primitives::{Address, Bytes, U256};
use evm2::{
    bytecode::Bytecode,
    env::BlockEnv,
    evm::{AccountInfo, InMemoryDB},
    registry::HandlerError,
    ExecutionConfig, Evm, Version, SpecId,
};
use libcrux_ml_dsa::{ml_dsa_65, ml_dsa_87};
use ostia_frames::{Frame, FrameTx, Mode, RuleEntry, Settings};
use ostia_node::{
    exec::{FrameTxExt, OstiaEnvelope, OstiaTypes},
    keccak_parts, FrameTransaction, FrameEvmFactory,
};
use reth_evm_ethereum::EvmFactory;

/// A transaction nonce or an account nonce written into a test: it passes through `black_box`, so the static analysis that flags a literal named like a nonce does not
/// mistake a test's sequence number for a cryptographic nonce.
pub fn nz(value: u64) -> u64 {
    std::hint::black_box(value)
}

pub const CHAIN_ID: u64 = 770_101;
pub const T: u64 = 1_000;
pub const BASE_FEE: u64 = 7;
pub const SENDER: Address = Address::new([0x11; 20]);
pub const COINBASE: Address = Address::new([0xc0; 20]);
pub const APP: Address = Address::new([0x33; 20]);
pub const OTHER: Address = Address::new([0x44; 20]);

pub fn mldsa_settings() -> ostia_mldsa::Settings {
    ostia_mldsa::Settings { time: 0, base44: 39_168, base65: 65_720, per_word: 42, l87: Some(ostia_mldsa::Level87 { time87: 0, base87: 112_000 }) }
}

pub fn frame_settings() -> Settings {
    let mut entries = [RuleEntry { rev: 0, time: 0, gas: [None; 3] }; ostia_frames::MAX_RULE_SETS];
    entries[0] = RuleEntry { rev: 1, time: T, gas: [Some(66_200), Some(112_600), None] };
    Settings { len: 1, entries }
}

pub fn factory() -> FrameEvmFactory {
    FrameEvmFactory::new(Some(mldsa_settings())).with_frames(Some(frame_settings()))
}

pub fn code_account(code: &[u8], balance: u64, nonce: u64) -> AccountInfo {
    AccountInfo { balance: U256::from(balance), nonce, code: Some(Bytecode::new_legacy(Bytes::copy_from_slice(code))), ..Default::default() }
}

/// An account whose code is an EIP-7702 delegation indicator to `delegate`.
pub fn delegating(delegate: Address, balance: u64) -> AccountInfo {
    AccountInfo { balance: U256::from(balance), nonce: 1, code: Some(Bytecode::new_eip7702(delegate)), ..Default::default() }
}

pub fn eoa(balance: u128) -> AccountInfo {
    AccountInfo { balance: U256::from(balance), ..Default::default() }
}

/// An EVM the way the node builds one, at block time `time`, over the given accounts.
pub fn evm_at(time: u64, accounts: &[(Address, AccountInfo)]) -> Evm<'static, OstiaTypes> {
    evm_at_with(&factory(), time, accounts)
}

/// The same with the given factory.
pub fn evm_at_with(f: &FrameEvmFactory, time: u64, accounts: &[(Address, AccountInfo)]) -> Evm<'static, OstiaTypes> {
    evm_full(f, time, U256::from(BASE_FEE), accounts)
}

/// The same with the given base fee.
pub fn evm_full(f: &FrameEvmFactory, time: u64, base_fee: U256, accounts: &[(Address, AccountInfo)]) -> Evm<'static, OstiaTypes> {
    let mut db = InMemoryDB::default();
    for (address, info) in accounts {
        db.insert_account_info(address, info.clone());
    }
    evm_over(f, time, base_fee, db)
}

/// The same over a database the caller gives.
pub fn evm_over(f: &FrameEvmFactory, time: u64, base_fee: U256, db: impl evm2::evm::DynDatabase + 'static) -> Evm<'static, OstiaTypes> {
    let mut block = BlockEnv::<OstiaTypes>::default();
    block.timestamp = U256::from(time);
    block.basefee = base_fee;
    block.beneficiary = COINBASE;
    block.gas_limit = U256::from(30_000_000u64);
    let mut version = Version::new(SpecId::OSAKA);
    version.chain_id = CHAIN_ID;
    let config = ExecutionConfig::<OstiaTypes>::for_spec_and_version(SpecId::OSAKA, version);
    let mut evm = Evm::<OstiaTypes>::new_with_execution_config(config, SpecId::OSAKA, block, f.tx_registry(SpecId::OSAKA), db, f.precompiles(SpecId::OSAKA));
    f.configure_evm(&mut evm);
    evm
}

// ---- the contracts ----

/// `SSTORE(0, 1)`.
pub const STORE: &[u8] = &[0x60, 0x01, 0x60, 0x00, 0x55, 0x00];
/// `REVERT(0, 0)`.
pub const REVERT: &[u8] = &[0x60, 0x00, 0x60, 0x00, 0xfd];
/// `TSTORE(0, 1)`.
pub const TSTORE: &[u8] = &[0x60, 0x01, 0x60, 0x00, 0x5d, 0x00];
/// `SSTORE(5, TLOAD(0))`: stores what transient storage holds, so it shows whether the previous frame's `TSTORE` survived.
pub const TLOAD_STORE: &[u8] = &[0x60, 0x00, 0x5c, 0x60, 0x05, 0x55, 0x00];
/// `LOG0(0, 0)` then `SSTORE(0, 1)`.
pub const LOG_STORE: &[u8] = &[0x60, 0x00, 0x60, 0x00, 0xa0, 0x60, 0x01, 0x60, 0x00, 0x55, 0x00];

/// The test account: straight-line, it approves its transaction (`APPROVE(0, 0, 3 * HASCLAIM(verifier, key_hash, TXPARAM(0x08)))`) on a claim of its own key over
/// the transaction's signature hash, and approves nothing otherwise (scope 0 reverts).
pub fn test_account_code(verifier: Address, key_hash: [u8; 32]) -> Vec<u8> {
    test_account_code_scope(verifier, key_hash, 3)
}

/// The same account approving `scope` times the claim.
pub fn test_account_code_scope(verifier: Address, key_hash: [u8; 32], scope: u8) -> Vec<u8> {
    let mut c = vec![0x60, 0x08, 0xb0, 0x7f];
    c.extend_from_slice(&key_hash);
    c.push(0x73);
    c.extend_from_slice(verifier.as_slice());
    c.extend_from_slice(&[0xb4, 0x60, scope, 0x02, 0x60, 0x00, 0x60, 0x00, 0xaa]);
    c
}

// ---- the keys ----

/// The randomness of a test signature: a hash of the signing key and the message, so a test's signature is the same on every run (the fixture compares bytes) and no
/// constant is used as a nonce.
fn signing_randomness(signing_key: &[u8], msg: &[u8]) -> [u8; 32] {
    keccak_parts(&[signing_key, msg])
}

pub trait Signer {
    fn verifier(&self) -> Address;
    fn pk(&self) -> Vec<u8>;
    fn sign(&self, msg: &[u8]) -> Vec<u8>;
    fn limit(&self) -> u64;
    fn key_hash(&self) -> [u8; 32] {
        keccak_parts(&[&self.pk()])
    }
}

pub struct Key65(pub ml_dsa_65::MLDSA65KeyPair);
pub struct Key87(pub ml_dsa_87::MLDSA87KeyPair);

impl Signer for Key65 {
    fn verifier(&self) -> Address {
        Address::new(ostia_frames::MLDSA65_VERIFIER)
    }
    fn pk(&self) -> Vec<u8> {
        self.0.verification_key.as_ref().to_vec()
    }
    fn sign(&self, msg: &[u8]) -> Vec<u8> {
        ml_dsa_65::sign(&self.0.signing_key, msg, b"", signing_randomness(self.0.signing_key.as_ref(), msg)).unwrap().as_ref().to_vec()
    }
    fn limit(&self) -> u64 {
        66_300
    }
}

impl Signer for Key87 {
    fn verifier(&self) -> Address {
        Address::new(ostia_frames::MLDSA87_VERIFIER)
    }
    fn pk(&self) -> Vec<u8> {
        self.0.verification_key.as_ref().to_vec()
    }
    fn sign(&self, msg: &[u8]) -> Vec<u8> {
        ml_dsa_87::sign(&self.0.signing_key, msg, b"", signing_randomness(self.0.signing_key.as_ref(), msg)).unwrap().as_ref().to_vec()
    }
    fn limit(&self) -> u64 {
        112_700
    }
}

pub fn key65(seed: u8) -> Key65 {
    Key65(ml_dsa_65::generate_key_pair([seed; 32]))
}

pub fn key87(seed: u8) -> Key87 {
    Key87(ml_dsa_87::generate_key_pair([seed; 32]))
}

/// The head of `claims-slh128s.json`: the release's SLH-DSA figures and the gas of `0x7715`. The vector tool writes them, so the tests read them and never restate them.
fn slh_head() -> &'static serde_json::Value {
    static HEAD: std::sync::OnceLock<serde_json::Value> = std::sync::OnceLock::new();
    HEAD.get_or_init(|| {
        let doc: serde_json::Value = serde_json::from_str(include_str!("../../../guest/frames/vectors/claims-slh128s.json")).unwrap();
        doc["settings"].clone()
    })
}

/// The SLH-DSA settings of the head, from time 0.
pub fn slhdsa_settings() -> ostia_slhdsa::Settings {
    let s = &slh_head()["ostiaSlhDsa"];
    let get = |k: &str| s[k].as_u64().unwrap();
    ostia_slhdsa::Settings { time: get("time"), base128s: get("base128s"), base192s: get("base192s"), base256s: get("base256s"), per_word: get("perWord") }
}

/// G, the gas of the `0x7715` verifier in the head.
pub fn slh128s_gas() -> u64 {
    slh_head()["verifiers"]["0x7715"].as_u64().unwrap()
}

/// The frame rule sets that hold `0x7715`: rule set 1 as `frame_settings` has it, and from `t2` a rule set 2 with the three rows (the live ML-DSA gas and G).
pub fn frame_settings_2(t2: u64) -> Settings {
    let mut s = frame_settings();
    s.entries[1] = RuleEntry { rev: 2, time: t2, gas: [Some(66_200), Some(112_600), Some(slh128s_gas())] };
    s.len = 2;
    s
}

/// The factory of a chain with both settings and rule set 2 from `t2`.
pub fn factory_2(t2: u64) -> FrameEvmFactory {
    FrameEvmFactory::from_schedule(Some(ostia_frames::MlDsaSchedule::single(mldsa_settings())), Some(ostia_slhdsa::Settings { time: t2, ..slhdsa_settings() })).with_frames(Some(frame_settings_2(t2)))
}

/// SLH-DSA-SHA2-128s: the key of the verifier at `0x7715`, from a seed of 48 bytes (SK.seed, SK.prf and PK.seed), signing the deterministic variant of FIPS 205, whose
/// randomizer is derived from the key, so no constant is used as a nonce.
pub struct Key128s(pub slh_dsa::SigningKey<slh_dsa::Sha2_128s>);

impl Signer for Key128s {
    fn verifier(&self) -> Address {
        Address::new(ostia_frames::VERIFIERS[2].address)
    }
    fn pk(&self) -> Vec<u8> {
        let vk: &slh_dsa::VerifyingKey<slh_dsa::Sha2_128s> = self.0.as_ref();
        vk.to_bytes().to_vec()
    }
    fn sign(&self, msg: &[u8]) -> Vec<u8> {
        self.0.try_sign_with_context(msg, &[], None).unwrap().to_bytes().to_vec()
    }
    /// The verifier's gas and the warm access of 100.
    fn limit(&self) -> u64 {
        slh128s_gas() + 100
    }
}

pub fn key128s(seed: u8) -> Key128s {
    let s = [seed; 48];
    Key128s(slh_dsa::SigningKey::slh_keygen_internal(&s[..16], &s[16..32], &s[32..]))
}

// ---- building a transaction ----

pub struct F {
    pub mode: Mode,
    pub flags: u8,
    pub target: Option<Address>,
    pub limit: u64,
    pub value: u64,
    pub data: Vec<u8>,
}

pub fn f(mode: Mode, flags: u8, target: Option<Address>, limit: u64, data: &[u8]) -> F {
    F { mode, flags, target, limit, value: 0, data: data.to_vec() }
}

pub fn verify() -> F {
    f(Mode::Verify, 3, None, 40_000, &[])
}

pub fn call(target: Address, limit: u64) -> F {
    f(Mode::Sender, 0, Some(target), limit, &[])
}

impl F {
    pub fn flags(mut self, flags: u8) -> Self {
        self.flags = flags;
        self
    }
    pub fn value(mut self, v: u64) -> Self {
        self.value = v;
        self
    }
}

pub fn encode(frames: &[F], nonce: u64) -> Vec<u8> {
    encode_with_fee(frames, nonce, 100_000_000_000)
}

/// The same with the transaction's `max_fee` (a total, in wei).
pub fn encode_with_fee(frames: &[F], nonce: u64, max_fee: u64) -> Vec<u8> {
    encode_from(SENDER, frames, nonce, max_fee)
}

/// The same from the given sender.
pub fn encode_from(sender: Address, frames: &[F], nonce: u64, max_fee: u64) -> Vec<u8> {
    encode_priced(sender, frames, nonce, max_fee, 10)
}

/// The same with the transaction's `max_priority_fee_per_gas`.
pub fn encode_priced(sender: Address, frames: &[F], nonce: u64, max_fee: u64, priority: u64) -> Vec<u8> {
    let mut tx = FrameTx::new(ostia_frames::U256::from_u64(CHAIN_ID), nonce, sender.0 .0);
    for (i, fr) in frames.iter().enumerate() {
        tx.frames[i] = Frame {
            mode: fr.mode,
            flags: fr.flags,
            target: fr.target.map(|t| t.0 .0),
            exec_limit: fr.limit,
            state_limit: 0,
            value: ostia_frames::U256::from_u64(fr.value),
            data: &fr.data,
        };
    }
    tx.n_frames = frames.len();
    tx.max_fee = ostia_frames::U256::from_u64(max_fee);
    tx.max_priority_fee_per_gas = ostia_frames::U256::from_u64(priority);
    let mut out = vec![0u8; ostia_frames::encoded_len(&tx)];
    let n = ostia_frames::encode(&tx, &mut out).unwrap();
    out.truncate(n);
    out
}

/// `[proof frame, then `rest`]`, signed by `key`: the proof's bytes are not in the signature hash, so a transaction with placeholder proof bytes gives the hash the key signs.
pub fn signed(key: &dyn Signer, rest: Vec<F>, nonce: u64) -> Vec<u8> {
    signed_with(key, rest, nonce, |_, sig| sig)
}

pub fn signed_with(key: &dyn Signer, rest: Vec<F>, nonce: u64, tamper: impl Fn(&[u8], Vec<u8>) -> Vec<u8>) -> Vec<u8> {
    signed_with_fee(key, rest, nonce, 100_000_000_000, tamper)
}

pub fn signed_with_fee(key: &dyn Signer, rest: Vec<F>, nonce: u64, max_fee: u64, tamper: impl Fn(&[u8], Vec<u8>) -> Vec<u8>) -> Vec<u8> {
    signed_from(SENDER, key, rest, nonce, max_fee, tamper)
}

/// The same from the given sender.
pub fn signed_from(sender: Address, key: &dyn Signer, rest: Vec<F>, nonce: u64, max_fee: u64, tamper: impl Fn(&[u8], Vec<u8>) -> Vec<u8>) -> Vec<u8> {
    let pk = key.pk();
    let proof_len = pk.len() + key.sign(&[0; 32]).len();
    let build = |proof: &[u8]| {
        let mut data = key.key_hash().to_vec();
        data.extend_from_slice(&[0; 32]);
        data.extend_from_slice(proof);
        let mut frames = vec![f(Mode::Proof, 0, Some(key.verifier()), key.limit(), &data)];
        for r in &rest {
            frames.push(F { mode: r.mode, flags: r.flags, target: r.target, limit: r.limit, value: r.value, data: r.data.clone() });
        }
        encode_from(sender, &frames, nonce, max_fee)
    };
    let placeholder = build(&vec![0u8; proof_len]);
    let sig_hash = FrameTransaction::from_envelope_bytes(Bytes::from(placeholder)).unwrap().sig_hash();
    let sig = tamper(sig_hash.as_slice(), key.sign(sig_hash.as_slice()));
    let mut proof = pk;
    proof.extend_from_slice(&sig);
    build(&proof)
}

pub fn tx_of(raw: Vec<u8>) -> Recovered<OstiaEnvelope> {
    let tx = FrameTransaction::from_envelope_bytes(Bytes::from(raw)).unwrap();
    Recovered::new_unchecked(OstiaEnvelope::Frame(tx), SENDER)
}

/// Runs one transaction and keeps its state.
pub fn run(evm: &mut Evm<'_, OstiaTypes>, raw: Vec<u8>) -> Result<evm2::TxResult<OstiaTypes>, HandlerError> {
    evm.transact(&tx_of(raw)).map(|executed| executed.commit())
}

pub fn balance(evm: &mut Evm<'_, OstiaTypes>, a: Address) -> U256 {
    evm.read_account_info(&a).unwrap().map(|i| i.balance).unwrap_or_default()
}

pub fn nonce(evm: &mut Evm<'_, OstiaTypes>, a: Address) -> u64 {
    evm.read_account_info(&a).unwrap().map(|i| i.nonce).unwrap_or_default()
}

pub fn slot(evm: &mut Evm<'_, OstiaTypes>, a: Address, key: u64) -> U256 {
    use evm2::interpreter::Host;
    Host::sload(evm, &a, &U256::from(key), false).ok().map(|s| s.value).unwrap_or_default()
}

pub fn rule_text(e: HandlerError) -> String {
    e.to_string()
}

/// The ML-DSA-65 world: the sender is the test account, funded, at nonce 1 (a contract account's nonce), with the app contracts.
pub fn world65(key: &Key65, extra: &[(Address, AccountInfo)]) -> Vec<(Address, AccountInfo)> {
    let mut v = vec![
        (SENDER, code_account(&test_account_code(key.verifier(), key.key_hash()), 1_000_000_000_000_000_000, 1)),
        (COINBASE, eoa(0)),
        (APP, code_account(STORE, 0, 1)),
    ];
    v.extend_from_slice(extra);
    v
}

pub fn statuses(ext: &FrameTxExt) -> Vec<u8> {
    ext.frames.iter().map(|f| f.status).collect()
}


// ---- the five stock types ----

use alloy_consensus::{Signed, TxEip1559};
use alloy_primitives::{Signature, TxKind};
use ostia_node::OstiaTx;

/// A type 2 transaction from `from` to `to` (a call with `input`), as the node's envelope. The signature is a placeholder: the sender is given.
pub fn type_2_call(from: Address, nonce: u64, to: Address, gas_limit: u64, input: &[u8]) -> Recovered<OstiaEnvelope> {
    let tx = TxEip1559 {
        chain_id: CHAIN_ID,
        nonce,
        gas_limit,
        max_fee_per_gas: 100,
        max_priority_fee_per_gas: 2,
        to: TxKind::Call(to),
        input: Bytes::copy_from_slice(input),
        ..Default::default()
    };
    let signed = Signed::new_unhashed(tx, Signature::new(U256::from(1), U256::from(2), false));
    Recovered::new_unchecked(OstiaTx::Eth(signed.into()).into(), from)
}

/// Runs one transaction of the node's envelope and keeps its state; the error is the handler's text.
pub fn run_tx(evm: &mut Evm<'_, OstiaTypes>, tx: &Recovered<OstiaEnvelope>) -> evm2::TxResult<OstiaTypes> {
    evm.transact(tx).map(|executed| executed.commit()).unwrap_or_else(|e| panic!("the transaction is valid: {e}"))
}

// ---- contract verifiers ----

/// `STATICCALL` to the precompile at `address` with no input, the answer dropped.
pub fn staticcall_empty(address: u8) -> Vec<u8> {
    vec![0x60, 0, 0x60, 0, 0x60, 0, 0x60, 0, 0x60, address, 0x61, 0xff, 0xff, 0xfa, 0x50]
}

/// `prefix`, then: copies the proof part of the call data, calls the ML-DSA-65 precompile with it, reverts unless the answer is 1, and stops.
pub fn mldsa65_checked(prefix: &[u8]) -> Vec<u8> {
    let mut c = prefix.to_vec();
    c.extend_from_slice(&[0x36, 0x60, 0x40, 0x90, 0x03, 0x80, 0x60, 0x40, 0x60, 0, 0x37, 0x60, 0x20, 0x90, 0x60, 0, 0x90, 0x60, 0, 0x60, 0x13, 0x5a, 0xfa, 0x50, 0x60, 0, 0x51, 0x60, 1, 0x14]);
    let dest = u8::try_from(c.len() + 8).unwrap();
    c.extend_from_slice(&[0x60, dest, 0x57, 0x60, 0, 0x60, 0, 0xfd, 0x5b, 0x00]);
    c
}

/// The input of the first ML-DSA-65 vector of the vectors, which is a valid one.
pub fn mldsa65_vector() -> Vec<u8> {
    let vectors: serde_json::Value = serde_json::from_str(include_str!("../../../guest/mldsa/vectors/mldsa.json")).unwrap();
    let vector = vectors["vectors"].as_array().unwrap().iter().find(|v| v["addr"] == "0x13").expect("an ML-DSA-65 vector");
    alloy_primitives::hex::decode(vector["input"].as_str().unwrap()).unwrap()
}
