// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The corpus of the differential run and of the load run (`tests/frames/differential/`): the type `0x06` transactions that the node is offered, block by block, and the accounts
//! they need in the genesis. The run itself builds each block on the node image (pool and payload builder, or the builder's own list call), takes the block and its witness, and
//! has the guest validate it natively and in the emulator; this file makes the transactions and shows, in the node's own block executor, that they are the ones the run says
//! they are.
//!
//! What is made:
//! - `ci-*`: the steps of the test account's CI path (design section 4), at both levels: the first send that deploys the account from a DEFAULT frame through a CREATE2 factory, a
//!   self-paid send, an atomic batch, a sponsored send, a batch that rolls back, a send with an expiry frame, and one block that is offered the refused cases beside a valid send
//!   (a forged proof, a wrong key hash, a claim over another message, a short proof, the other level's proof, a claim to `0x81a1`, an EOA's frame transaction, a wrong nonce and
//!   the same send twice), which the node must leave out, and one block with a send to a contract verifier that calls SHA-256 and ML-DSA-65;
//! - `gen-*`: blocks of generated frame transactions (sends, batches, sponsored sends, value transfers, calls that revert, logs, expiry frames, deploys), from a fixed seed;
//! - `load65-*`, `load87-*` and `mixed-*`: blocks filled to the gas limit with ML-DSA-65 sends, with ML-DSA-87 sends, and with a mix of every kind above.
//!
//! The ML-DSA prices are read from `tests/frames/differential/prices.json` (or the file `FRAMES_PRICES` names): the proof frames' limits and the genesis' settings follow them, so the
//! final load run, which uses the release prices, only changes that file (the release's shape: today's prices as the first entry and a `prices` list with the release's, at the rule
//! set's time, which is also the time ML-DSA-87 starts at).
//!
//! `cargo test --release --test frames_corpus` runs a small corpus through the node's block executor. `FRAMES_CORPUS_OUT=DIR cargo test --release --test frames_corpus write_corpus -- --ignored`
//! writes the whole one (`FRAMES_LOAD_BLOCKS` blocks of each load class, 25 by default there; `FRAMES_GEN_BLOCKS` generated blocks, 20).

mod common;

use alloy_consensus::{transaction::Recovered, Header, Transaction as _};
use alloy_primitives::{hex, keccak256, Address, Bytes, B256, U256};
use common::*;
use evm2::{bytecode::Bytecode, evm::{AccountInfo, InMemoryDB}};
use ostia_frames::{Frame, FrameTx, Mode};
use ostia_node::{FrameEvmFactory, FrameTransaction, OstiaEvmConfig, OstiaReceipt, OstiaTx};
use reth_chainspec::{Chain, ChainSpecBuilder};
use reth_evm::{
    execute::{BlockExecutionError, BlockExecutor, BlockExecutorFactory, BlockValidationError},
    ConfigureEvm,
};
use reth_evm_ethereum::EthBlockExecutionCtx;
use serde_json::{json, Value};
use std::{borrow::Cow, collections::BTreeMap, sync::Arc};

const DEFAULT_PRICES: &str = include_str!("../../tests/frames/differential/prices.json");
const ACCOUNT_VECTORS: &str = include_str!("../../accounts/test/vectors/frame-account.json");

/// The block gas limit of the run unless `FRAMES_GAS_LIMIT` says another: TestNet's, 60,000,000 (the repository's own chain starts at 30,000,000).
const DEFAULT_GAS_LIMIT: u64 = 60_000_000;
/// The times of the corpus's chain: `0x12` and `0x13` from `T_MLDSA`, `0x14` from `T_87`, the frame rule set from `T_FRAMES`. With a prices file of the release's shape `0x14` starts at
/// `T_FRAMES` too, where the new prices start.
const T_MLDSA: u64 = 1_000;
const T_87: u64 = 2_000;
const T_FRAMES: u64 = 3_000;
/// What a corpus transaction may pay in total and per gas of tip, in wei. A full block raises the base fee by one eighth, so 100 full blocks end about 130,000 times where they
/// started: the cap is far above that, and so are the balances.
const MAX_FEE: u128 = 1_000_000_000_000_000_000_000_000;
const TIP: u64 = 10;
const BALANCE: u128 = 1_000_000_000_000_000_000_000_000_000;
const ENTRY_GAS: u64 = 100;
const VERIFY_LIMIT: u64 = 40_000;
const CALL_LIMIT: u64 = 100_000;
/// The deploy frame's limit: the claim account's creation needs 44,940 (accounts/README.md), and a little more is a margin.
const DEPLOY_LIMIT: u64 = 50_000;
const EXPIRY_LIMIT: u64 = 30_000;
/// The proof frame's limit of a contract verifier that calls SHA-256 and ML-DSA-65.
const CONTRACT_VERIFIER_LIMIT: u64 = 300_000;
/// The canonical runtime code of the expiry verifier (EIP-8141): what a genesis puts at its address.
const EXPIRY_RUNTIME: &[u8] = &[0x60, 0x08, 0x36, 0x14, 0x60, 0x0a, 0x57, 0x5f, 0x5f, 0xfd, 0x5b, 0x5f, 0x35, 0x60, 0xc0, 0x1c, 0x42, 0x11, 0x60, 0x16, 0x57, 0x00, 0x5b, 0x5f, 0x5f, 0xfd];
/// A deadline no block of the corpus reaches.
const FAR_DEADLINE: u64 = 1 << 40;

// ---- the prices ----

/// The prices of the chain from the release (the entry of `ostiaMlDsa`'s list): the prices file's `prices` list, which has this one entry and no time (it starts at `T_FRAMES`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ReleasePrices {
    base44: u64,
    base65: u64,
    base87: u64,
    per_word: u64,
}

/// The settings of the run: the ML-DSA prices of the chain (the keys of `ostiaMlDsa` and of an `ostiaFrames` entry) and the block gas limit. With the release's shape the keys are the
/// first entry, in force until `T_FRAMES`, and `release` the prices from it; `mldsa65_gas` and `mldsa87_gas` are the verifiers' gas of rule set 1 either way.
#[derive(Clone, Copy, Debug)]
struct Prices {
    gas_limit: u64,
    base44: u64,
    base65: u64,
    per_word: u64,
    base87: u64,
    mldsa65_gas: u64,
    mldsa87_gas: u64,
    release: Option<ReleasePrices>,
}

impl Prices {
    /// The time ML-DSA-87 (`0x14`) starts at: its own, or with the release's shape the rule set's, which is the time the new prices start at (the reader's rule).
    fn time87(&self) -> u64 {
        if self.release.is_some() { T_FRAMES } else { T_87 }
    }
}

/// The prices file's text (and the gas limit): today's shape, or the release's (a `prices` list of one entry without a time).
fn parse_prices(text: &str, gas_limit: u64) -> Prices {
    let v: Value = serde_json::from_str(text).expect("the prices file is JSON");
    let n = |k: &str| v[k].as_u64().unwrap_or_else(|| panic!("the prices file has no number {k}"));
    let release = v.get("prices").map(|list| {
        let list = list.as_array().expect("the prices list is an array");
        assert_eq!(list.len(), 1, "the prices list has one entry, the release's");
        let e = list[0].as_object().expect("the release entry is an object");
        assert!(e.keys().all(|k| ["base44", "base65", "base87", "perWord"].contains(&k.as_str())) && e.len() == 4, "the release entry has base44, base65, base87 and perWord, and no time");
        let n = |k: &str| e[k].as_u64().unwrap_or_else(|| panic!("the release entry has no number {k}"));
        ReleasePrices { base44: n("base44"), base65: n("base65"), base87: n("base87"), per_word: n("perWord") }
    });
    Prices { gas_limit, base44: n("base44"), base65: n("base65"), per_word: n("perWord"), base87: n("base87"), mldsa65_gas: n("mldsa65Gas"), mldsa87_gas: n("mldsa87Gas"), release }
}

fn prices() -> Prices {
    let text = match std::env::var("FRAMES_PRICES") {
        Ok(path) => std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("FRAMES_PRICES {path}: {e}")),
        Err(_) => DEFAULT_PRICES.to_string(),
    };
    let gas_limit = match std::env::var("FRAMES_GAS_LIMIT") {
        Ok(v) => v.parse().unwrap_or_else(|_| panic!("FRAMES_GAS_LIMIT is a number")),
        Err(_) => DEFAULT_GAS_LIMIT,
    };
    parse_prices(&text, gas_limit)
}

