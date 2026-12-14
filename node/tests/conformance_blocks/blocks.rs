// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The blocks the proven program must refuse (design 5.5 item 8), built by the node.
//!
//! Each case is a valid block that the node builds and executes (its roots are the node's), with one thing changed in the one frame transaction
//! it holds, the transactions root recomputed and the roots of the header left as they were. Every case runs with the pre-state of the valid block
//! as its witness, so a refusal is for the rule of the changed thing, never for a node of the witness that is missing or a root that no longer
//! matches. The cases are written in the specs' blockchain-test format into `tests/frames/conformance/blocks`, with the rule each must be refused
//! for (`expectRule`), and both engines replay them; the test checks that the folder is what the node builds (`FRAMES_WRITE_BLOCKS=1` writes it).

use std::{collections::BTreeMap, path::PathBuf};

use alloy_consensus::{constants::EMPTY_OMMER_ROOT_HASH, BlockBody, Header};
use alloy_eips::eip7685::EMPTY_REQUESTS_HASH;
use alloy_primitives::{Address, Bytes, B256, U256};
use alloy_trie::{root::ordered_trie_root_with_encoder, EMPTY_ROOT_HASH};
use ostia_frames::Mode;
use ostia_node::{FrameTransaction, OstiaBlock};
use serde_json::{json, Value};

use super::{
    common::{key128s, key65, key87, Signer, APP, COINBASE, OTHER, SENDER, STORE},
    config_for,
    fixture::{rule_set_2_time, world_root, Acct, World},
    execute,
};

/// The chain id of the EELS fixtures, so that the zkVM runs of every folder share the ELFs of two chain configs.
const CHAIN_ID: u64 = 1;
const BLOCK_TIME: u64 = 1_000_000;
const TRANSITION: u64 = 15_000;
/// The fixture network with rule set 2 (the SLH-DSA precompiles and the verifier at `0x7715`) from its time, which `fixture::rule_set_2_time` gives.
const RS2: &str = "OstiaRuleSet2AtTime30k";
/// A contract that calls what its transaction says, and the contract verifier of the pure-context cases: an address of the form the test account loads (18 zero bytes, then two).
const CALLER: Address = Address::new([0xa1; 20]);
const CONTRACT_VERIFIER: Address = Address::new([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xc1, 0xc1]);
const BASE_FEE: u64 = 7;
const GAS_LIMIT: u64 = 30_000_000;
const MAX_FEE: u64 = 100_000_000_000;
const EXECUTION: &str = "TransactionException.TYPE_6_INVALID_FRAME_EXECUTION";
const FORMAT: &str = "TransactionException.TYPE_6_INVALID_FRAME_FORMAT";

// ---- the account and the transaction ----

/// The test account of `accounts/frames/`, straight-line: `APPROVE(0, 0, FRAMEPARAM(TXPARAM(0x0a), 6) * HASCLAIM(verifier, key hash, TXPARAM(0x08)))`: the scope its
/// frame allows, if the transaction proves the account's claim, and no scope otherwise.
fn account_code(verifier: Address, key_hash: [u8; 32]) -> Vec<u8> {
    let mut c = vec![0x60, 0x08, 0xb0, 0x7f];
    c.extend_from_slice(&key_hash);
    c.extend_from_slice(&[0x61, verifier.0[18], verifier.0[19], 0xb4, 0x60, 0x06, 0x60, 0x0a, 0xb0, 0xb3, 0x02, 0x5f, 0x5f, 0xaa]);
    c
}

#[derive(Clone)]
struct Fr {
    mode: Mode,
    flags: u8,
    target: Option<Address>,
    limit: u64,
    state_limit: u64,
    data: Vec<u8>,
}

/// The proof frame's limit that holds under the replay's rule set (the verifiers' gas of the release, 37,800 and 57,300, and G for `0x7715`) and not one gas less: the gas and the
/// warm access of 100. A contract verifier's is its own limit.
fn release_limit(key: &dyn Signer) -> u64 {
    match key.verifier() {
        v if v == Address::new(ostia_frames::MLDSA65_VERIFIER) => 37_900,
        v if v == Address::new(ostia_frames::MLDSA87_VERIFIER) => 57_400,
        _ => key.limit(),
    }
}

