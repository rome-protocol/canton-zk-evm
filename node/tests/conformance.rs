// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The node replays the execution-spec fixtures of the frame transaction work through reth's block executor over the node's own
//! primitives and EVM (`OstiaEvmConfig`): blockchain tests (every block of a chain, the state after one carried into the next) and state
//! tests (one transaction in a block built from the environment). A valid case must give the state root, the receipts root, the gas used,
//! the logs bloom and the requests hash of the fixture; an invalid one must be refused, by the rule it names when it names one and
//! otherwise by an invalid-transaction error of the class the specs give. The expected values are the fixture's; the test never reads
//! them from the node.
//!
//! The fixtures replayed are in `FRAMES_FIXTURES` (folders, separated by `:`); with none set, this repository's own: the sample taken
//! from the port's fixtures (`tests/frames/conformance/sample`), the adapter vectors (`ar`) and the invalid blocks (`blocks`).
#[path = "../../tests/frames/conformance/fixture.rs"]
mod fixture;

use std::{borrow::Cow, collections::BTreeMap, path::PathBuf, sync::Arc};

use alloy_consensus::{
    proofs::calculate_receipt_root, transaction::{Recovered, SignerRecoverable}, BlockBody, Eip2718EncodableReceipt, Header, TxReceipt,
};
use alloy_eips::eip2718::Decodable2718;
use alloy_primitives::{keccak256, Address, Bloom, Bytes, Log, B256, U256};
use evm2::{
    bytecode::Bytecode,
    evm::{AccountInfo, InMemoryDB},
};
use fixture::*;
use ostia_node::{FrameEvmFactory, OstiaBlock, OstiaEvmConfig, OstiaReceipt, OstiaTx};
use reth_chainspec::{Chain, ChainSpecBuilder};
use reth_evm::{execute::BlockExecutor, execute::BlockExecutorFactory, ConfigureEvm};
use reth_evm_ethereum::EthBlockExecutionCtx;

const KECCAK_EMPTY: B256 = alloy_primitives::b256!("c5d2460186f7233c927e7db2dcc703c0e500b653ca82273b7bfad8045d85a470");

fn mldsa_settings() -> ostia_mldsa::Settings {
    ostia_mldsa::Settings { time: 0, base44: 39_168, base65: 65_720, per_word: 42, l87: Some(ostia_mldsa::Level87 { time87: 0, base87: 112_000 }) }
}

fn frame_settings(time: u64) -> ostia_frames::Settings {
    let mut entries = [ostia_frames::RuleEntry { rev: 0, time: 0, mldsa65_gas: 0, mldsa87_gas: 0 }; ostia_frames::MAX_RULE_SETS];
    entries[0] = ostia_frames::RuleEntry { rev: 1, time, mldsa65_gas: 66_200, mldsa87_gas: 112_600 };
    ostia_frames::Settings { len: 1, entries }
}

fn config_for(chain_id: u64, frames: u64) -> OstiaEvmConfig {
    let spec = ChainSpecBuilder::mainnet().chain(Chain::from_id(chain_id)).osaka_activated().build();
    let factory = FrameEvmFactory::new(Some(mldsa_settings())).with_frames(Some(frame_settings(frames)));
    OstiaEvmConfig::new(Arc::new(spec), factory)
}