/// The price schedule of the chain config the driver writes for these prices (`diff.py`'s `config_fields`), at the corpus's times.
fn schedule_for(p: &Prices) -> ostia_frames::MlDsaSchedule {
    let mldsa = ostia_mldsa::Settings { time: T_MLDSA, base44: p.base44, base65: p.base65, per_word: p.per_word, l87: Some(ostia_mldsa::Level87 { time87: p.time87(), base87: p.base87 }) };
    let later: Vec<ostia_frames::PriceEntry> =
        p.release.iter().map(|r| ostia_frames::PriceEntry { time: T_FRAMES, base44: r.base44, base65: r.base65, base87: r.base87, per_word: r.per_word }).collect();
    ostia_frames::MlDsaSchedule::new(mldsa, &later).expect("the schedule")
}

/// The factory of the node's block executor for these prices.
fn factory_for(p: &Prices) -> FrameEvmFactory {
    let mut entries = [ostia_frames::RuleEntry { rev: 0, time: 0, gas: [None; 3] }; ostia_frames::MAX_RULE_SETS];
    entries[0] = ostia_frames::RuleEntry { rev: 1, time: T_FRAMES, gas: [Some(p.mldsa65_gas), Some(p.mldsa87_gas), None] };
    FrameEvmFactory::from_schedule(Some(schedule_for(p)), None).with_frames(Some(ostia_frames::Settings { len: 1, entries }))
}

// ---- levels, keys, accounts ----

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
enum Level {
    L65,
    L87,
}

impl Level {
    fn verifier(self) -> Address {
        Address::new(match self {
            Level::L65 => ostia_frames::MLDSA65_VERIFIER,
            Level::L87 => ostia_frames::MLDSA87_VERIFIER,
        })
    }
    fn name(self) -> &'static str {
        match self {
            Level::L65 => "65",
            Level::L87 => "87",
        }
    }
    fn tag(self) -> u8 {
        u8::from(self == Level::L87)
    }
    /// The proof frame's limit: the verifier's gas and the warm access.
    fn limit(self, p: &Prices) -> u64 {
        ENTRY_GAS + if self == Level::L65 { p.mldsa65_gas } else { p.mldsa87_gas }
    }
    fn signer(self, seed: u8) -> Box<dyn Signer> {
        match self {
            Level::L65 => Box::new(key65(seed)),
            Level::L87 => Box::new(key87(seed)),
        }
    }
}

/// The seed of the key an account trusts: every sender of the corpus trusts the same key at its level (a signature covers the sender and the nonce, so a key is safely shared), and
/// every sponsor trusts another.
const SENDER_SEED: u8 = 1;
const SPONSOR_SEED: u8 = 2;

fn proof_len(k: &dyn Signer) -> usize {
    k.pk().len() + if k.verifier() == Address::new(ostia_frames::MLDSA65_VERIFIER) { 3_309 } else { 4_627 }
}

/// An address of the corpus: a leading 0xe5, a role, a level and an index, far from every precompile.
fn addr_of(role: u8, level: u8, idx: u16) -> Address {
    let mut a = [0u8; 20];
    a[0] = 0xe5;
    a[1] = role;
    a[2] = level;
    a[3..5].copy_from_slice(&idx.to_be_bytes());
    Address::new(a)
}

const ROLE_SENDER: u8 = 1;
const ROLE_SPONSOR: u8 = 2;
const ROLE_APP: u8 = 3;
const ROLE_NEG: u8 = 5;
const ROLE_FACTORY: u8 = 6;
const ROLE_VERIFIER: u8 = 7;

fn counter() -> Address {
    addr_of(ROLE_APP, 0, 1)
}
fn store() -> Address {
    addr_of(ROLE_APP, 0, 2)
}
fn reverter() -> Address {
    addr_of(ROLE_APP, 0, 3)
}
fn logger() -> Address {
    addr_of(ROLE_APP, 0, 4)
}
fn sink() -> Address {
    addr_of(ROLE_APP, 0, 5)
}
fn factory_addr() -> Address {
    addr_of(ROLE_FACTORY, 0, 0)
}

/// `SSTORE(0, SLOAD(0) + 1)`.
const COUNTER_CODE: &[u8] = &[0x60, 0x00, 0x54, 0x60, 0x01, 0x01, 0x60, 0x00, 0x55, 0x00];

fn account_vectors() -> Value {
    serde_json::from_str(ACCOUNT_VECTORS).expect("accounts/test/vectors/frame-account.json is JSON")
}

fn initcode(name: &str) -> Vec<u8> {
    let v = account_vectors();
    hex::decode(v[name]["initcode"].as_str().unwrap_or_else(|| panic!("no initcode for {name}"))).expect("hex")
}

/// The runtime of the factory: its creation code is an 11-byte prologue and the runtime.
fn factory_runtime() -> Vec<u8> {
    let init = initcode("factory");
    assert_eq!(init[..11], [0x60, 0x15, 0x60, 0x0b, 0x5f, 0x39, 0x60, 0x15, 0x5f, 0xf3, 0xfe], "the factory's creation code starts with its prologue");
    assert_eq!(init.len(), 11 + 0x15);
    init[11..].to_vec()
}

/// The creation code of a claim account with its key hash after it, which is what the CREATE2 factory is given.
fn creation(level: Level, key_hash: [u8; 32]) -> Vec<u8> {
    let mut init = initcode(if level == Level::L65 { "mldsa65" } else { "mldsa87" });
    init.extend_from_slice(&key_hash);
    init
}

/// The runtime a claim account is created with: the 50 bytes after the constructor, with the key hash at byte 4 (the constructor writes it there). The constructor is 0x26 bytes.
fn claim_runtime(level: Level, key_hash: [u8; 32]) -> Vec<u8> {
    let init = initcode(if level == Level::L65 { "mldsa65" } else { "mldsa87" });
    assert_eq!(init.len(), 0x58, "a claim account's creation code is 88 bytes");
    let mut runtime = init[0x26..0x58].to_vec();
    assert_eq!(runtime.len(), 0x32);
    assert_eq!(runtime[..4], [0x60, 0x08, 0xb0, 0x7f], "the runtime starts TXPARAM(8), PUSH32");
    runtime[4..36].copy_from_slice(&key_hash);
    assert_eq!(runtime[36], 0x61, "then PUSH2 verifier");
    assert_eq!(runtime[37..39], level.verifier().as_slice()[18..], "the verifier's address");
    runtime
}

fn create2(factory: Address, salt: [u8; 32], init: &[u8]) -> Address {
    let mut b = vec![0xff];
    b.extend_from_slice(factory.as_slice());
    b.extend_from_slice(&salt);
    b.extend_from_slice(keccak256(init).as_slice());
    Address::from_slice(&keccak256(&b)[12..])
}

/// An account of the genesis.
#[derive(Clone, Debug, Default)]
struct Acct {
    balance: u128,
    nonce: u64,
    code: Vec<u8>,
}

fn info(a: &Acct) -> AccountInfo {
    AccountInfo {
        balance: U256::from(a.balance),
        nonce: a.nonce,
        code: if a.code.is_empty() { None } else { Some(Bytecode::new_legacy(Bytes::copy_from_slice(&a.code))) },
        ..Default::default()
    }
}

// ---- frames ----

fn wide(v: u128) -> ostia_frames::U256 {
    let mut w = [0u8; 32];
    w[16..].copy_from_slice(&v.to_be_bytes());
    ostia_frames::U256::from_be_bytes(&w)
}

fn copy_of(r: &F) -> F {
    F { mode: r.mode, flags: r.flags, target: r.target, limit: r.limit, value: r.value, data: r.data.clone() }
}

fn encode_big(sender: Address, frames: &[F], nonce: u64) -> Vec<u8> {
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
    tx.max_fee = wide(MAX_FEE);
    tx.max_priority_fee_per_gas = ostia_frames::U256::from_u64(TIP);
    let mut out = vec![0u8; ostia_frames::encoded_len(&tx)];
    let n = ostia_frames::encode(&tx, &mut out).unwrap();
    out.truncate(n);
    out
}

/// What is done to a proof frame's bytes after it is signed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Edit {
    None,
    /// One bit of the signature changed.
    FlipSignatureBit,
    /// One bit of the claim's key hash changed.
    FlipKeyHashBit,
    /// The last byte of the proof left off.
    DropLastByte,
}

/// One proof frame: whose key, where it is sent, with what limit, over which message (zero: the transaction's signature hash), and how it is spoiled.
struct Proof {
    level: Level,
    seed: u8,
    target: Address,
    limit: u64,
    msg: [u8; 32],
    edit: Edit,
}

impl Proof {
    fn new(level: Level, seed: u8, p: &Prices) -> Self {
        Self { level, seed, target: level.verifier(), limit: level.limit(p), msg: [0; 32], edit: Edit::None }
    }
}