fn fr(mode: Mode, flags: u8, target: Option<Address>, limit: u64) -> Fr {
    Fr { mode, flags, target, limit, state_limit: 0, data: vec![] }
}

fn verify() -> Fr {
    fr(Mode::Verify, 3, None, 40_000)
}

fn call(target: Address, limit: u64) -> Fr {
    fr(Mode::Sender, 0, Some(target), limit)
}

fn encode(frames: &[Fr], nonce: u64, max_fee: u64, blob_raw: &[u8]) -> Vec<u8> {
    let mut tx = ostia_frames::FrameTx::new(ostia_frames::U256::from_u64(CHAIN_ID), nonce, SENDER.0 .0);
    for (i, f) in frames.iter().enumerate() {
        tx.frames[i] = ostia_frames::Frame {
            mode: f.mode,
            flags: f.flags,
            target: f.target.map(|t| t.0 .0),
            exec_limit: f.limit,
            state_limit: f.state_limit,
            value: ostia_frames::U256::ZERO,
            data: &f.data,
        };
    }
    tx.n_frames = frames.len();
    tx.max_fee = ostia_frames::U256::from_u64(max_fee);
    tx.max_priority_fee_per_gas = ostia_frames::U256::from_u64(10);
    tx.blob_count = blob_raw.len() / 33;
    tx.blob_raw = blob_raw;
    let mut out = vec![0u8; ostia_frames::encoded_len(&tx)];
    let n = ostia_frames::encode(&tx, &mut out).unwrap();
    out.truncate(n);
    out
}

fn sig_hash(raw: &[u8]) -> Vec<u8> {
    FrameTransaction::from_envelope_bytes(Bytes::from(raw.to_vec())).unwrap().sig_hash().to_vec()
}

/// The proof frame of a send, and what is changed in it.
struct Proof<'a> {
    key: &'a dyn Signer,
    claim_key: [u8; 32],
    target: Address,
    limit: u64,
    proof_len: usize,
    flip_a_bit: bool,
    /// The proof bytes of another key, in place of this one's.
    proof_of: Option<&'a dyn Signer>,
}

impl<'a> Proof<'a> {
    fn of(key: &'a dyn Signer) -> Self {
        let proof_len = key.pk().len() + key.sign(&[0; 32]).len();
        Self { key, claim_key: key.key_hash(), target: key.verifier(), limit: release_limit(key), proof_len, flip_a_bit: false, proof_of: None }
    }
}

/// `[proof frame, rest]`, the proof signed over the signature hash of the transaction as it is (the proof's bytes are not in the hash, only their number).
fn proof_tx(p: &Proof<'_>, rest: &[Fr], nonce: u64, max_fee: u64, blob_raw: &[u8]) -> Vec<u8> {
    let build = |proof: &[u8]| {
        let mut data = p.claim_key.to_vec();
        data.extend_from_slice(&[0; 32]);
        data.extend_from_slice(proof);
        let mut frames = vec![fr(Mode::Proof, 0, Some(p.target), p.limit)];
        frames[0].data = data;
        frames.extend_from_slice(rest);
        encode(&frames, nonce, max_fee, blob_raw)
    };
    let signer = p.proof_of.unwrap_or(p.key);
    let hash = sig_hash(&build(&vec![0u8; p.proof_len]));
    let mut proof = signer.pk();
    proof.extend_from_slice(&signer.sign(&hash));
    proof.resize(p.proof_len, 0);
    if p.flip_a_bit {
        let last = proof.len() - 1;
        proof[last] ^= 1;
    }
    build(&proof)
}

/// The nonce of the sender's account in the pre-state: the one a transaction from it must carry.
fn account_nonce(key: &dyn Signer) -> u64 {
    world(key, &[])[&SENDER].nonce
}

/// The valid send of a key: `[proof, VERIFY, SENDER frame that calls the app]`, at the account's nonce.
fn send(key: &dyn Signer) -> Vec<u8> {
    proof_tx(&Proof::of(key), &[verify(), call(APP, 100_000)], account_nonce(key), MAX_FEE, &[])
}

fn raw_of(key: &dyn Signer, rest: &[Fr], nonce: u64, max_fee: u64) -> Vec<u8> {
    proof_tx(&Proof::of(key), rest, nonce, max_fee, &[])
}

