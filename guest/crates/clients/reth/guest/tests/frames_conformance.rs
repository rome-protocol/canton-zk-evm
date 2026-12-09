// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The guest replays the execution-spec fixtures of the frame transaction work: blockchain tests (a block and the pre-state's witness,
//! through the guest's own stateless validation) and state tests (one transaction, wrapped in a block whose header carries the roots the
//! fixture says). A valid case must be accepted with the header's own hash; an invalid one must be refused, by the rule it names when
//! it names one and otherwise by an invalid-transaction error of the class the specs give. The state root, the receipts root, the gas used
//! and the logs bloom are those of the fixture: the guest checks the header against them, and the test never reads them from the guest.
//!
//! The fixtures replayed are in `FRAMES_FIXTURES` (folders, separated by `:`); with none set, this repository's own: the sample taken from
//! the port's fixtures (`tests/frames/conformance/sample`), the adapter vectors (`ar`) and the invalid blocks (`blocks`).

mod block;
mod common;
#[path = "../../../../../../tests/frames/conformance/fixture.rs"]
mod fixture;

use std::path::PathBuf;

use alloy_consensus::{constants::EMPTY_OMMER_ROOT_HASH, BlockBody, Header};
use alloy_eips::{eip2718::Decodable2718, eip7685::EMPTY_REQUESTS_HASH, Encodable2718};
use alloy_primitives::{Bloom, B256, U256};
use alloy_trie::{root::ordered_trie_root_with_encoder, EMPTY_ROOT_HASH};
use block::{root_and_witness_nodes, Acct, State};
use fixture::*;
use guest_reth::frame::{OstiaBlock, OstiaTx};

pub fn to_state(w: &World) -> State {
    w.iter().map(|(a, x)| (*a, Acct { nonce: x.nonce, balance: x.balance, code: x.code.clone(), storage: x.storage.clone() })).collect()
}

/// The chain config the fixture's network needs: the guest's, with the fixture's chain id, the ML-DSA settings from time 0, and the first
/// frame rule set at the fixture's time.
pub fn config_for(chain_id: u64, frames: u64) -> alloy_genesis::ChainConfig {
    let mut c = block::chain_config(frames);
    c.chain_id = chain_id;
    c
}