fn claim_data(k: &dyn Signer, msg: [u8; 32], proof: &[u8]) -> Vec<u8> {
    let mut data = k.key_hash().to_vec();
    data.extend_from_slice(&msg);
    data.extend_from_slice(proof);
    data
}

/// `[proof frames..., rest...]` from `sender`, each proof signed over the signature hash (the proof bytes are not in it, so placeholders of the right length give the hash).
fn make_tx(sender: Address, proofs: &[Proof], rest: &[F], nonce: u64) -> Vec<u8> {
    let keys: Vec<Box<dyn Signer>> = proofs.iter().map(|p| p.level.signer(p.seed)).collect();
    let build = |datas: &[Vec<u8>]| {
        let mut frames: Vec<F> = Vec::new();
        for ((p, _), d) in proofs.iter().zip(&keys).zip(datas) {
            frames.push(f(Mode::Proof, 0, Some(p.target), p.limit, d));
        }
        frames.extend(rest.iter().map(copy_of));
        encode_big(sender, &frames, nonce)
    };
    let placeholder: Vec<Vec<u8>> = proofs.iter().zip(&keys).map(|(p, k)| claim_data(k.as_ref(), p.msg, &vec![0u8; proof_len(k.as_ref())])).collect();
    let sig_hash = FrameTransaction::from_envelope_bytes(Bytes::from(build(&placeholder))).expect("the placeholder transaction decodes").sig_hash();
    let real: Vec<Vec<u8>> = proofs
        .iter()
        .zip(&keys)
        .map(|(p, k)| {
            // A claim over another message signs that message; every other claim signs the transaction's signature hash.
            let msg: &[u8] = if p.msg == [0u8; 32] { sig_hash.as_slice() } else { &p.msg };
            let mut sig = k.sign(msg);
            if p.edit == Edit::FlipSignatureBit {
                sig[10] ^= 1;
            }
            let mut proof = k.pk();
            proof.extend_from_slice(&sig);
            let mut data = claim_data(k.as_ref(), p.msg, &proof);
            match p.edit {
                Edit::FlipKeyHashBit => data[0] ^= 1,
                Edit::DropLastByte => {
                    data.pop();
                }
                _ => {}
            }
            data
        })
        .collect();
    build(&real)
}

// ---- kinds of transaction ----

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
enum Kind {
    Send,
    Batch,
    BatchRevert,
    Sponsored,
    Deploy,
    Value,
    Revert,
    Log,
    Expiry,
}

const ALL_KINDS: [Kind; 9] = [Kind::Send, Kind::Batch, Kind::BatchRevert, Kind::Sponsored, Kind::Deploy, Kind::Value, Kind::Revert, Kind::Log, Kind::Expiry];

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Send => "send",
            Kind::Batch => "batch",
            Kind::BatchRevert => "batch-revert",
            Kind::Sponsored => "sponsored",
            Kind::Deploy => "deploy",
            Kind::Value => "value",
            Kind::Revert => "revert",
            Kind::Log => "log",
            Kind::Expiry => "expiry",
        }
    }
    /// Whether every frame of the transaction succeeds.
    fn succeeds(self) -> bool {
        !matches!(self, Kind::BatchRevert | Kind::Revert)
    }
}

fn verify_frame(flags: u8, target: Option<Address>) -> F {
    f(Mode::Verify, flags, target, VERIFY_LIMIT, &[])
}

fn call_frame(target: Address, flags: u8) -> F {
    f(Mode::Sender, flags, Some(target), CALL_LIMIT, &[])
}

// ---- the plan ----

/// One transaction offered to the node.
#[derive(Clone)]
struct Item {
    raw: Vec<u8>,
    sender: Address,
    label: String,
    /// Whether the node must put it in the block (a refused case is offered and must be left out).
    included: bool,
    /// The frames' statuses must all be 1.
    succeeds: bool,
}

/// One block of the corpus.
struct Block {
    id: String,
    class: String,
    /// "pool": the transactions go through the pool and the payload builder; "list": the builder's own call with the list.
    mode: &'static str,
    items: Vec<Item>,
    /// What a state test of the block needs beside the genesis: the nonce each contract account of the block has when the block starts, and the accounts a block before it
    /// deployed.
    pre_nonce: BTreeMap<Address, u64>,
    pre_deployed: Vec<(Address, Level, u8)>,
}

struct Planner {
    p: Prices,
    alloc: BTreeMap<Address, Acct>,
    /// The nonce each contract account has now (a claim account starts at 1; a deployed one at 2 after its first send).
    nonces: BTreeMap<Address, u64>,
    /// The accounts deployed by a transaction of the plan, and the key of each.
    deployed: BTreeMap<Address, (Level, u8)>,
    fresh_used: u16,
    /// The gas of each kind of transaction at each level, measured by the node's own executor: the second of two in one block, so that the counter's slot is not new.
    est: BTreeMap<(Kind, Level), u64>,
    /// The block gas each kind of transaction reserves (its gas limit to the block): a block refuses a transaction whose reservation is above the gas it has left, whatever the
    /// transaction then uses.
    reserve: BTreeMap<(Kind, Level), u64>,
    blocks: Vec<Block>,
}

impl Planner {
    fn new(p: Prices) -> Self {
        let mut alloc = BTreeMap::new();
        alloc.insert(counter(), Acct { balance: 0, nonce: 1, code: COUNTER_CODE.to_vec() });
        alloc.insert(store(), Acct { balance: 0, nonce: 1, code: STORE.to_vec() });
        alloc.insert(reverter(), Acct { balance: 0, nonce: 1, code: REVERT.to_vec() });
        alloc.insert(logger(), Acct { balance: 0, nonce: 1, code: LOG_STORE.to_vec() });
        alloc.insert(sink(), Acct::default());
        alloc.insert(factory_addr(), Acct { balance: 0, nonce: 1, code: factory_runtime() });
        alloc.insert(Address::new(ostia_frames::EXPIRY_VERIFIER), Acct { balance: 0, nonce: 1, code: EXPIRY_RUNTIME.to_vec() });
        let mut planner = Self { p, alloc, nonces: BTreeMap::new(), deployed: BTreeMap::new(), fresh_used: 0, est: BTreeMap::new(), reserve: BTreeMap::new(), blocks: Vec::new() };
        planner.calibrate();
        planner
    }

    /// A funded claim account of the genesis: sender `idx` of a level, or sponsor `idx`.
    fn pre_account(&mut self, role: u8, level: Level, idx: u16) -> Address {
        let a = addr_of(role, level.tag(), idx);
        let seed = if role == ROLE_SPONSOR { SPONSOR_SEED } else { SENDER_SEED };
        let key = level.signer(seed);
        self.alloc.entry(a).or_insert_with(|| Acct { balance: BALANCE, nonce: 1, code: claim_runtime(level, key.key_hash()) });
        self.nonces.entry(a).or_insert(1);
        a
    }

    fn sender(&mut self, level: Level, idx: u16) -> Address {
        self.pre_account(ROLE_SENDER, level, idx)
    }

    fn sponsor(&mut self, idx: u16) -> Address {
        self.pre_account(ROLE_SPONSOR, Level::L65, idx)
    }

    /// An account that the next send creates: funded at its CREATE2 address, with no code.
    fn fresh(&mut self, level: Level) -> (Address, [u8; 32]) {
        let k = self.fresh_used;
        self.fresh_used += 1;
        let salt = keccak256(format!("fresh account {} at level {}", k, level.name())).0;
        let key = level.signer(SENDER_SEED);
        let a = create2(factory_addr(), salt, &creation(level, key.key_hash()));
        self.alloc.insert(a, Acct { balance: BALANCE, nonce: 0, code: Vec::new() });
        self.nonces.insert(a, 0);
        (a, salt)
    }

    fn nonce_of(&self, a: Address) -> u64 {
        *self.nonces.get(&a).expect("a known account")
    }