// ---- the blocks ----

fn world(key: &dyn Signer, contracts: &[(Address, Vec<u8>)]) -> World {
    let mut w = World::new();
    w.insert(SENDER, Acct { nonce: 1, balance: U256::from(10u64).pow(U256::from(18)), code: account_code(key.verifier(), key.key_hash()), ..Default::default() });
    w.insert(APP, Acct { nonce: 1, code: STORE.to_vec(), ..Default::default() });
    // A funded account with no code: its VERIFY frame runs the default code.
    w.insert(OTHER, Acct { balance: U256::from(1_000u64), ..Default::default() });
    for (address, code) in contracts {
        w.insert(*address, Acct { nonce: 1, code: code.clone(), ..Default::default() });
    }
    w
}

fn header_of(parent: &Header, number: u64, time: u64, txs_root: B256) -> Header {
    Header {
        parent_hash: parent.hash_slow(),
        ommers_hash: EMPTY_OMMER_ROOT_HASH,
        beneficiary: COINBASE,
        transactions_root: txs_root,
        difficulty: U256::ZERO,
        number,
        gas_limit: GAS_LIMIT,
        timestamp: time,
        base_fee_per_gas: Some(BASE_FEE),
        withdrawals_root: Some(EMPTY_ROOT_HASH),
        blob_gas_used: Some(0),
        excess_blob_gas: Some(0),
        parent_beacon_block_root: Some(B256::ZERO),
        requests_hash: Some(EMPTY_REQUESTS_HASH),
        ..Default::default()
    }
}

/// The transactions root of a block that holds the one transaction `raw`.
fn txs_root(raw: &[u8]) -> B256 {
    ordered_trie_root_with_encoder(&[raw.to_vec()], |x, out| out.extend_from_slice(x))
}

fn list(items: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![];
    alloy_rlp::Header { list: true, payload_length: items.iter().map(Vec::len).sum() }.encode(&mut out);
    for i in items {
        out.extend_from_slice(i);
    }
    out
}

/// The RLP of a block whose body is the one transaction `raw` (a type byte and a payload), written from the bytes so that a transaction the node cannot read can be in it.
fn block_rlp(header: &Header, raw: &[u8]) -> Vec<u8> {
    let mut tx = vec![];
    alloy_rlp::Encodable::encode(&Bytes::copy_from_slice(raw), &mut tx);
    list(&[alloy_rlp::encode(header), list(&[tx]), vec![0xc0], vec![0xc0]])
}

fn decode_block(rlp: &[u8]) -> OstiaBlock {
    alloy_rlp::Decodable::decode(&mut &rlp[..]).expect("a block")
}

fn hex(b: &[u8]) -> String {
    format!("0x{}", alloy_primitives::hex::encode(b))
}

fn world_json(w: &World) -> Value {
    let mut out = serde_json::Map::new();
    for (a, x) in w {
        let storage: BTreeMap<String, String> = x.storage.iter().map(|(k, v)| (format!("{k:#x}"), format!("{v:#x}"))).collect();
        out.insert(format!("{a:#x}"), json!({ "nonce": format!("{:#x}", x.nonce), "balance": format!("{:#x}", x.balance), "code": hex(&x.code), "storage": storage }));
    }
    Value::Object(out)
}

/// What a case says it is.
struct Case {
    name: String,
    description: String,
    network: &'static str,
    key: &'static dyn Signer,
    raw: Vec<u8>,
    time: u64,
    /// `None`: a valid block; `Some((class, rule))`: refused for the rule.
    refused: Option<(&'static str, &'static str)>,
    /// Contracts in the pre-state, at their addresses.
    contracts: Vec<(Address, Vec<u8>)>,
    /// Valid blocks before this one, `(time, the transaction)`, each on the state the one before left.
    before: Vec<(u64, Vec<u8>)>,
}