/// The folders to replay.
pub fn fixture_dirs() -> Vec<PathBuf> {
    if let Ok(v) = std::env::var("FRAMES_FIXTURES") {
        return v.split(':').filter(|s| !s.is_empty()).map(PathBuf::from).collect();
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../../tests/frames/conformance");
    ["sample", "ar", "blocks"].iter().map(|d| root.join(d)).filter(|p| p.exists()).collect()
}

/// What an invalid case must be refused by: `Ok(())` when the error is as the case says, the reason when it is not.
pub fn check_refusal(error: &str, exception: &str, rule: Option<&str>) -> Result<(), String> {
    if let Some(r) = rule {
        return if error.contains(&format!("): {r}")) { Ok(()) } else { Err(format!("refused, but not by the rule {r}: {error}")) };
    }
    if let Some(allowed) = rules_for(exception) {
        let by_name = allowed.iter().any(|n| error.contains(&format!("): {n}")));
        let by_decoder = error.contains("invalid transaction") && error.contains("Rlp(");
        return if by_name || by_decoder { Ok(()) } else { Err(format!("refused, but not as {exception}: {error}")) };
    }
    Ok(())
}

fn decode_block(rlp: &[u8]) -> Result<OstiaBlock, String> {
    alloy_rlp::Decodable::decode(&mut &rlp[..]).map_err(|e| format!("the block does not decode: {e}"))
}

/// A block of the guest through its validation, with the keys recovered from the block's own signatures.
fn run_block(block: OstiaBlock, witness: alloy_rpc_types_debug::ExecutionWitness, config: &alloy_genesis::ChainConfig) -> Result<B256, String> {
    let keys = guest_reth::recover_keys(&block.body.transactions).map_err(|e| format!("keys: {e:#}"))?;
    block::validate(block, keys, witness, config)
}

fn replay_chain(c: &ChainCase, t: &mut Tally) {
    let Some(frames) = frames_time(&c.network) else {
        t.skip(&c.id, format!("the network {} is not one this repository runs", c.network));
        return;
    };
    let config = config_for(c.chain_id, frames);
    let state = to_state(&c.pre);
    let (root, nodes, codes) = root_and_witness_nodes(&state);
    if root != c.genesis_root {
        t.fail(&c.id, format!("the pre-state's root {root} is not the genesis block's {}", c.genesis_root));
        return;
    }
    let genesis = decode_block(&c.genesis_rlp).expect("the genesis block").header;
    let witness = alloy_rpc_types_debug::ExecutionWitness {
        state: nodes,
        codes,
        keys: vec![],
        headers: vec![alloy_primitives::Bytes::from(alloy_rlp::encode(&genesis))],
    };
    for (i, b) in c.blocks.iter().enumerate() {
        if i > 0 {
            // The next block's witness needs the state after this one, which the fixture does not carry between blocks.
            t.skip(&format!("{}#block{}", c.id, i + 1), "a later block of a chain needs the state after the block before it");
            break;
        }
        let id = format!("{}#block{}", c.id, i + 1);
        let block = match decode_block(&b.rlp) {
            Ok(b) => b,
            Err(e) if b.exception.is_some() => {
                let _ = e;
                t.pass();
                continue;
            }
            Err(e) => {
                t.fail(&id, e);
                continue;
            }
        };
        let want = block.header.hash_slow();
        let result = run_block(block, witness.clone(), &config);
        match (&b.exception, result) {
            (None, Ok(got)) if got == want && (c.blocks.len() > 1 || got == c.last_hash) => t.pass(),
            (None, Ok(got)) => t.fail(&id, format!("accepted, but with the hash {got}, not {want} / {}", c.last_hash)),
            (None, Err(e)) => t.fail(&id, format!("a valid block was refused: {e}")),
            (Some(x), Ok(_)) => t.fail(&id, format!("an invalid block ({x}) was accepted")),
            (Some(x), Err(e)) => match check_refusal(&e, x, b.rule.as_deref()) {
                Ok(()) => t.pass(),
                Err(why) => t.fail(&id, why),
            },
        }
    }
}

/// A state test as a block: the parent holds the pre-state, the header the roots the fixture gives (the state root, the receipts root of
/// the receipt's bytes, the gas and the bloom), the base fee and the gas limit of its environment; refused cases carry the pre-state's
/// root, no receipts and no gas, since nothing in them can change.
fn replay_state(c: &StateCase, t: &mut Tally) {
    let Some(frames) = frames_time(&c.network) else {
        t.skip(&c.id, format!("the network {} is not one this repository runs", c.network));
        return;
    };
    if c.env.timestamp == 0 || c.env.number == 0 {
        t.skip(&c.id, "a state test at time 0 or block 0 has no parent block to build");
        return;
    }
    let config = config_for(c.chain_id, frames);
    let state = to_state(&c.pre);
    let (pre_root, nodes, codes) = root_and_witness_nodes(&state);
    let tx = match OstiaTx::decode_2718_exact(&c.tx) {
        Ok(tx) => tx,
        Err(e) => {
            // A transaction that does not decode at all: the block cannot hold it.
            if matches!(c.expect, Expect::Invalid { .. }) {
                t.pass();
            } else {
                t.fail(&c.id, format!("the transaction does not decode: {e}"));
            }
            return;
        }
    };
    let parent = Header {
        number: c.env.number - 1,
        gas_limit: c.env.gas_limit,
        gas_used: c.env.gas_limit / 2,
        timestamp: c.env.timestamp - 1,
        state_root: pre_root,
        base_fee_per_gas: Some(c.env.base_fee),
        ommers_hash: EMPTY_OMMER_ROOT_HASH,
        withdrawals_root: Some(EMPTY_ROOT_HASH),
        blob_gas_used: Some(0),
        excess_blob_gas: Some(0),
        parent_beacon_block_root: Some(B256::ZERO),
        requests_hash: Some(EMPTY_REQUESTS_HASH),
        ..Default::default()
    };
    let (post_root, receipts_root, gas_used, bloom) = match &c.expect {
        Expect::Valid { receipt, gas_used, bloom, .. } => {
            (c.post_root, ordered_trie_root_with_encoder(&[receipt.clone()], |r, out| out.extend_from_slice(r)), *gas_used, Bloom::from_slice(bloom))
        }
        Expect::Invalid { .. } => (pre_root, EMPTY_ROOT_HASH, 0, Bloom::ZERO),
    };
    // A blob transaction's blobs are the block's blob gas.
    let blob_gas = match (&c.expect, &tx) {
        (Expect::Valid { .. }, OstiaTx::Eth(t)) => alloy_consensus::Transaction::blob_versioned_hashes(t).map_or(0, |h| h.len() as u64) * 131_072,
        _ => 0,
    };
    let header = Header {
        parent_hash: parent.hash_slow(),
        ommers_hash: EMPTY_OMMER_ROOT_HASH,
        beneficiary: c.env.coinbase,
        state_root: post_root,
        transactions_root: ordered_trie_root_with_encoder(&[tx.clone()], |x, out| out.extend_from_slice(&x.encoded_2718())),
        receipts_root,
        logs_bloom: bloom,
        difficulty: U256::ZERO,
        number: c.env.number,
        gas_limit: c.env.gas_limit,
        gas_used,
        timestamp: c.env.timestamp,
        mix_hash: c.env.random,
        base_fee_per_gas: Some(c.env.base_fee),
        withdrawals_root: Some(EMPTY_ROOT_HASH),
        blob_gas_used: Some(blob_gas),
        excess_blob_gas: Some(c.env.excess_blob_gas),
        parent_beacon_block_root: Some(B256::ZERO),
        requests_hash: Some(EMPTY_REQUESTS_HASH),
        ..Default::default()
    };
    let block = OstiaBlock { header, body: BlockBody { transactions: vec![tx], ommers: vec![], withdrawals: Some(Default::default()) } };
    let want = block.header.hash_slow();
    let witness = alloy_rpc_types_debug::ExecutionWitness {
        state: nodes,
        codes,
        keys: vec![],
        headers: vec![alloy_primitives::Bytes::from(alloy_rlp::encode(&parent))],
    };
    let result = run_block(block, witness, &config);
    match (&c.expect, result) {
        (Expect::Valid { .. }, Ok(got)) if got == want => t.pass(),
        (Expect::Valid { .. }, Ok(got)) => t.fail(&c.id, format!("accepted with the hash {got}, not {want}")),
        (Expect::Valid { .. }, Err(e)) => t.fail(&c.id, format!("a valid transaction was refused: {e}{}", diag(c))),
        (Expect::Invalid { exception, .. }, Ok(_)) => t.fail(&c.id, format!("an invalid transaction ({exception}) was accepted")),
        (Expect::Invalid { exception, rule }, Err(e)) => match check_refusal(&e, exception, rule.as_deref()) {
            Ok(()) => t.pass(),
            Err(why) => t.fail(&c.id, why),
        },
    }
}

/// With `FRAMES_DIAG` set: what the guest's EVM gives for a frame transaction of a state test that its validation refused, frame by frame,
/// beside what the fixture says (the EVM alone, without the block around it).
fn diag(c: &StateCase) -> String {
    use alloy_evm::EvmFactory;
    if std::env::var_os("FRAMES_DIAG").is_none() {
        return String::new();
    }
    let mut chain = common::Chain::new();
    for (a, x) in &c.pre {
        let mut info = revm::state::AccountInfo { balance: x.balance, nonce: x.nonce, ..Default::default() };
        if !x.code.is_empty() {
            let code = revm::bytecode::Bytecode::new_raw(alloy_primitives::Bytes::from(x.code.clone()));
            info.code_hash = code.hash_slow();
            info.code = Some(code);
        }
        chain.db.insert_account_info(*a, info);
        for (k, v) in &x.storage {
            chain.db.insert_account_storage(*a, *k, *v).unwrap();
        }
    }
    let Some(sender) = c.sender else { return String::new() };
    let tx = guest_reth::frame::FrameTransaction::new(alloy_primitives::Bytes::from(c.tx.clone()));
    let mut env = common::env_at(c.env.timestamp);
    env.cfg_env.chain_id = c.chain_id;
    let mut evm = common::factory().create_evm(chain.db.clone(), env);
    let got = match evm.transact_frame_tx(&tx, sender, 0) {
        Ok(out) => format!("{:?}", out.receipt.frames.iter().map(|f| (f.status, f.gas_used)).collect::<Vec<_>>()),
        Err(e) => format!("{e:?}"),
    };
    let want = match &c.expect {
        Expect::Valid { frames, .. } => format!("{frames:?}"),
        _ => "-".into(),
    };
    format!("\n    guest frames (status, gas): {got}\n    fixture frames:            {want}")
}

#[test]
fn the_fixtures_replay_in_the_guest() {
    let mut t = Tally::default();
    let dirs = fixture_dirs();
    assert!(!dirs.is_empty(), "no fixture folder to replay");
    for dir in dirs {
        for case in load_dir(&dir) {
            match case {
                Case::Chain(c) if selected(&c.id) => replay_chain(&c, &mut t),
                Case::State(c) if selected(&c.id) => replay_state(&c, &mut t),
                Case::Skipped { id, why } => t.skip(&id, why),
                _ => {}
            }
        }
    }
    t.finish("the guest's replay");
}