    /// A transaction of `kind` from `sender` (a claim account that exists, or a fresh one for `Deploy`), at `level`, with the sponsor `sponsor` for `Sponsored`.
    fn tx(&mut self, kind: Kind, level: Level, sender: Address, salt: Option<[u8; 32]>, sponsor: Option<Address>, label: &str) -> Item {
        let p = self.p;
        let nonce = self.nonce_of(sender);
        let mut proofs = vec![Proof::new(level, SENDER_SEED, &p)];
        let rest: Vec<F> = match kind {
            Kind::Send => vec![verify_frame(3, None), call_frame(counter(), 0)],
            Kind::Batch => vec![verify_frame(3, None), call_frame(counter(), 4), call_frame(store(), 0)],
            Kind::BatchRevert => vec![verify_frame(3, None), call_frame(counter(), 4), call_frame(reverter(), 0)],
            Kind::Value => vec![verify_frame(3, None), call_frame(sink(), 0).value(1)],
            Kind::Revert => vec![verify_frame(3, None), call_frame(reverter(), 0)],
            Kind::Log => vec![verify_frame(3, None), call_frame(logger(), 0)],
            Kind::Expiry => vec![f(Mode::Verify, 0, Some(Address::new(ostia_frames::EXPIRY_VERIFIER)), EXPIRY_LIMIT, &FAR_DEADLINE.to_be_bytes()), verify_frame(3, None), call_frame(counter(), 0)],
            Kind::Sponsored => {
                let s = sponsor.expect("a sponsor");
                proofs.push(Proof::new(Level::L65, SPONSOR_SEED, &p));
                vec![verify_frame(2, None), verify_frame(1, Some(s)), call_frame(counter(), 0)]
            }
            Kind::Deploy => {
                let mut data = salt.expect("a salt").to_vec();
                data.extend_from_slice(&creation(level, level.signer(SENDER_SEED).key_hash()));
                vec![f(Mode::Default, 0, Some(factory_addr()), DEPLOY_LIMIT, &data), verify_frame(3, None), call_frame(counter(), 0)]
            }
        };
        let raw = make_tx(sender, &proofs, &rest, nonce);
        // A claim account's nonce is 1 at the start and its first approval makes it 2; a deployed account is created with 1 by the factory and the same approval makes it 2.
        self.nonces.insert(sender, if kind == Kind::Deploy { 2 } else { nonce + 1 });
        if kind == Kind::Deploy {
            self.deployed.insert(sender, (level, SENDER_SEED));
        }
        Item { raw, sender, label: label.to_string(), included: true, succeeds: kind.succeeds() }
    }

    /// The gas of each kind at each level, by the node's executor.
    fn calibrate(&mut self) {
        let saved = (self.alloc.clone(), self.nonces.clone(), self.deployed.clone(), self.fresh_used);
        let mut account = 60_000u16;
        for level in [Level::L65, Level::L87] {
            for kind in ALL_KINDS {
                // Two of the kind in one block, the second measured; each from an account of its own.
                let mut items = Vec::new();
                for i in 0..2u16 {
                    let (sender, salt) = if kind == Kind::Deploy {
                        let (a, s) = self.fresh(level);
                        (a, Some(s))
                    } else {
                        (self.pre_account(ROLE_SENDER, level, account + i), None)
                    };
                    let sponsor = if kind == Kind::Sponsored { Some(self.pre_account(ROLE_SPONSOR, Level::L65, account + i)) } else { None };
                    items.push(self.tx(kind, level, sender, salt, sponsor, "calibration"));
                }
                account += 2;
                let run = try_block(&self.p, &self.world(&BTreeMap::new(), &[]), &items.iter().map(|i| (i.sender, i.raw.clone())).collect::<Vec<_>>())
                    .unwrap_or_else(|(i, e)| panic!("calibration of {kind:?} at {level:?}: transaction {i} is refused: {e:?}"));
                self.est.insert((kind, level), run.per_tx[1]);
                let tx = FrameTransaction::from_envelope_bytes(Bytes::from(items[1].raw.clone())).expect("the calibration transaction decodes");
                self.reserve.insert((kind, level), tx.gas_limit());
            }
        }
        // The calibration accounts are not part of the plan.
        self.alloc = saved.0;
        self.nonces = saved.1;
        self.deployed = saved.2;
        self.fresh_used = saved.3;
    }

    /// The accounts of the genesis plus the state a block starts from: the nonces and the code of the accounts of earlier blocks.
    fn world(&self, pre_nonce: &BTreeMap<Address, u64>, pre_deployed: &[(Address, Level, u8)]) -> Vec<(Address, AccountInfo)> {
        let mut m = self.alloc.clone();
        for (a, n) in pre_nonce {
            if let Some(x) = m.get_mut(a) {
                x.nonce = *n;
            }
        }
        for (a, level, seed) in pre_deployed {
            if let Some(x) = m.get_mut(a) {
                x.code = claim_runtime(*level, level.signer(*seed).key_hash());
            }
        }
        m.iter().map(|(a, x)| (*a, info(x))).collect()
    }

    /// The state a block would start from now: the nonces of every contract account, and the deployed accounts.
    fn snapshot(&self) -> (BTreeMap<Address, u64>, Vec<(Address, Level, u8)>) {
        (self.nonces.clone(), self.deployed.iter().map(|(a, (l, s))| (*a, *l, *s)).collect())
    }

    fn push(&mut self, id: String, class: &str, mode: &'static str, start: (BTreeMap<Address, u64>, Vec<(Address, Level, u8)>), items: Vec<Item>) {
        self.blocks.push(Block { id, class: class.to_string(), mode, items, pre_nonce: start.0, pre_deployed: start.1 });
    }

    /// A block filled with transactions chosen from `kinds` in turn, as many as fit in the gas limit.
    fn fill(&mut self, id: String, class: &str, kinds: &[(Kind, Level)], base: u16) {
        let start = self.snapshot();
        let mut items = Vec::new();
        let mut used = 0u64;
        let (mut next65, mut next87, mut next_sponsor) = (base, base, base);
        let mut i = 0usize;
        let gas_limit = self.p.gas_limit;
        let margin = gas_limit / 200;
        loop {
            // The next kind that fits in what is left; stop when none of the kinds does.
            let mut chosen = None;
            for j in 0..kinds.len() {
                let (kind, level) = kinds[(i + j) % kinds.len()];
                if used + self.est[&(kind, level)] + margin / 10 <= gas_limit - margin / 5 && used + self.reserve[&(kind, level)] <= gas_limit {
                    chosen = Some((kind, level, (i + j) % kinds.len()));
                    break;
                }
            }
            let Some((kind, level, at)) = chosen else { break };
            i = at + 1;
            let (sender, salt) = if kind == Kind::Deploy {
                let (a, s) = self.fresh(level);
                (a, Some(s))
            } else {
                let idx = if level == Level::L65 { &mut next65 } else { &mut next87 };
                let a = self.sender(level, *idx);
                *idx += 1;
                (a, None)
            };
            let sponsor = if kind == Kind::Sponsored {
                let s = self.sponsor(next_sponsor);
                next_sponsor += 1;
                Some(s)
            } else {
                None
            };
            let label = format!("{}-{}-{}", kind.name(), level.name(), items.len());
            used += self.est[&(kind, level)];
            items.push(self.tx(kind, level, sender, salt, sponsor, &label));
        }
        self.push(id, class, "pool", start, items);
    }

    // ---- the classes ----

    /// The steps of the test account's CI path, at both levels.
    fn ci(&mut self) {
        let (a65, s65) = self.fresh(Level::L65);
        let (a87, s87) = self.fresh(Level::L87);
        let start = self.snapshot();
        let items = vec![
            self.tx(Kind::Deploy, Level::L65, a65, Some(s65), None, "first-send-deploys-65"),
            self.tx(Kind::Deploy, Level::L87, a87, Some(s87), None, "first-send-deploys-87"),
        ];
        self.push("ci-01-first-send".into(), "ci", "pool", start, items);
        let steps = [("ci-02-self-paid", Kind::Send), ("ci-03-atomic-batch", Kind::Batch), ("ci-05-batch-rolls-back", Kind::BatchRevert), ("ci-06-expiry-frame", Kind::Expiry)];
        for (id, kind) in steps {
            let start = self.snapshot();
            let items = vec![
                self.tx(kind, Level::L65, a65, None, None, &format!("{}-65", kind.name())),
                self.tx(kind, Level::L87, a87, None, None, &format!("{}-87", kind.name())),
            ];
            self.push(id.into(), "ci", "pool", start, items);
            if kind == Kind::Batch {
                // The sponsored sends: the sender at either level, the sponsor a second test account at ML-DSA-65.
                let start = self.snapshot();
                let (p0, p1) = (self.sponsor(0), self.sponsor(1));
                let items = vec![
                    self.tx(Kind::Sponsored, Level::L65, a65, None, Some(p0), "sponsored-65"),
                    self.tx(Kind::Sponsored, Level::L87, a87, None, Some(p1), "sponsored-87"),
                ];
                self.push("ci-04-sponsored".into(), "ci", "pool", start, items);
            }
        }
        self.refused_block();
        self.contract_verifier_block();
    }