fn case_json(c: &Case) -> Value {
    let frames_at = super::fixture::frames_time(c.network).expect("a network of the harness");
    let config = config_for(CHAIN_ID, frames_at, rule_set_2_time(c.network));
    let pre = world(c.key, &c.contracts);
    let genesis = Header { number: 0, timestamp: 0, gas_used: GAS_LIMIT / 2, state_root: world_root(&pre), ..header_of(&Header::default(), 0, 0, EMPTY_ROOT_HASH) };
    let genesis_block = OstiaBlock { header: genesis.clone(), body: BlockBody { transactions: vec![], ommers: vec![], withdrawals: Some(Default::default()) } };

    // A valid block, as the node builds it on a state: its roots are the node's.
    let build = |parent: &Header, time: u64, raw: &[u8], state: &World, hashes: &BTreeMap<u64, B256>| {
        let mut header = header_of(parent, parent.number + 1, time, txs_root(raw));
        let provisional = decode_block(&block_rlp(&header, raw));
        let built = execute(&config, &provisional, state, hashes).expect("the node executes the valid block");
        header.state_root = built.state_root;
        header.receipts_root = built.receipts_root;
        header.gas_used = built.gas_used;
        header.logs_bloom = built.bloom;
        (header, built.world)
    };

    // The blocks before this one.
    let (mut parent, mut state, mut hashes) = (genesis.clone(), pre.clone(), BTreeMap::from([(0u64, genesis.hash_slow())]));
    let mut entries = vec![];
    for (time, raw) in &c.before {
        let (header, world) = build(&parent, *time, raw, &state, &hashes);
        entries.push(json!({ "rlp": hex(&block_rlp(&header, raw)) }));
        hashes.insert(header.number, header.hash_slow());
        (parent, state) = (header, world);
    }

    // The valid block of this one: the case's own, or, for a refused case, the valid send that it changes.
    let valid_raw = if c.refused.is_none() { c.raw.clone() } else { send(c.key) };
    let valid_time = match c.network {
        "OsakaToOstiaAtTime15k" => TRANSITION,
        _ if c.refused.is_some() => BLOCK_TIME,
        _ => c.time,
    };
    let (valid_header, valid_world) = build(&parent, valid_time, &valid_raw, &state, &hashes);

    let (block, post, last, exception) = match c.refused {
        None => {
            let hash = valid_header.hash_slow();
            (block_rlp(&valid_header, &valid_raw), valid_world, hash, None)
        }
        Some(refusal) => {
            // The header of the valid block, with its roots, and the transaction changed: the transactions root is recomputed, and the time may be the case's own.
            let mut header = valid_header;
            header.timestamp = c.time;
            header.transactions_root = txs_root(&c.raw);
            (block_rlp(&header, &c.raw), state, parent.hash_slow(), Some(refusal))
        }
    };
    let mut entry = json!({ "rlp": hex(&block) });
    if let Some((class, rule)) = exception {
        entry["expectException"] = json!(class);
        entry["expectRule"] = json!(rule);
    }
    entries.push(entry);
    json!({
        c.name.clone(): {
            "_info": { "fixture-format": "blockchain_test", "description": c.description },
            "network": c.network,
            "config": { "chainid": format!("{CHAIN_ID:#x}") },
            "genesisBlockHeader": { "stateRoot": format!("{:#x}", genesis.state_root) },
            "genesisRLP": hex(&alloy_rlp::encode(&genesis_block)),
            "pre": world_json(&pre),
            "blocks": entries,
            "postState": world_json(&post),
            "lastblockhash": format!("{last:#x}"),
        }
    })
}

// ---- the list ----

fn required_max_fee(raw: &[u8]) -> u64 {
    let tx = ostia_frames::decode(raw).unwrap();
    let rules = ostia_frames::rules_at(Some(&super::frame_settings(0)), Some(&super::mldsa_settings()), None, BLOCK_TIME).expect("the rule set");
    let anchors = ostia_frames::static_checks(&tx, &rules).expect("the static rules");
    anchors.max_gas * BASE_FEE
}

fn add(out: &mut Vec<Case>, name: &str, description: &str, network: &'static str, key: &'static dyn Signer, raw: Vec<u8>, time: u64, refused: Option<(&'static str, &'static str)>) {
    out.push(Case { name: name.to_string(), description: description.to_string(), network, key, raw, time, refused, contracts: vec![], before: vec![] });
}

