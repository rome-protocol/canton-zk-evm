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
mod common;
#[path = "conformance_blocks/blocks.rs"]
mod blocks;
#[path = "../../tests/frames/conformance/fixture.rs"]
mod fixture;

use std::{borrow::Cow, collections::BTreeMap, path::PathBuf, sync::Arc};

use alloy_consensus::{
    proofs::calculate_receipt_root, transaction::{Recovered, SignerRecoverable}, BlockBody, Eip2718EncodableReceipt, Header, TxReceipt,
};
use alloy_eips::eip2718::Decodable2718;
use alloy_primitives::{keccak256, Bloom, Bytes, Log, B256, U256};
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
    mldsa_schedule_at(0).at(0)
}

/// The ML-DSA schedule of a fixture's network: `0x12` and `0x13` from time 0, and `0x14` from `time87`, which is the time of the first rule set (0x14 is part
/// of that release: before it, a call to `0x14` is a call to an account with no code). The prices of the release (the fixtures' fork) apply from that time: a network
/// whose release is at time 0 has them from the start, and a network with a transition (the fork's time) has the first entry's prices before it.
fn mldsa_schedule_at(time87: u64) -> ostia_frames::MlDsaSchedule {
    let release = ostia_frames::PriceEntry { time: time87, base44: 23_891, base65: 37_262, base87: 56_708, per_word: 6 };
    if time87 == 0 {
        let s = ostia_mldsa::Settings { time: 0, base44: release.base44, base65: release.base65, per_word: release.per_word, l87: Some(ostia_mldsa::Level87 { time87, base87: release.base87 }) };
        return ostia_frames::MlDsaSchedule::single(s);
    }
    let first = ostia_mldsa::Settings { time: 0, base44: 39_168, base65: 65_720, per_word: 42, l87: Some(ostia_mldsa::Level87 { time87, base87: 112_000 }) };
    ostia_frames::MlDsaSchedule::new(first, &[release]).expect("the schedule of the fixture network")
}

fn frame_settings(time: u64) -> ostia_frames::Settings {
    let mut entries = [ostia_frames::RuleEntry { rev: 0, time: 0, mldsa65_gas: 0, mldsa87_gas: 0 }; ostia_frames::MAX_RULE_SETS];
    entries[0] = ostia_frames::RuleEntry { rev: 1, time, mldsa65_gas: 37_700, mldsa87_gas: 57_300 };
    ostia_frames::Settings { len: 1, entries }
}

fn config_for(chain_id: u64, frames: u64) -> OstiaEvmConfig {
    let spec = ChainSpecBuilder::mainnet().chain(Chain::from_id(chain_id)).osaka_activated().build();
    let factory = FrameEvmFactory::from_schedule(Some(mldsa_schedule_at(frames))).with_frames(Some(frame_settings(frames)));
    OstiaEvmConfig::new(Arc::new(spec), factory)
}