    /// One block with a send whose proof frame is to a contract verifier that calls SHA-256 and ML-DSA-65 (the builder's list call: the pool refuses contract verifiers), so that the
    /// witness holds both precompiles' accounts.
    fn contract_verifier_block(&mut self) {
        let start = self.snapshot();
        let (verifier, sender) = (addr_of(ROLE_VERIFIER, 0, 0), addr_of(ROLE_VERIFIER, 0, 1));
        let key_hash = [7u8; 32];
        let input = mldsa65_vector();
        self.alloc.insert(verifier, Acct { balance: 0, nonce: 1, code: mldsa65_checked(&staticcall_empty(2)) });
        self.alloc.insert(sender, Acct { balance: BALANCE, nonce: 1, code: test_account_code(verifier, key_hash) });
        let mut data = key_hash.to_vec();
        data.extend_from_slice(&[0; 32]);
        data.extend_from_slice(&input);
        let raw = encode_big(sender, &[f(Mode::Proof, 0, Some(verifier), CONTRACT_VERIFIER_LIMIT, &data), verify_frame(3, None), call_frame(counter(), 0)], nz(1));
        self.nonces.insert(sender, 2);
        let item = Item { raw, sender, label: "send-to-a-contract-verifier".into(), included: true, succeeds: true };
        self.push("ci-09-contract-verifier".into(), "ci", "list", start, vec![item]);
    }

    /// One block offered a valid send and, beside it, each refused case (each from an account of its own).
    fn refused_block(&mut self) {
        let p = self.p;
        let start = self.snapshot();
        let valid_sender = self.sender(Level::L65, 0);
        let mut items = vec![self.tx(Kind::Send, Level::L65, valid_sender, None, None, "valid-send")];
        let neg = |this: &mut Self, idx: u16, label: &str, level: Level, proofs: Vec<Proof>, rest: Vec<F>, nonce_add: u64| -> Item {
            let a = addr_of(ROLE_NEG, level.tag(), idx);
            let key = level.signer(SENDER_SEED);
            this.alloc.insert(a, Acct { balance: BALANCE, nonce: 1, code: claim_runtime(level, key.key_hash()) });
            let raw = make_tx(a, &proofs, &rest, 1 + nonce_add);
            Item { raw, sender: a, label: label.to_string(), included: false, succeeds: false }
        };
        let send = || vec![verify_frame(3, None), call_frame(counter(), 0)];
        let with = |edit: Edit| {
            let mut pr = Proof::new(Level::L65, SENDER_SEED, &p);
            pr.edit = edit;
            vec![pr]
        };
        items.push(neg(self, 0, "forged-signature-65", Level::L65, with(Edit::FlipSignatureBit), send(), 0));
        items.push(neg(self, 1, "wrong-key-hash-65", Level::L65, with(Edit::FlipKeyHashBit), send(), 0));
        items.push(neg(self, 2, "short-proof-65", Level::L65, with(Edit::DropLastByte), send(), 0));
        let mut other_message = Proof::new(Level::L65, SENDER_SEED, &p);
        other_message.msg = [7u8; 32];
        items.push(neg(self, 3, "claim-over-another-message-65", Level::L65, vec![other_message], send(), 0));
        let mut other_level = Proof::new(Level::L87, SENDER_SEED, &p);
        other_level.target = Level::L65.verifier();
        other_level.limit = Level::L65.limit(&p);
        items.push(neg(self, 4, "other-levels-proof-to-0x7713", Level::L65, vec![other_level], send(), 0));
        let mut eip_address = Proof::new(Level::L65, SENDER_SEED, &p);
        eip_address.target = Address::new({
            let mut a = [0u8; 20];
            a[18] = 0x81;
            a[19] = 0xa1;
            a
        });
        items.push(neg(self, 5, "claim-to-0x81a1", Level::L65, vec![eip_address], send(), 0));
        items.push(neg(self, 6, "wrong-nonce-65", Level::L65, with(Edit::None), send(), 1));
        // An EOA's frame transaction: no proof frame, no code, so the default code runs in its VERIFY frame and cannot approve.
        let eoa = addr_of(ROLE_NEG, 0, 7);
        self.alloc.insert(eoa, Acct { balance: BALANCE, nonce: 0, code: Vec::new() });
        let eoa_nonce = self.alloc[&eoa].nonce;
        items.push(Item { raw: make_tx(eoa, &[], &send(), eoa_nonce), sender: eoa, label: "eoa-default-code".into(), included: false, succeeds: false });
        // The same valid send a second time: the account's nonce has moved by the first.
        let again = Item { included: false, label: "same-send-twice".into(), ..items[0].clone() };
        items.push(again);
        self.push("ci-07-refused-cases".into(), "ci", "list", start, items);
    }

    /// The sends of the price measurement, one to a block, each from an account of its own: the send of the CI path with its proof frame once and with 1 + 10 copies of it (the same
    /// claim and length). The pool's verification gas limit refuses the longer one, so these blocks are the builder's list call's.
    fn proof_frames(&mut self) {
        let p = self.p;
        for level in [Level::L65, Level::L87] {
            for (i, n) in [0usize, 10].into_iter().enumerate() {
                let start = self.snapshot();
                let sender = self.sender(level, 4_000 + i as u16);
                let nonce = self.nonce_of(sender);
                let proofs: Vec<Proof> = (0..=n).map(|_| Proof::new(level, SENDER_SEED, &p)).collect();
                let raw = make_tx(sender, &proofs, &[verify_frame(3, None), call_frame(counter(), 0)], nonce);
                self.nonces.insert(sender, nonce + 1);
                let item = Item { raw, sender, label: format!("send-{}-{}-proofs", level.name(), 1 + n), included: true, succeeds: true };
                self.push(format!("pf{}-n{n}", level.name()), "pf", "list", start, vec![item]);
            }
        }
    }

    /// Generated blocks: a seeded choice of kind, level and size.
    fn generated(&mut self, n: usize) {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for b in 0..n {
            let size = 8 + (next() % 20) as usize;
            let mut kinds = Vec::new();
            for _ in 0..size {
                let kind = ALL_KINDS[(next() % ALL_KINDS.len() as u64) as usize];
                let level = if next() % 3 == 0 { Level::L87 } else { Level::L65 };
                kinds.push((kind, level));
            }
            let start = self.snapshot();
            let mut items = Vec::new();
            let (mut next65, mut next87, mut next_sponsor) = (0u16, 0u16, 0u16);
            for (j, (kind, level)) in kinds.into_iter().enumerate() {
                let (sender, salt) = if kind == Kind::Deploy {
                    let (a, s) = self.fresh(level);
                    (a, Some(s))
                } else {
                    let idx = if level == Level::L65 { &mut next65 } else { &mut next87 };
                    let a = self.sender(level, 1_000 + *idx);
                    *idx += 1;
                    (a, None)
                };
                let sponsor = if kind == Kind::Sponsored {
                    let s = self.sponsor(100 + next_sponsor);
                    next_sponsor += 1;
                    Some(s)
                } else {
                    None
                };
                items.push(self.tx(kind, level, sender, salt, sponsor, &format!("{}-{}-{}", kind.name(), level.name(), j)));
            }
            self.push(format!("gen-{b:03}"), "gen", "pool", start, items);
        }
    }

    fn load(&mut self, n: usize) {
        for b in 0..n {
            self.fill(format!("load65-{b:03}"), "load65", &[(Kind::Send, Level::L65)], 0);
        }
        for b in 0..n {
            self.fill(format!("load87-{b:03}"), "load87", &[(Kind::Send, Level::L87)], 0);
        }
        // The mix: every kind of transaction, at both levels, in turn.
        let mixed: Vec<(Kind, Level)> = ALL_KINDS.iter().flat_map(|k| [(*k, Level::L65), (*k, Level::L87)]).collect();
        for b in 0..n {
            self.fill(format!("mixed-{b:03}"), "mixed", &mixed, 0);
        }
    }
}

impl Planner {
    /// The blocks that end the run, for the pre-check's cut: candidates filled to the gas limit from accounts that nothing else uses (a transaction the cut leaves out is never sent
    /// again, so the accounts must not come back), and, after them, a block of one send that shows the chain goes on.
    fn cut(&mut self) {
        self.fill("cut65-000".into(), "cut65", &[(Kind::Send, Level::L65)], 2_000);
        self.fill("cut87-000".into(), "cut87", &[(Kind::Send, Level::L87)], 2_000);
        let mixed: Vec<(Kind, Level)> = ALL_KINDS.iter().flat_map(|k| [(*k, Level::L65), (*k, Level::L87)]).collect();
        self.fill("cutmixed-000".into(), "cutmixed", &mixed, 2_500);
        let start = self.snapshot();
        let a = self.sender(Level::L65, 3_000);
        let item = self.tx(Kind::Send, Level::L65, a, None, None, "after-the-cut");
        self.push("after-cut-000".into(), "after", "pool", start, vec![item]);
    }
}