/// `CALL(50,000, target, 0, 0, 0, 0, 0)`, then `SSTORE(0, success)` and `SSTORE(1, 1)` (the contract ran past the call).
fn call_and_store(target: Address) -> Vec<u8> {
    let mut c = vec![0x5f, 0x5f, 0x5f, 0x5f, 0x5f, 0x73];
    c.extend_from_slice(target.as_slice());
    c.extend_from_slice(&[0x61, 0xc3, 0x50, 0xf1, 0x5f, 0x55, 0x60, 0x01, 0x60, 0x01, 0x55, 0x00]);
    c
}

/// `STATICCALL(GAS, 0x15, 0, CALLDATASIZE, 0x2000, 32)` on its calldata (`public key || signature || message`), then the call's success in slot 0, the size of the returned data in
/// slot 1 and the returned word in slot 2; then the size of the data that `0x16` and `0x17` return for an empty input (32 where they are served, 0 where they are ordinary
/// accounts) in slots 3 and 4.
fn slh_caller() -> Vec<u8> {
    vec![
        0x36, 0x5f, 0x5f, 0x37, // CALLDATACOPY(0, 0, CALLDATASIZE)
        0x60, 0x20, 0x61, 0x20, 0x00, 0x36, 0x5f, 0x60, 0x15, 0x5a, 0xfa, // STATICCALL(GAS, 0x15, 0, CALLDATASIZE, 0x2000, 32)
        0x5f, 0x55, // SSTORE(0, success)
        0x3d, 0x60, 0x01, 0x55, // SSTORE(1, RETURNDATASIZE)
        0x61, 0x20, 0x00, 0x51, 0x60, 0x02, 0x55, // SSTORE(2, MLOAD(0x2000))
        0x60, 0x20, 0x61, 0x30, 0x00, 0x5f, 0x5f, 0x60, 0x16, 0x5a, 0xfa, 0x50, 0x3d, 0x60, 0x03, 0x55, // STATICCALL(GAS, 0x16, 0, 0, 0x3000, 32), SSTORE(3, RETURNDATASIZE)
        0x60, 0x20, 0x61, 0x30, 0x00, 0x5f, 0x5f, 0x60, 0x17, 0x5a, 0xfa, 0x50, 0x3d, 0x60, 0x04, 0x55, // STATICCALL(GAS, 0x17, 0, 0, 0x3000, 32), SSTORE(4, RETURNDATASIZE)
        0x00,
    ]
}

/// A contract verifier of SLH-DSA-SHA2-128s. Its input is `key || message || proof` and the proof is `public key || signature` (32 + 7,856 = 0x1ed0 bytes), so it builds `public key
/// || signature || message` in memory, calls `0x15` with it, and succeeds when the call succeeds and the answer is 1. Where `0x15` is not a precompile the call halts the verifier.
fn pure_verifier() -> Vec<u8> {
    vec![
        0x61, 0x1e, 0xd0, 0x60, 0x40, 0x5f, 0x37, // CALLDATACOPY(0, 0x40, 0x1ed0)
        0x60, 0x20, 0x60, 0x20, 0x61, 0x1e, 0xd0, 0x37, // CALLDATACOPY(0x1ed0, 0x20, 0x20)
        0x60, 0x20, 0x61, 0x20, 0x00, 0x61, 0x1e, 0xf0, 0x5f, 0x60, 0x15, 0x5a, 0xfa, // STATICCALL(GAS, 0x15, 0, 0x1ef0, 0x2000, 32)
        0x61, 0x20, 0x00, 0x51, 0x60, 0x01, 0x14, 0x16, // success AND MLOAD(0x2000) == 1
        0x60, 0x2a, 0x57, // JUMPI to the JUMPDEST below
        0x5f, 0x5f, 0xfd, // REVERT(0, 0)
        0x5b, 0x00, // JUMPDEST, STOP
    ]
}

