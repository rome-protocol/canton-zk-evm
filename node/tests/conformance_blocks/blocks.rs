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
    common::{key65, key87, Signer, APP, COINBASE, OTHER, SENDER, STORE},
    config_for,
    fixture::{world_root, Acct, World},
    execute,
};

/// The chain id of the EELS fixtures, so that the zkVM runs of every folder share the ELFs of two chain configs.
const CHAIN_ID: u64 = 1;
const BLOCK_TIME: u64 = 1_000_000;
const TRANSITION: u64 = 15_000;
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

/// The proof frame's limit that holds under the replay's rule set (the verifiers' gas of the release, 37,800 and 57,300) and not one gas less: the gas and the warm access of 100.
fn release_limit(key: &dyn Signer) -> u64 {
    if key.verifier() == alloy_primitives::Address::new(ostia_frames::MLDSA65_VERIFIER) {
        37_900
    } else {
        57_400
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
    world(key)[&SENDER].nonce
}

/// The valid send of a key: `[proof, VERIFY, SENDER frame that calls the app]`, at the account's nonce.
fn send(key: &dyn Signer) -> Vec<u8> {
    proof_tx(&Proof::of(key), &[verify(), call(APP, 100_000)], account_nonce(key), MAX_FEE, &[])
}

fn raw_of(key: &dyn Signer, rest: &[Fr], nonce: u64, max_fee: u64) -> Vec<u8> {
    proof_tx(&Proof::of(key), rest, nonce, max_fee, &[])
}

// ---- the blocks ----

fn world(key: &dyn Signer) -> World {
    let mut w = World::new();
    w.insert(SENDER, Acct { nonce: 1, balance: U256::from(10u64).pow(U256::from(18)), code: account_code(key.verifier(), key.key_hash()), ..Default::default() });
    w.insert(APP, Acct { nonce: 1, code: STORE.to_vec(), ..Default::default() });
    // A funded account with no code: its VERIFY frame runs the default code.
    w.insert(OTHER, Acct { balance: U256::from(1_000u64), ..Default::default() });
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
}

fn case_json(c: &Case) -> Value {
    let frames_at = super::fixture::frames_time(c.network).expect("a network of the harness");
    let config = config_for(CHAIN_ID, frames_at);
    let pre = world(c.key);
    let genesis = Header { number: 0, timestamp: 0, gas_used: GAS_LIMIT / 2, state_root: world_root(&pre), ..header_of(&Header::default(), 0, 0, EMPTY_ROOT_HASH) };
    let genesis_block = OstiaBlock { header: genesis.clone(), body: BlockBody { transactions: vec![], ommers: vec![], withdrawals: Some(Default::default()) } };

    // The valid block, as the node builds it: its roots are the node's.
    let valid_raw = send(c.key);
    let valid_time = if c.network == "Ostia" { c.time } else { TRANSITION };
    let mut valid_header = header_of(&genesis, 1, valid_time, txs_root(&valid_raw));
    let provisional = decode_block(&block_rlp(&valid_header, &valid_raw));
    let built = execute(&config, &provisional, &pre, &BTreeMap::from([(0u64, genesis.hash_slow())])).expect("the node executes the valid block");
    valid_header.state_root = built.state_root;
    valid_header.receipts_root = built.receipts_root;
    valid_header.gas_used = built.gas_used;
    valid_header.logs_bloom = built.bloom;

    let (block, post, last, exception) = match c.refused {
        None => {
            assert_eq!(c.raw, valid_raw, "a valid case is the valid send");
            let hash = valid_header.hash_slow();
            (block_rlp(&valid_header, &valid_raw), built.world, hash, None)
        }
        Some(refusal) => {
            // The header of the valid block, with its roots, and the transaction changed: the transactions root is recomputed, and the time may be the case's own.
            let mut header = valid_header;
            header.timestamp = c.time;
            header.transactions_root = txs_root(&c.raw);
            (block_rlp(&header, &c.raw), pre.clone(), genesis.hash_slow(), Some(refusal))
        }
    };
    let mut entry = json!({ "rlp": hex(&block) });
    if let Some((class, rule)) = exception {
        entry["expectException"] = json!(class);
        entry["expectRule"] = json!(rule);
    }
    json!({
        c.name.clone(): {
            "_info": { "fixture-format": "blockchain_test", "description": c.description },
            "network": c.network,
            "config": { "chainid": format!("{CHAIN_ID:#x}") },
            "genesisBlockHeader": { "stateRoot": format!("{:#x}", genesis.state_root) },
            "genesisRLP": hex(&alloy_rlp::encode(&genesis_block)),
            "pre": world_json(&pre),
            "blocks": [entry],
            "postState": world_json(&post),
            "lastblockhash": format!("{last:#x}"),
        }
    })
}

// ---- the list ----

fn required_max_fee(raw: &[u8]) -> u64 {
    let tx = ostia_frames::decode(raw).unwrap();
    let rules = ostia_frames::rules_at(Some(&super::frame_settings(0)), Some(&super::mldsa_settings()), BLOCK_TIME).expect("the rule set");
    let anchors = ostia_frames::static_checks(&tx, &rules).expect("the static rules");
    anchors.max_gas * BASE_FEE
}

fn add(out: &mut Vec<Case>, name: &str, description: &str, network: &'static str, key: &'static dyn Signer, raw: Vec<u8>, time: u64, refused: Option<(&'static str, &'static str)>) {
    out.push(Case { name: name.to_string(), description: description.to_string(), network, key, raw, time, refused });
}

fn cases() -> Vec<Case> {
    let k65: &'static dyn Signer = Box::leak(Box::new(key65(1)));
    let k87: &'static dyn Signer = Box::leak(Box::new(key87(2)));
    let mut out = vec![];
    for (level, key, other) in [("65", k65, k87), ("87", k87, k65)] {
        let base = send(key);
        add(&mut out, &format!("valid-{level}"), &format!("A send with an ML-DSA-{level} proof frame: the valid block the refused ones of this level change."), "Ostia", key, base.clone(), BLOCK_TIME, None);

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
            proofs.push(claim(&format!("0x81a{}", last & 0xf), &format!("a well formed proof to {:?}, an ordinary account in rule set 1", Address::new(a)), proof(&|p| p.target = Address::new(a))));
        }
        for (name, description, raw) in proofs {
            add(&mut out, &name, &description, "Ostia", key, raw, BLOCK_TIME, Some((EXECUTION, "ClaimFailed")));
        }
        if level == "87" {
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