fn plan(load_blocks: usize, gen_blocks: usize) -> Planner {
    plan_with(prices(), load_blocks, gen_blocks)
}

fn plan_with(settings: Prices, load_blocks: usize, gen_blocks: usize) -> Planner {
    let mut p = Planner::new(settings);
    p.ci();
    p.proof_frames();
    p.generated(gen_blocks);
    p.load(load_blocks);
    p.cut();
    p
}

// ---- the node's own block executor ----

#[derive(Debug)]
struct Run {
    gas_used: u64,
    per_tx: Vec<u64>,
    /// The statuses of the frames of each transaction.
    statuses: Vec<Vec<u8>>,
}

fn executor_config(p: &Prices) -> OstiaEvmConfig {
    let spec = ChainSpecBuilder::mainnet().chain(Chain::from_id(CHAIN_ID)).osaka_activated().build();
    OstiaEvmConfig::new(Arc::new(spec), factory_for(p))
}

fn header(time: u64, gas_limit: u64) -> Header {
    Header {
        number: 1,
        timestamp: time,
        gas_limit,
        base_fee_per_gas: Some(BASE_FEE),
        beneficiary: COINBASE,
        parent_beacon_block_root: Some(B256::ZERO),
        excess_blob_gas: Some(0),
        blob_gas_used: Some(0),
        ..Default::default()
    }
}

/// Runs the transactions in order as one block over `world`; any transaction that the executor refuses is a panic with its text.
fn run_block(p: &Prices, world: &[(Address, AccountInfo)], txs: &[(Address, Vec<u8>)]) -> Run {
    try_block(p, world, txs).unwrap_or_else(|(i, e)| panic!("transaction {i} is refused: {e:?}"))
}

/// The same, with the first refusal (its index and the executor's error) as the error.
fn try_block(p: &Prices, world: &[(Address, AccountInfo)], txs: &[(Address, Vec<u8>)]) -> Result<Run, (usize, BlockExecutionError)> {
    let mut db = InMemoryDB::default();
    for (a, i) in world {
        db.insert_account_info(a, i.clone());
    }
    let config = executor_config(p);
    let header = header(T_FRAMES + 1_000, p.gas_limit);
    let env = config.evm_env(&header).unwrap();
    let evm = config.evm_with_env(db, env);
    let ctx = EthBlockExecutionCtx {
        tx_count_hint: Some(txs.len()),
        parent_hash: B256::ZERO,
        parent_beacon_block_root: header.parent_beacon_block_root,
        ommers: &[],
        withdrawals: Some(Cow::Owned(vec![])),
        extra_data: Bytes::new(),
        slot_number: None,
    };
    let mut executor = config.block_executor_factory().create_executor(evm, ctx);
    executor.apply_pre_execution_changes().unwrap();
    for (i, (sender, raw)) in txs.iter().enumerate() {
        let tx = FrameTransaction::from_envelope_bytes(Bytes::from(raw.clone())).expect("the transaction decodes");
        executor.execute_transaction(Recovered::new_unchecked(OstiaTx::Frame(tx), *sender)).map_err(|e| (i, e))?;
    }
    let output = executor.finish().unwrap();
    let mut per_tx = Vec::new();
    let mut statuses = Vec::new();
    let mut before = 0;
    for r in &output.receipts {
        let OstiaReceipt::Frame(r) = r else { panic!("a frame receipt") };
        let payload = r.payload();
        per_tx.push(payload.cumulative_gas_used - before);
        before = payload.cumulative_gas_used;
        statuses.push(payload.frame_receipts.iter().map(|f| f.status).collect());
    }
    Ok(Run { gas_used: output.result.gas_used, per_tx, statuses })
}

// ---- the files ----

fn hex_of(b: &[u8]) -> String {
    format!("0x{}", hex::encode(b))
}

fn alloc_json(alloc: &BTreeMap<Address, Acct>) -> Value {
    let mut m = serde_json::Map::new();
    for (a, x) in alloc {
        let mut o = serde_json::Map::new();
        o.insert("balance".into(), format!("0x{:x}", x.balance).into());
        if x.nonce != 0 {
            o.insert("nonce".into(), format!("0x{:x}", x.nonce).into());
        }
        if !x.code.is_empty() {
            o.insert("code".into(), hex_of(&x.code).into());
        }
        m.insert(hex::encode(a.as_slice()), Value::Object(o));
    }
    Value::Object(m)
}

fn item_json(i: &Item) -> Value {
    let tx = FrameTransaction::from_envelope_bytes(Bytes::from(i.raw.clone())).unwrap();
    json!({ "label": i.label, "raw": hex_of(&i.raw), "hash": hex_of(tx.tx_hash().as_slice()), "sender": hex_of(i.sender.as_slice()), "included": i.included, "succeeds": i.succeeds })
}

fn block_json(b: &Block, run: &Run) -> Value {
    json!({
        "id": b.id, "class": b.class, "mode": b.mode,
        "plannedGas": run.gas_used,
        "txs": b.items.iter().map(item_json).collect::<Vec<_>>(),
    })
}

/// The executor's run of a block: the transactions that are to be included, in order, over the state the block starts from.
fn run_planned(pl: &Planner, b: &Block) -> Run {
    let world = pl.world(&b.pre_nonce, &b.pre_deployed);
    let txs: Vec<(Address, Vec<u8>)> = b.items.iter().filter(|i| i.included).map(|i| (i.sender, i.raw.clone())).collect();
    run_block(&pl.p, &world, &txs)
}

fn corpus_files(pl: &Planner) -> (Value, Vec<(String, Value)>) {
    let mut blocks = Vec::new();
    let mut index = Vec::new();
    for b in &pl.blocks {
        let run = run_planned(pl, b);
        index.push(json!({ "id": b.id, "class": b.class, "mode": b.mode, "txs": b.items.len(), "included": b.items.iter().filter(|i| i.included).count(), "plannedGas": run.gas_used, "file": format!("blocks/{}.json", b.id) }));
        blocks.push((format!("blocks/{}.json", b.id), block_json(b, &run)));
    }
    let p = pl.p;
    let main = json!({
        "about": "The corpus of the differential run and the load run, made by node/tests/frames_corpus.rs. Every transaction is a type 0x06 transaction of the test account; the node builds the blocks.",
        "chainId": CHAIN_ID,
        "gasLimit": p.gas_limit,
        "times": { "mldsa": T_MLDSA, "mldsa87": p.time87(), "frames": T_FRAMES },
        "prices": { "base44": p.base44, "base65": p.base65, "perWord": p.per_word, "base87": p.base87, "mldsa65Gas": p.mldsa65_gas, "mldsa87Gas": p.mldsa87_gas,
                    "release": p.release.map(|r| json!({ "base44": r.base44, "base65": r.base65, "base87": r.base87, "perWord": r.per_word })) },
        "apps": { "counter": hex_of(counter().as_slice()), "store": hex_of(store().as_slice()), "reverter": hex_of(reverter().as_slice()), "logger": hex_of(logger().as_slice()), "sink": hex_of(sink().as_slice()), "factory": hex_of(factory_addr().as_slice()) },
        "estimatedGas": pl.est.iter().map(|((k, l), g)| (format!("{}-{}", k.name(), l.name()), json!(g))).collect::<serde_json::Map<_, _>>(),
        "alloc": alloc_json(&pl.alloc),
        "blocks": index,
    });
    (main, blocks)
}

fn env_count(name: &str, default: usize) -> usize {
    std::env::var(name).ok().map(|v| v.parse().unwrap_or_else(|_| panic!("{name} is a number"))).unwrap_or(default)
}

// ---- the tests ----

#[test]
fn the_prices_file_is_the_live_settings_and_the_proof_limits_follow_it() {
    let p = prices();
    let fixture: Value = serde_json::from_str(include_str!("frame-send.json")).unwrap();
    assert_eq!(p.mldsa65_gas, fixture["rule"]["mldsa65Gas"].as_u64().unwrap());
    assert_eq!(p.mldsa87_gas, fixture["rule"]["mldsa87Gas"].as_u64().unwrap());
    assert_eq!(Level::L65.limit(&p), p.mldsa65_gas + 100);
    // A price file with other gas moves the proof frames' limit and nothing else.
    let moved = Prices { mldsa65_gas: p.mldsa65_gas + 1_000, ..p };
    assert_eq!(Level::L65.limit(&moved), Level::L65.limit(&p) + 1_000);
    assert_eq!(Level::L87.limit(&moved), Level::L87.limit(&p));
}