fn fixture_dirs() -> Vec<PathBuf> {
    if let Ok(v) = std::env::var("FRAMES_FIXTURES") {
        return v.split(':').filter(|s| !s.is_empty()).map(PathBuf::from).collect();
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/frames/conformance");
    ["sample", "ar", "blocks"].iter().map(|d| root.join(d)).filter(|p| p.exists()).collect()
}

/// What an invalid case must be refused by (see the guest's test of the same name).
fn check_refusal(error: &str, exception: &str, rule: Option<&str>) -> Result<(), String> {
    if let Some(r) = rule {
        return if error.contains(r) { Ok(()) } else { Err(format!("refused, but not by the rule {r}: {error}")) };
    }
    if let Some(allowed) = rules_for(exception) {
        let by_name = allowed.iter().any(|n| error.contains(n));
        return if by_name { Ok(()) } else { Err(format!("refused, but not as {exception}: {error}")) };
    }
    Ok(())
}

fn database(world: &World, hashes: &BTreeMap<u64, B256>) -> InMemoryDB {
    let mut db = InMemoryDB::default();
    for (address, a) in world {
        let code = if a.code.is_empty() { None } else { Some(Bytecode::new_raw(Bytes::from(a.code.clone()))) };
        db.insert_account_info(address, AccountInfo { balance: a.balance, nonce: a.nonce, code, ..Default::default() });
        for (k, v) in &a.storage {
            db.insert_account_storage(address, k, v);
        }
    }
    for (n, h) in hashes {
        db.insert_block_hash(&U256::from(*n), h);
    }
    db
}

/// The world after a block: the block's changes over it, as the executor reports them.
fn apply(world: &mut World, bundle: &reth_evm::BundleState) {
    let by_hash: BTreeMap<B256, Vec<u8>> = world.values().filter(|a| !a.code.is_empty()).map(|a| (keccak256(&a.code), a.code.clone())).collect();
    for (address, account) in bundle.state.iter() {
        let Some(info) = &account.info else {
            world.remove(address);
            continue;
        };
        let code = match &info.code {
            Some(c) => c.original_bytes().to_vec(),
            None if info.code_hash == KECCAK_EMPTY || info.code_hash == B256::ZERO => vec![],
            None => bundle
                .contracts
                .get(&info.code_hash)
                .map(|c| c.original_bytes().to_vec())
                .or_else(|| by_hash.get(&info.code_hash).cloned())
                .unwrap_or_else(|| panic!("no code for {}", info.code_hash)),
        };
        let entry = world.entry(*address).or_default();
        if account.was_destroyed() {
            entry.storage.clear();
        }
        entry.nonce = info.nonce;
        entry.balance = info.balance;
        entry.code = code;
        for (slot, value) in account.storage.iter() {
            if value.present_value.is_zero() {
                entry.storage.remove(slot);
            } else {
                entry.storage.insert(*slot, value.present_value);
            }
        }
    }
}

/// What a block gave: the roots, the gas and the bloom, as the node works them out.
struct Executed {
    state_root: B256,
    receipts_root: B256,
    gas_used: u64,
    blob_gas_used: u64,
    bloom: Bloom,
    requests_hash: Option<B256>,
    receipts: Vec<OstiaReceipt>,
    world: World,
}

/// A block through the executor: its pre-execution changes, each transaction with its sender, the end of the block. The error is the text
/// of the executor's refusal of the block.
fn execute(config: &OstiaEvmConfig, block: &OstiaBlock, world: &World, hashes: &BTreeMap<u64, B256>) -> Result<Executed, String> {
    let header = &block.header;
    let env = config.evm_env(header).map_err(|e| format!("{e:?}"))?;
    let evm = config.evm_with_env(database(world, hashes), env);
    let ctx = EthBlockExecutionCtx {
        tx_count_hint: Some(block.body.transactions.len()),
        parent_hash: header.parent_hash,
        parent_beacon_block_root: header.parent_beacon_block_root,
        ommers: &block.body.ommers,
        withdrawals: block.body.withdrawals.as_ref().map(|w| Cow::Borrowed(w.as_slice())),
        extra_data: header.extra_data.clone(),
        slot_number: None,
    };
    let mut executor = config.block_executor_factory().create_executor(evm, ctx);
    executor.apply_pre_execution_changes().map_err(|e| format!("{e}"))?;
    for tx in &block.body.transactions {
        let signer = tx.recover_signer().map_err(|e| format!("sender: {e}"))?;
        executor.execute_transaction(Recovered::new_unchecked(tx.clone(), signer)).map_err(|e| format!("{e}"))?;
    }
    let output = executor.finish().map_err(|e| format!("{e}"))?;
    let receipts = output.result.receipts;
    let with_bloom: Vec<_> = receipts.iter().map(TxReceipt::with_bloom_ref).collect();
    let mut bloom = Bloom::ZERO;
    for r in &receipts {
        bloom.accrue_bloom(&r.bloom());
    }
    let mut after = world.clone();
    apply(&mut after, &output.state);
    Ok(Executed {
        state_root: world_root(&after),
        receipts_root: calculate_receipt_root(&with_bloom),
        gas_used: output.result.gas_used,
        blob_gas_used: output.result.blob_gas_used,
        bloom,
        requests_hash: Some(output.result.requests.requests_hash()),
        receipts,
        world: after,
    })
}

fn replay_chain(c: &ChainCase, t: &mut Tally) {
    let Some(frames) = frames_time(&c.network) else {
        t.skip(&c.id, format!("the network {} is not one this repository runs", c.network));
        return;
    };
    let config = config_for(c.chain_id, frames);
    if world_root(&c.pre) != c.genesis_root {
        t.fail(&c.id, "the pre-state's root is not the genesis block's");
        return;
    }
    let genesis: OstiaBlock = alloy_rlp::Decodable::decode(&mut c.genesis_rlp.as_slice()).expect("the genesis block");
    let mut hashes = BTreeMap::from([(0u64, genesis.header.hash_slow())]);
    let mut world = c.pre.clone();
    for (i, b) in c.blocks.iter().enumerate() {
        let id = format!("{}#block{}", c.id, i + 1);
        let block: OstiaBlock = match alloy_rlp::Decodable::decode(&mut b.rlp.as_slice()) {
            Ok(b) => b,
            Err(e) if b.exception.is_some() => {
                let _ = e;
                t.pass();
                break;
            }
            Err(e) => {
                t.fail(&id, format!("the block does not decode: {e}"));
                break;
            }
        };
        let header = block.header.clone();
        let result = execute(&config, &block, &world, &hashes);
        match (&b.exception, result) {
            (None, Ok(got)) => {
                let mut why = vec![];
                if got.state_root != header.state_root {
                    why.push(format!("state root {} not {}", got.state_root, header.state_root));
                }
                if got.receipts_root != header.receipts_root {
                    why.push(format!("receipts root {} not {}", got.receipts_root, header.receipts_root));
                }
                if got.gas_used != header.gas_used {
                    why.push(format!("gas used {} not {}", got.gas_used, header.gas_used));
                }
                if Some(got.blob_gas_used) != header.blob_gas_used {
                    why.push(format!("blob gas {} not {:?}", got.blob_gas_used, header.blob_gas_used));
                }
                if got.bloom != header.logs_bloom {
                    why.push("the logs bloom differs".into());
                }
                if got.requests_hash != header.requests_hash {
                    why.push(format!("requests hash {:?} not {:?}", got.requests_hash, header.requests_hash));
                }
                if i + 1 == c.blocks.len() && header.hash_slow() != c.last_hash {
                    why.push("the header is not the fixture's last block".into());
                }
                if why.is_empty() {
                    t.pass();
                } else {
                    t.fail(&id, why.join("; "));
                    break;
                }
                hashes.insert(header.number, header.hash_slow());
                world = got.world;
            }
            (None, Err(e)) => {
                t.fail(&id, format!("a valid block was refused: {e}"));
                break;
            }
            (Some(x), Ok(_)) => {
                t.fail(&id, format!("an invalid block ({x}) was accepted"));
                break;
            }
            (Some(x), Err(e)) => {
                match check_refusal(&e, x, b.rule.as_deref()) {
                    Ok(()) => t.pass(),
                    Err(why) => t.fail(&id, why),
                }
                // The chain ends at the first invalid block.
                break;
            }
        }
    }
}

fn replay_state(c: &StateCase, t: &mut Tally) {
    let Some(frames) = frames_time(&c.network) else {
        t.skip(&c.id, format!("the network {} is not one this repository runs", c.network));
        return;
    };
    let config = config_for(c.chain_id, frames);
    let tx = match OstiaTx::decode_2718_exact(&c.tx) {
        Ok(tx) => tx,
        Err(e) => {
            if matches!(c.expect, Expect::Invalid { .. }) {
                t.pass();
            } else {
                t.fail(&c.id, format!("the transaction does not decode: {e}"));
            }
            return;
        }
    };
    let blob_gas = match (&c.expect, &tx) {
        (Expect::Valid { .. }, OstiaTx::Eth(e)) => alloy_consensus::Transaction::blob_versioned_hashes(e).map_or(0, |h| h.len() as u64) * 131_072,
        _ => 0,
    };
    let header = Header {
        number: c.env.number,
        timestamp: c.env.timestamp,
        gas_limit: c.env.gas_limit,
        base_fee_per_gas: Some(c.env.base_fee),
        beneficiary: c.env.coinbase,
        mix_hash: c.env.random,
        parent_beacon_block_root: Some(B256::ZERO),
        excess_blob_gas: Some(c.env.excess_blob_gas),
        blob_gas_used: Some(blob_gas),
        ..Default::default()
    };
    let block = OstiaBlock { header, body: BlockBody { transactions: vec![tx], ommers: vec![], withdrawals: Some(Default::default()) } };
    let result = execute(&config, &block, &c.pre, &BTreeMap::new());
    match (&c.expect, result) {
        (Expect::Valid { receipt, gas_used, bloom, .. }, Ok(got)) => {
            let mut why = vec![];
            if got.state_root != c.post_root {
                why.push(format!("state root {} not {}", got.state_root, c.post_root));
            }
            if got.gas_used != *gas_used {
                why.push(format!("gas used {} not {gas_used}", got.gas_used));
            }
            if got.bloom.as_slice() != bloom.as_slice() {
                why.push("the logs bloom differs".into());
            }
            let logs: Vec<Log> = got.receipts.iter().flat_map(|r| r.logs().to_vec()).collect();
            let logs_hash = keccak256(alloy_rlp::encode(&logs));
            if logs_hash != c.logs_hash {
                why.push(format!("logs hash {logs_hash} not {}", c.logs_hash));
            }
            let mut bytes = vec![];
            got.receipts[0].eip2718_encode_with_bloom(&got.receipts[0].bloom(), &mut bytes);
            if bytes != *receipt {
                why.push(format!("receipt {} not {}", alloy_primitives::hex::encode(&bytes), alloy_primitives::hex::encode(receipt)));
            }
            if why.is_empty() {
                t.pass();
            } else {
                t.fail(&c.id, why.join("; "));
            }
        }
        (Expect::Valid { .. }, Err(e)) => t.fail(&c.id, format!("a valid transaction was refused: {e}")),
        (Expect::Invalid { exception, .. }, Ok(_)) => t.fail(&c.id, format!("an invalid transaction ({exception}) was accepted")),
        (Expect::Invalid { exception, rule }, Err(e)) => match check_refusal(&e, exception, rule.as_deref()) {
            Ok(()) => t.pass(),
            Err(why) => t.fail(&c.id, why),
        },
    }
}

#[test]
fn the_fixtures_replay_in_the_node() {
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
    t.finish("the node's replay");
}

#[allow(dead_code)]
fn _types(_: Address) {}