/// The folders to replay, and whether they are this repository's own.
fn fixture_dirs() -> (Vec<PathBuf>, bool) {
    if let Ok(v) = std::env::var("FRAMES_FIXTURES") {
        return (v.split(':').filter(|s| !s.is_empty()).map(PathBuf::from).collect(), false);
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/frames/conformance");
    (["sample", "ar", "blocks"].iter().map(|d| root.join(d)).filter(|p| p.exists()).collect(), true)
}

/// The rule that refuses a block whose bytes the node cannot read: the rule of the first transaction the core crate refuses to read, and the decoder's otherwise.
fn block_decode_rule(rlp: &[u8]) -> String {
    let mut buf = rlp;
    let first = (|| {
        let outer = alloy_rlp::Header::decode(&mut buf).ok()?;
        let mut body = &buf[..outer.payload_length];
        let header = alloy_rlp::Header::decode(&mut body).ok()?;
        body = &body[header.payload_length..];
        let txs = alloy_rlp::Header::decode(&mut body).ok()?;
        let mut txs_buf = &body[..txs.payload_length];
        while !txs_buf.is_empty() {
            let item = alloy_rlp::Header::decode(&mut txs_buf).ok()?;
            let (bytes, rest) = txs_buf.split_at(item.payload_length);
            txs_buf = rest;
            if !item.list {
                if let Some(rule) = decode_rule(bytes) {
                    return Some(rule);
                }
            }
        }
        None
    })();
    first.unwrap_or_else(|| "Rlp".to_string())
}

/// The name of the core crate's rule that refuses a transaction's bytes before it can be run, when one does: its decoder, or the signature hash, which the node
/// needs to read the transaction (and which a non-empty `nonce_keys` refuses).
fn decode_rule(raw: &[u8]) -> Option<String> {
    let name = |e: ostia_frames::Error| format!("{e:?}").split('(').next().unwrap_or("").to_string();
    match ostia_frames::decode(raw) {
        Err(e) => Some(name(e)),
        Ok(tx) => ostia_frames::sig_hash(&tx, ostia_node::keccak_parts).err().map(name),
    }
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
            Err(e) => {
                // A block that does not decode is refused by the decoder: a case of the FORMAT class may say so, and no other.
                match &b.exception {
                    Some(x) => match check_rule(&block_decode_rule(&b.rlp), x, b.rule.as_deref()) {
                        Ok(()) => t.pass(),
                        Err(why) => t.fail(&id, format!("{why}: {e}")),
                    },
                    None => t.fail(&id, format!("the block does not decode: {e}")),
                }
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
    // What the chain leaves is the fixture's `postState`.
    if world_root(&world) != world_root(&c.post) {
        t.fail(&format!("{}#post", c.id), format!("the state after the chain has the root {}, not the fixture's {}", world_root(&world), world_root(&c.post)));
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
            // A transaction that does not decode: refused by the decoder's rule, which the case's class (and its `expectRule`) must allow.
            match (&c.expect, decode_rule(&c.tx)) {
                (Expect::Invalid { exception, rule }, Some(name)) => match check_rule(&name, exception, rule.as_deref()) {
                    Ok(()) => t.pass(),
                    Err(why) => t.fail(&c.id, format!("{why}: {e}")),
                },
                (Expect::Invalid { .. }, None) => t.fail(&c.id, format!("the transaction does not decode ({e}) but the core crate's decoder reads it")),
                (Expect::Valid { .. }, _) => t.fail(&c.id, format!("the transaction does not decode: {e}")),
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

fn replay(cases: Vec<Case>, t: &mut Tally) {
    for case in cases {
        match case {
            Case::Chain(c) if selected(&c.id) => replay_chain(&c, t),
            Case::State(c) if selected(&c.id) => replay_state(&c, t),
            Case::Skipped { id, why } => t.skip(&id, why),
            _ => {}
        }
    }
}

#[test]
fn the_fixtures_replay_in_the_node() {
    let mut t = Tally::default();
    let (dirs, default_run) = fixture_dirs();
    assert!(!dirs.is_empty(), "no fixture folder to replay");
    for dir in dirs {
        replay(load_dir(&dir), &mut t);
    }
    t.finish("the node's replay", pinned_count(default_run));
}

// ---- the controls: the replay must be able to fail ----

fn sample_state(pick: impl Fn(&StateCase) -> bool) -> StateCase {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/frames/conformance/sample");
    load_dir(&dir)
        .into_iter()
        .find_map(|c| match c {
            Case::State(s) if pick(&s) && frames_time(&s.network).is_some() => Some(s),
            _ => None,
        })
        .expect("a case of the sample")
}

fn is_valid(s: &StateCase) -> bool {
    matches!(s.expect, Expect::Valid { .. })
}

fn is_frame_refusal(s: &StateCase) -> bool {
    matches!(&s.expect, Expect::Invalid { exception, rule: None } if exception.ends_with("TYPE_6_INVALID_FRAME_EXECUTION"))
}

fn replays(s: &StateCase) -> Tally {
    let mut t = Tally::default();
    replay_state(s, &mut t);
    t
}

#[test]
fn a_changed_expected_value_fails_the_replay() {
    let good = sample_state(is_valid);
    assert!(replays(&good).failed.is_empty(), "the case as it is: {:?}", replays(&good));

    let mut s = good.clone();
    s.post_root = B256::repeat_byte(0x11);
    assert_eq!(replays(&s).failed.len(), 1, "a changed state root");
    let mut s = good.clone();
    if let Expect::Valid { gas_used, .. } = &mut s.expect {
        *gas_used += 1;
    }
    assert_eq!(replays(&s).failed.len(), 1, "a changed gas");
    let mut s = good.clone();
    if let Expect::Valid { receipt, .. } = &mut s.expect {
        let last = receipt.len() - 1;
        receipt[last] ^= 1;
    }
    assert_eq!(replays(&s).failed.len(), 1, "a changed receipt");
    let mut s = good.clone();
    s.logs_hash = B256::repeat_byte(0x22);
    assert_eq!(replays(&s).failed.len(), 1, "a changed logs hash");
    let mut s = good;
    s.expect = Expect::Invalid { exception: "TransactionException.TYPE_6_INVALID_FRAME_EXECUTION".into(), rule: None };
    assert_eq!(replays(&s).failed.len(), 1, "a valid case that says it is invalid");
}

#[test]
fn a_refusal_must_be_for_the_rule_of_the_case() {
    let bad = sample_state(is_frame_refusal);
    let t = replays(&bad);
    assert!(t.failed.is_empty(), "the case as it is: {t:?}");
    let mut s = bad.clone();
    s.expect = Expect::Invalid { exception: "TransactionException.TYPE_6_INVALID_FRAME_FORMAT".into(), rule: None };
    assert_eq!(replays(&s).failed.len(), 1, "the other class");
    let mut s = bad.clone();
    s.expect = Expect::Invalid { exception: "TransactionException.TYPE_6_INVALID_FRAME_EXECUTION".into(), rule: Some("NoPayer".into()) };
    if replays(&s).failed.is_empty() {
        s.expect = Expect::Invalid { exception: "TransactionException.TYPE_6_INVALID_FRAME_EXECUTION".into(), rule: Some("SenderBeforeApproval".into()) };
    }
    assert_eq!(replays(&s).failed.len(), 1, "a rule that is not the refusing one");
    let mut s = bad;
    s.expect = Expect::Invalid { exception: "TransactionException.SOMETHING_NEW".into(), rule: None };
    assert_eq!(replays(&s).failed.len(), 1, "an unmapped class");
}

/// The folder of the invalid blocks is what the node builds from the valid ones (`FRAMES_WRITE_BLOCKS=1` writes it).
#[test]
fn the_invalid_blocks_are_what_the_node_builds() {
    blocks::check_or_write();
}