const RELEASE_PRICES: &str = include_str!("../../tests/frames/differential/prices-release.json");

/// A send of `level` whose proof frame has this limit, from a claim account of the planner's.
fn send_with_proof_limit(pl: &mut Planner, level: Level, limit: u64) -> (Address, Vec<u8>) {
    let a = pl.sender(level, 0);
    let proof = Proof { limit, ..Proof::new(level, SENDER_SEED, &pl.p) };
    let rest = vec![verify_frame(3, None), call_frame(counter(), 0)];
    (a, make_tx(a, &[proof], &rest, pl.nonce_of(a)))
}

#[test]
fn the_release_prices_file_has_todays_prices_as_its_first_entry_and_the_release_from_the_rule_sets_time() {
    let today = parse_prices(DEFAULT_PRICES, DEFAULT_GAS_LIMIT);
    let release = parse_prices(RELEASE_PRICES, DEFAULT_GAS_LIMIT);
    assert_eq!(today.release, None);
    assert_eq!(today.time87(), T_87);
    assert_eq!((release.base44, release.base65, release.per_word, release.base87), (today.base44, today.base65, today.per_word, today.base87));
    assert_eq!(release.release, Some(ReleasePrices { base44: 24_057, base65: 37_380, base87: 56_743, per_word: 6 }));
    assert_eq!((release.mldsa65_gas, release.mldsa87_gas), (37_800, 57_300));
    // 0x14 starts where the new prices do and where the rule set does: one moment.
    assert_eq!(release.time87(), T_FRAMES);
    let (main, _) = corpus_files(&plan_with(release, 1, 1));
    assert_eq!(main["times"], json!({ "mldsa": T_MLDSA, "mldsa87": T_FRAMES, "frames": T_FRAMES }));
    assert_eq!(main["prices"]["release"], json!({ "base44": 24_057, "base65": 37_380, "base87": 56_743, "perWord": 6 }));
}

#[test]
fn the_executor_runs_on_the_schedule_of_the_config_and_enforces_the_release_gas_of_the_rule_set() {
    let release = parse_prices(RELEASE_PRICES, DEFAULT_GAS_LIMIT);
    let today = parse_prices(DEFAULT_PRICES, DEFAULT_GAS_LIMIT);
    let schedule = schedule_for(&release);
    assert_eq!(schedule.at(T_FRAMES - 1).base65, 65_720);
    assert_eq!(schedule.at(T_FRAMES).base65, 37_380);
    assert_eq!(schedule.at(T_FRAMES).l87.map(|l| l.base87), Some(56_743));
    assert_eq!(schedule.at(T_FRAMES).per_word, 6);
    assert_eq!(schedule_for(&today).at(T_FRAMES + 1_000), schedule_for(&today).at(0), "today's shape has one entry");
    // The executor enforces the verifier gas of rule set 1: a proof frame whose limit is the release's verifier gas and the warm access runs under the release's config and is refused under today's
    // (its gas is below the 66,200 that config asks), and one gas less is refused under both.
    for (level, today_gas, release_gas) in [(Level::L65, today.mldsa65_gas, release.mldsa65_gas), (Level::L87, today.mldsa87_gas, release.mldsa87_gas)] {
        let mut pl = Planner::new(release);
        let (sender, exact) = send_with_proof_limit(&mut pl, level, ENTRY_GAS + release_gas);
        let (_, short) = send_with_proof_limit(&mut pl, level, ENTRY_GAS + release_gas - 1);
        let world = pl.world(&BTreeMap::new(), &[]);
        assert!(release_gas < today_gas);
        assert!(try_block(&release, &world, &[(sender, exact.clone())]).is_ok(), "{level:?}: the release's gas is enough under the release's config");
        assert!(try_block(&release, &world, &[(sender, short.clone())]).is_err(), "{level:?}: one gas less is not");
        assert!(try_block(&today, &world, &[(sender, exact)]).is_err(), "{level:?}: the release's gas is not enough under today's config");
    }
}

/// The chain config `diff.py config` writes for these prices and the corpus's times, as the chain config the reader takes.
fn driver_config(prices_file: Option<&str>, p: &Prices) -> Value {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut cmd = std::process::Command::new("python3");
    cmd.arg(root.join("tests/frames/differential/diff.py")).arg("config");
    if let Some(f) = prices_file {
        cmd.arg("--prices").arg(root.join("tests/frames/differential").join(f));
    }
    let out = cmd.args(["--mldsa", &T_MLDSA.to_string(), "--mldsa87", &p.time87().to_string(), "--frames", &T_FRAMES.to_string()]).output().expect("python3 runs diff.py");
    assert!(out.status.success(), "diff.py config: {}", String::from_utf8_lossy(&out.stderr));
    let mut config: Value = serde_json::from_slice(&out.stdout).expect("diff.py config prints JSON");
    config["chainId"] = json!(CHAIN_ID);
    config
}

#[test]
fn the_config_the_driver_writes_is_one_the_reader_of_the_node_and_the_guest_takes_and_the_executors_schedule_is_its_schedule() {
    for file in [None, Some("prices-release.json")] {
        let p = if file.is_some() { parse_prices(RELEASE_PRICES, DEFAULT_GAS_LIMIT) } else { parse_prices(DEFAULT_PRICES, DEFAULT_GAS_LIMIT) };
        let config = driver_config(file, &p);
        let schedule = ostia_frames::mldsa_schedule_from_config(&config).expect("the schedule is valid").expect("ostiaMlDsa");
        let rules = ostia_frames::settings_from_config(&config, Some(&schedule), None).expect("the reader takes the rule sets").expect("ostiaFrames");
        assert_eq!((rules.len, rules.entries[0].time, rules.entries[0].gas), (1, T_FRAMES, [Some(p.mldsa65_gas), Some(p.mldsa87_gas), None]));
        // The schedule the corpus's executor runs on is the reader's, at every time that matters.
        let mine = schedule_for(&p);
        for t in [0, T_MLDSA, T_87 - 1, T_87, T_FRAMES - 1, T_FRAMES, T_FRAMES + 1_000, u64::MAX] {
            assert_eq!(schedule.at(t), mine.at(t), "{file:?} at {t}");
        }
        assert_eq!(config["ostiaMlDsa"].get("prices").is_some(), file.is_some());
    }
}

#[test]
fn the_release_verifier_gas_under_a_flat_config_is_what_the_reader_refused() {
    // The flat file the run used to write for the release's numbers: today's prices from genesis and the release's verifier gas. The reader refuses it (a verifier's gas below its cost).
    let release = parse_prices(RELEASE_PRICES, DEFAULT_GAS_LIMIT);
    let mut config = driver_config(None, &release);
    let g = &mut config["ostiaFrames"][0];
    g["mldsa65Gas"] = json!(release.mldsa65_gas);
    g["mldsa87Gas"] = json!(release.mldsa87_gas);
    let schedule = ostia_frames::mldsa_schedule_from_config(&config).unwrap().unwrap();
    assert!(schedule.prices().is_empty());
    assert_eq!(ostia_frames::settings_from_config(&config, Some(&schedule), None).err(), Some(ostia_frames::ConfigError::VerifierGasBelowCost(ostia_frames::MLDSA65_VERIFIER)));
}

#[test]
fn the_accounts_do_not_collide_and_the_claim_runtime_is_the_creation_codes() {
    let key = key65(SENDER_SEED);
    let runtime = claim_runtime(Level::L65, key.key_hash());
    // The runtime the constructor writes is what the test account's own bytes say: its key hash and its verifier.
    assert_eq!(runtime.len(), 50);
    assert_eq!(runtime[4..36], key.key_hash());
    let pl = Planner::new(prices());
    assert!(pl.alloc.keys().all(|a| a.as_slice()[0] == 0xe5 || a.as_slice() == &ostia_frames::EXPIRY_VERIFIER[..]));
    assert!(pl.alloc.len() < 20, "the calibration leaves nothing behind: {}", pl.alloc.len());
    assert_ne!(factory_addr(), counter());
    // A fresh account is the factory's CREATE2 address, and differs by level and by salt.
    let mut pl = pl;
    let (a, _) = pl.fresh(Level::L65);
    let (b, _) = pl.fresh(Level::L65);
    let (c, _) = pl.fresh(Level::L87);
    assert!(a != b && b != c && a != c);
}