/// A claim of `key` at a contract verifier: the sender's account asks for the contract verifier's claim, and the proof frame holds the key's proof.
struct Via(&'static dyn Signer);

impl Signer for Via {
    fn verifier(&self) -> Address {
        CONTRACT_VERIFIER
    }
    fn pk(&self) -> Vec<u8> {
        self.0.pk()
    }
    fn sign(&self, msg: &[u8]) -> Vec<u8> {
        self.0.sign(msg)
    }
    fn limit(&self) -> u64 {
        100_000
    }
}

fn cases() -> Vec<Case> {
    let k65: &'static dyn Signer = Box::leak(Box::new(key65(1)));
    let k87: &'static dyn Signer = Box::leak(Box::new(key87(2)));
    let k128: &'static dyn Signer = Box::leak(Box::new(key128s(3)));
    let mut out = vec![];
    for (level, key, other) in [("65", k65, k87), ("87", k87, k65), ("slh128s", k128, k87)] {
        let (network, label, rules) = match level {
            "slh128s" => (RS2, "SLH-DSA-SHA2-128s", "rule set 2"),
            _ => ("Ostia", if level == "65" { "ML-DSA-65" } else { "ML-DSA-87" }, "rule set 1"),
        };
        let base = send(key);
        add(&mut out, &format!("valid-{level}"), &format!("A send with an {label} proof frame: the valid block the refused ones of this level change."), network, key, base.clone(), BLOCK_TIME, None);

        // bad-proof-*
        let proof = |f: &dyn Fn(&mut Proof<'static>)| {
            let mut p = Proof::of(key);
            f(&mut p);
            proof_tx(&p, &[verify(), call(APP, 100_000)], account_nonce(key), MAX_FEE, &[])
        };
        let claim = |name: &str, what: &str, raw: Vec<u8>| {
            (format!("bad-proof-{name}-{level}"), format!("A proof frame that fails at level {level}: {what}."), raw)
        };
        let len = Proof::of(key).proof_len;
        let mut proofs = vec![
            claim("forged", "one bit of the signature changed", proof(&|p| p.flip_a_bit = true)),
            claim("key-hash", "the claim's key hash is not the proof's key", proof(&|p| p.claim_key[0] ^= 1)),
            claim("short", "a proof one byte short", proof(&|p| p.proof_len = len - 1)),
            claim("long", "a proof one byte long", proof(&|p| p.proof_len = len + 1)),
            claim("limit", "a frame limit one below the verifier's gas", proof(&|p| p.limit -= 1)),
        ];
        let other_level = {
            let mut p = Proof::of(key);
            p.proof_of = Some(other);
            p.proof_len = other.pk().len() + other.sign(&[0; 32]).len();
            proof_tx(&p, &[verify(), call(APP, 100_000)], account_nonce(key), MAX_FEE, &[])
        };
        proofs.push(claim("other-level", "the other level's proof, from the other level's key", other_level));
        for last in [0xa1u8, 0xa2, 0xa3] {
            let mut a = [0u8; 20];
            a[18] = 0x81;
            a[19] = last;
            proofs.push(claim(&format!("0x81a{}", last & 0xf), &format!("a well formed proof to {:?}, an ordinary account in {rules}", Address::new(a)), proof(&|p| p.target = Address::new(a))));
        }
        for (name, description, raw) in proofs {
            add(&mut out, &name, &description, network, key, raw, BLOCK_TIME, Some((EXECUTION, "ClaimFailed")));
        }
        if level != "65" {
            continue;
        }

        // The rest are changes to the level 65 send.
        add(
            &mut out,
            "bad-no-payer",
            "The VERIFY frame approves execution only: nobody pays.",
            "Ostia",
            key,
            raw_of(key, &[fr(Mode::Verify, 2, None, 40_000), call(APP, 100_000)], account_nonce(key), MAX_FEE),
            BLOCK_TIME,
            Some((EXECUTION, "NoPayer")),
        );
        add(
            &mut out,
            "bad-verify-fails",
            "A VERIFY frame to an account with no code, whose default code reverts.",
            "Ostia",
            key,
            raw_of(key, &[fr(Mode::Verify, 1, Some(OTHER), 40_000), verify(), call(APP, 100_000)], account_nonce(key), MAX_FEE),
            BLOCK_TIME,
            Some((EXECUTION, "VerifyFailed")),
        );
        add(
            &mut out,
            "bad-sender-before-approval",
            "A SENDER frame before the sender has approved.",
            "Ostia",
            key,
            raw_of(key, &[call(APP, 100_000), verify()], account_nonce(key), MAX_FEE),
            BLOCK_TIME,
            Some((EXECUTION, "SenderBeforeApproval")),
        );
        for (name, delta, class) in [("bad-nonce-minus-1", -1i64, "TransactionException.NONCE_MISMATCH_TOO_LOW"), ("bad-nonce-plus-1", 1, "TransactionException.NONCE_MISMATCH_TOO_HIGH")] {
            let off = account_nonce(key).wrapping_add_signed(delta);
            add(&mut out, name, "The sender's nonce, one off.", "Ostia", key, raw_of(key, &[verify(), call(APP, 100_000)], off, MAX_FEE), BLOCK_TIME, Some((class, "WrongNonce")));
        }
        add(
            &mut out,
            "bad-max-fee",
            "max_fee one wei below the required maximum fee.",
            "Ostia",
            key,
            raw_of(key, &[verify(), call(APP, 100_000)], account_nonce(key), required_max_fee(&base) - 1),
            BLOCK_TIME,
            Some(("TransactionException.INSUFFICIENT_MAX_FEE_PER_GAS", "InsufficientMaxFee")),
        );
        let mut state = fr(Mode::Sender, 0, Some(APP), 100_000);
        state.state_limit = 1;
        add(&mut out, "bad-static-state-limit", "A state limit of 1 in a frame (rule set 1 has one dimension of gas).", "Ostia", key, raw_of(key, &[verify(), state], account_nonce(key), MAX_FEE), BLOCK_TIME, Some((FORMAT, "StateLimitNotZero")));
        let mut blob = vec![0xa0, 1];
        blob.extend_from_slice(&[7u8; 31]);
        add(&mut out, "bad-static-blob-hash", "One blob hash (rule set 1 has none).", "Ostia", key, proof_tx(&Proof::of(key), &[verify(), call(APP, 100_000)], account_nonce(key), MAX_FEE, &blob), BLOCK_TIME, Some(("TransactionException.TYPE_3_TX_BLOB_COUNT_EXCEEDED", "BlobsNotEmpty")));
        add(
            &mut out,
            "bad-static-nonce-keys",
            "A non-empty nonce_keys list (reserved).",
            "Ostia",
            key,
            nonce_keys_set(&raw_of(key, &[verify(), call(APP, 100_000)], account_nonce(key), MAX_FEE)),
            BLOCK_TIME,
            Some((FORMAT, "NonceKeysNotEmpty")),
        );
        add(
            &mut out,
            "bad-before-t",
            "A frame transaction in a block before the first rule set's time.",
            "OsakaToOstiaAtTime15k",
            key,
            base.clone(),
            TRANSITION - 1,
            Some(("TransactionException.TYPE_NOT_SUPPORTED", "NotActive")),
        );
    }

    // Rule set 2 (`OstiaRuleSet2AtTime30k`): `0x7715` is an ordinary account before its time and a claim-only verifier from it, and `0x15` is served from it.
    let t2 = rule_set_2_time(RS2).expect("the network has a rule set 2");
    add(&mut out, "bad-before-t2-slh128s", "A send with an SLH-DSA-SHA2-128s proof frame in a block one second before rule set 2: 0x7715 is an ordinary account, so the claim fails.", RS2, k128, send(k128), t2 - 1, Some((EXECUTION, "ClaimFailed")));
    let at_7715 = Address::new(ostia_frames::VERIFIERS[2].address);
    // A call to 0x7715 from a contract: its code runs before rule set 2 (it is an ordinary account) and the callee halts from it (the verifier is claim-only).
    let call_7715 = raw_of(k87, &[verify(), call(CALLER, 100_000)], account_nonce(k87), MAX_FEE);
    for (name, description, time) in [
        ("call-7715-before-t2", "A call to 0x7715 one second before rule set 2: an ordinary account, whose code runs.", t2 - 1),
        ("call-7715-at-t2", "A call to 0x7715 at the time of rule set 2: the verifier is claim-only, and the call halts in the callee.", t2),
    ] {
        out.push(Case {
            name: name.to_string(),
            description: description.to_string(),
            network: RS2,
            key: k87,
            raw: call_7715.clone(),
            time,
            refused: None,
            contracts: vec![(CALLER, call_and_store(at_7715)), (at_7715, STORE.to_vec())],
            before: vec![],
        });
    }
    // 0x15 to 0x17 across the time of rule set 2: a contract that calls 0x15 with a valid SLH-DSA-SHA2-128s check (and 0x16 and 0x17 with no input) finds ordinary accounts one second before, and the
    // answer 1 (and a word each) from the time.
    let message = [0x5a; 32];
    let mut input = k128.pk();
    input.extend_from_slice(&k128.sign(&message));
    input.extend_from_slice(&message);
    let calls_0x15 = |nonce: u64| raw_of(k87, &[verify(), Fr { data: input.clone(), ..call(CALLER, 500_000) }], nonce, MAX_FEE);
    out.push(Case {
        name: "slhdsa-transition".to_string(),
        description: "A call to 0x15 with a valid input, and to 0x16 and 0x17 with none, one second before rule set 2 (ordinary accounts: no answer) and at its time (the answer 1 and a word each).".to_string(),
        network: RS2,
        key: k87,
        raw: calls_0x15(account_nonce(k87) + 1),
        time: t2,
        refused: None,
        contracts: vec![(CALLER, slh_caller())],
        before: vec![(t2 - 1, calls_0x15(account_nonce(k87)))],
    });
    // A contract verifier that calls 0x15 in the pure context: valid from rule set 2, and its claim fails one second before it (the call to an account that is not a precompile halts the verifier).
    let via: &'static dyn Signer = Box::leak(Box::new(Via(k128)));
    for (name, description, time, refused) in [
        ("valid-pure-0x15-at-t2", "A proof frame to a contract verifier that checks an SLH-DSA-SHA2-128s signature with 0x15 in the pure context: it succeeds on the answer 1.", BLOCK_TIME, None),
        ("bad-pure-0x15-before-t2", "The same one second before rule set 2: 0x15 is not a precompile, the call halts the verifier and the claim fails.", t2 - 1, Some((EXECUTION, "ClaimFailed"))),
    ] {
        out.push(Case { name: name.to_string(), description: description.to_string(), network: RS2, key: via, raw: send(via), time, refused, contracts: vec![(CONTRACT_VERIFIER, pure_verifier())], before: vec![] });
    }
    out
}

/// The payload's second item, `nonce_keys`, made `[1]`: the transaction the EIP reserves the field for.
fn nonce_keys_set(raw: &[u8]) -> Vec<u8> {
    let mut buf = &raw[1..];
    let header = alloy_rlp::Header::decode(&mut buf).unwrap();
    let mut items: Vec<Vec<u8>> = vec![];
    let mut rest = &buf[..header.payload_length];
    while !rest.is_empty() {
        let mut probe = rest;
        let h = alloy_rlp::Header::decode(&mut probe).unwrap();
        let n = (rest.len() - probe.len()) + h.payload_length;
        items.push(rest[..n].to_vec());
        rest = &rest[n..];
    }
    items[1] = vec![0xc1, 0x01];
    let payload_len: usize = items.iter().map(Vec::len).sum();
    let mut out = vec![0x06];
    alloy_rlp::Header { list: true, payload_length: payload_len }.encode(&mut out);
    for i in &items {
        out.extend_from_slice(i);
    }
    out
}

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/frames/conformance/blocks")
}

fn text_of(c: &Case) -> String {
    let mut s = serde_json::to_string_pretty(&case_json(c)).unwrap();
    s.push('\n');
    s
}

/// The folder is what the node builds: `FRAMES_WRITE_BLOCKS=1` writes it, and any other run reads it back and finds it unchanged.
pub fn check_or_write() {
    let write = std::env::var_os("FRAMES_WRITE_BLOCKS").is_some();
    let dir = dir();
    let mut names = vec![];
    for c in cases() {
        let path = dir.join(format!("{}.json", c.name));
        let text = text_of(&c);
        if write {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&path, &text).unwrap();
        } else {
            let have = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e} (run with FRAMES_WRITE_BLOCKS=1)", path.display()));
            assert!(have == text, "{} is not what the node builds (run with FRAMES_WRITE_BLOCKS=1 to write it)", path.display());
        }
        names.push(format!("{}.json", c.name));
    }
    // No other file is in the folder.
    names.sort();
    let mut have: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".json")).collect();
    have.sort();
    assert_eq!(have, names, "the folder holds the cases of the list and nothing else");
}