#[test]
fn every_block_of_the_corpus_runs_in_the_nodes_executor_and_the_load_blocks_are_full() {
    let pl = plan(env_count("FRAMES_LOAD_BLOCKS", 2), env_count("FRAMES_GEN_BLOCKS", 3));
    assert!(pl.blocks.len() >= 10);
    for b in &pl.blocks {
        let run = run_planned(&pl, b);
        let included: Vec<&Item> = b.items.iter().filter(|i| i.included).collect();
        assert_eq!(run.per_tx.len(), included.len(), "{}: every transaction that is to be included runs", b.id);
        for (item, statuses) in included.iter().zip(&run.statuses) {
            if item.succeeds {
                assert!(statuses.iter().all(|s| *s == 1), "{} {}: the frames succeed, got {statuses:?}", b.id, item.label);
            } else {
                assert!(statuses.iter().any(|s| *s != 1), "{} {}: a frame fails or is skipped, got {statuses:?}", b.id, item.label);
            }
        }
        let limit = pl.p.gas_limit;
        assert!(run.gas_used <= limit, "{}: {} gas is over the limit", b.id, run.gas_used);
        if matches!(b.class.as_str(), "load65" | "load87" | "mixed" | "cut65" | "cut87" | "cutmixed") {
            // The most one transaction costs is about 600,000, so a block that is filled is within 2 per cent of the limit.
            assert!(run.gas_used >= limit / 100 * 98, "{}: {} gas is not near the limit {}", b.id, run.gas_used, limit);
        }
    }
    // The classes are all there, and the mixed blocks hold more than one kind and both levels.
    for class in ["ci", "gen", "load65", "load87", "mixed", "cut65", "cut87", "cutmixed", "after"] {
        assert!(pl.blocks.iter().any(|b| b.class == class), "no block of class {class}");
    }
    let mixed = pl.blocks.iter().find(|b| b.class == "mixed").unwrap();
    let labels: std::collections::BTreeSet<&str> = mixed.items.iter().map(|i| i.label.split('-').next().unwrap()).collect();
    assert!(labels.len() >= 5, "{labels:?}");
    assert!(mixed.items.iter().any(|i| i.label.contains("-87-")) && mixed.items.iter().any(|i| i.label.contains("-65-")));
}

#[test]
fn the_gas_limit_is_a_setting_of_the_run_and_the_blocks_follow_it() {
    // TestNet's limit is the default; the repository's own chain starts at 30,000,000.
    assert_eq!(DEFAULT_GAS_LIMIT, 60_000_000);
    let mut sizes = Vec::new();
    for limit in [30_000_000u64, 60_000_000] {
        let pl = plan_with(Prices { gas_limit: limit, ..prices() }, 1, 1);
        let (main, _) = corpus_files(&pl);
        assert_eq!(main["gasLimit"].as_u64(), Some(limit), "the corpus names the limit it was made for");
        for class in ["load65", "load87", "mixed", "cut65", "cut87", "cutmixed"] {
            let b = pl.blocks.iter().find(|b| b.class == class).unwrap();
            let run = run_planned(&pl, b);
            assert!(run.gas_used <= limit && run.gas_used >= limit / 100 * 98, "{} at {limit}: {} gas", b.id, run.gas_used);
            if class == "load65" {
                sizes.push(b.items.len());
            }
        }
    }
    // Twice the limit holds about twice the sends.
    assert!(sizes[1] > sizes[0] * 19 / 10 && sizes[1] < sizes[0] * 21 / 10, "{sizes:?}");
}

#[test]
fn each_refused_case_is_an_invalid_transaction_to_the_executor_and_the_valid_twin_runs() {
    let pl = plan(1, 1);
    let b = pl.blocks.iter().find(|b| b.id == "ci-07-refused-cases").unwrap();
    let world = pl.world(&b.pre_nonce, &b.pre_deployed);
    let valid = b.items.iter().find(|i| i.label == "valid-send").unwrap();
    assert!(try_block(&pl.p, &world, &[(valid.sender, valid.raw.clone())]).is_ok(), "the valid twin runs");
    for i in b.items.iter().filter(|i| !i.included) {
        let txs = if i.label == "same-send-twice" { vec![(valid.sender, valid.raw.clone()), (i.sender, i.raw.clone())] } else { vec![(i.sender, i.raw.clone())] };
        let at = txs.len() - 1;
        match try_block(&pl.p, &world, &txs) {
            Err((n, BlockExecutionError::Validation(BlockValidationError::InvalidTx { .. }))) => assert_eq!(n, at, "{}: refused at the offered transaction", i.label),
            Err((_, e)) => panic!("{}: a fatal error of the block, not an invalid transaction: {e:?}", i.label),
            Ok(_) => panic!("{}: the executor ran it", i.label),
        }
    }
    assert!(b.items.iter().filter(|i| !i.included).count() >= 9, "every refused case of the design is offered");
}

#[test]
fn the_proof_frame_blocks_hold_one_send_with_one_and_with_eleven_proof_frames() {
    let pl = plan(0, 0);
    let blocks: Vec<&Block> = pl.blocks.iter().filter(|b| b.class == "pf").collect();
    assert_eq!(blocks.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["pf65-n0", "pf65-n10", "pf87-n0", "pf87-n10"]);
    for b in blocks {
        assert_eq!(b.mode, "list", "{}: the pool's verification gas limit refuses eleven proof frames", b.id);
        let [item] = b.items.as_slice() else { panic!("{}: one send", b.id) };
        let tx = ostia_frames::decode(&item.raw).unwrap();
        let frames = &tx.frames[..tx.n_frames];
        let proofs: Vec<&Frame> = frames.iter().filter(|f| f.mode == Mode::Proof).collect();
        let level = if b.id.starts_with("pf65") { Level::L65 } else { Level::L87 };
        assert_eq!(proofs.len(), if b.id.ends_with("n10") { 11 } else { 1 }, "{}", b.id);
        assert!(proofs.iter().all(|f| f.target == Some(level.verifier().0 .0) && f.data == proofs[0].data), "{}: the same claim and length each time", b.id);
    }
}

#[test]
fn a_deploying_send_creates_the_account_at_its_create2_address() {
    let mut pl = Planner::new(prices());
    let (a, salt) = pl.fresh(Level::L65);
    let item = pl.tx(Kind::Deploy, Level::L65, a, Some(salt), None, "deploy");
    let run = run_block(&pl.p, &pl.world(&BTreeMap::new(), &[]), &[(item.sender, item.raw.clone())]);
    assert_eq!(run.statuses[0], vec![1, 1, 1, 1], "proof, deploy, verify and call all succeed");
    // The second send from it is at nonce 2: the creation made it 1 and the approval 2 (design 3.3).
    assert_eq!(pl.nonce_of(a), 2);
}

#[test]
fn the_fresh_accounts_have_distinct_salts_and_distinct_create2_addresses() {
    let mut pl = Planner::new(prices());
    let mut salts = std::collections::BTreeSet::new();
    let mut addrs = std::collections::BTreeSet::new();
    for level in [Level::L65, Level::L87] {
        for _ in 0..3 {
            let (a, salt) = pl.fresh(level);
            assert!(salts.insert(salt), "a salt is used once");
            assert!(addrs.insert(a), "an address is used once");
            let key = level.signer(SENDER_SEED);
            assert_eq!(a, create2(factory_addr(), salt, &creation(level, key.key_hash())), "the address is the factory's CREATE2 address of the salt");
        }
    }
    assert_eq!(salts.len(), 6);
}

#[test]
fn the_corpus_is_the_same_each_time_it_is_made() {
    let digest = |pl: &Planner| {
        let (main, blocks) = corpus_files(pl);
        let mut all = serde_json::to_vec(&main).unwrap();
        for (_, b) in blocks {
            all.extend(serde_json::to_vec(&b).unwrap());
        }
        keccak256(&all)
    };
    assert_eq!(digest(&plan(1, 2)), digest(&plan(1, 2)));
}

/// Writes the corpus: `FRAMES_CORPUS_OUT=DIR cargo test --release --test frames_corpus write_corpus -- --ignored`.
#[test]
#[ignore = "writes the corpus into FRAMES_CORPUS_OUT"]
fn write_corpus() {
    let out = std::path::PathBuf::from(std::env::var("FRAMES_CORPUS_OUT").expect("FRAMES_CORPUS_OUT names the folder"));
    std::fs::create_dir_all(out.join("blocks")).unwrap();
    let pl = plan(env_count("FRAMES_LOAD_BLOCKS", 25), env_count("FRAMES_GEN_BLOCKS", 20));
    let (main, blocks) = corpus_files(&pl);
    for (name, b) in blocks {
        std::fs::write(out.join(name), serde_json::to_vec(&b).unwrap()).unwrap();
    }
    std::fs::write(out.join("corpus.json"), serde_json::to_vec_pretty(&main).unwrap()).unwrap();
    println!("wrote {} blocks into {}", pl.blocks.len(), out.display());
}
