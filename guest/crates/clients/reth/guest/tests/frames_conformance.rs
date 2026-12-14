// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The guest replays the execution-spec fixtures of the frame transaction work: blockchain tests (a block and the pre-state's witness,
//! through the guest's own stateless validation) and state tests (one transaction, wrapped in a block whose header carries the roots the
//! fixture says). A valid case must be accepted with the header's own hash; an invalid one must be refused for the rule it names when it
//! names one (`expectRule`) and otherwise for a rule its exception class allows: a refusal for anything else (a witness node that is
//! missing, a root that differs, a gas that differs) is not the refusal the case is about. The state root, the receipts root, the gas used
//! and the logs bloom are those of the fixture: the guest checks the header against them, and the test never reads them from the guest.
//!
//! The fixtures replayed are in `FRAMES_FIXTURES` (folders, separated by `:`); with none set, this repository's own: the sample taken from
//! the port's fixtures (`tests/frames/conformance/sample`), the adapter vectors (`ar`) and the invalid blocks (`blocks`). Every block of a
//! chain is replayed: the pre-state of one is the state that the guest's own execution of the one before left, and its root is the header's.
//! With `FRAMES_ZISK_OUT` set the test also writes each case as an input of the guest's ELF (see `tests/frames/conformance/zisk.sh`).

mod block;
mod common;
#[path = "../../../../../../tests/frames/conformance/fixture.rs"]
mod fixture;

use std::path::PathBuf;

use alloy_consensus::{constants::EMPTY_OMMER_ROOT_HASH, BlockBody, Header};
use alloy_eips::{eip2718::Decodable2718, eip7685::EMPTY_REQUESTS_HASH, Encodable2718};
use alloy_primitives::{Bloom, Bytes, B256, U256};
use alloy_trie::{root::ordered_trie_root_with_encoder, EMPTY_ROOT_HASH, KECCAK_EMPTY};
use block::{root_and_witness_nodes, Acct, State};
use fixture::*;
use guest_reth::frame::{OstiaBlock, OstiaEvmConfig, OstiaGuestFactory, OstiaTx};
use revm::database::BundleState;
use stateless_reth_tries::zeth::SparseState;

pub fn to_state(w: &World) -> State {
    w.iter().map(|(a, x)| (*a, Acct { nonce: x.nonce, balance: x.balance, code: x.code.clone(), storage: x.storage.clone() })).collect()
}

/// The chain config the fixture's network needs: the guest's, with the fixture's chain id, the ML-DSA settings (`0x12` and `0x13` from time 0, and
/// `0x14` from `time87`, which is the fixture's time: `0x14` comes with the first rule set) and the first frame rule set at the fixture's time. The prices of the
/// release (the fixtures' fork) apply from that time: a network whose release is at time 0 has them from the start, and one with a transition (the fork's time)
/// has the first entry's prices before it and the price list's entry from it. With a `rule_set_2` time, `ostiaSlhDsa` (the head's figures of `claims-slh128s.json`) and
/// a rev-2 entry that holds the three rows start there.
pub fn config_for(chain_id: u64, frames: u64, rule_set_2: Option<u64>) -> alloy_genesis::ChainConfig {
    let mut c = block::chain_config(frames);
    c.chain_id = chain_id;
    let mldsa = if frames == 0 {
        serde_json::json!({ "time": 0, "base44": 24057, "base65": 37380, "perWord": 6, "time87": 0, "base87": 56743 })
    } else {
        serde_json::json!({
            "time": 0, "base44": 39168, "base65": 65720, "perWord": 42, "time87": frames, "base87": 112000,
            "prices": [{ "time": frames, "base44": 24057, "base65": 37380, "base87": 56743, "perWord": 6 }]
        })
    };
    c.extra_fields.insert("ostiaMlDsa".into(), mldsa);
    let mut rule_sets = vec![serde_json::json!({ "rev": 1, "time": frames, "mldsa65Gas": 37800, "mldsa87Gas": 57300 })];
    if let Some(time) = rule_set_2 {
        let head = rule_set_2_head();
        let mut slhdsa = head["ostiaSlhDsa"].clone();
        slhdsa["time"] = serde_json::json!(time);
        c.extra_fields.insert("ostiaSlhDsa".into(), slhdsa);
        rule_sets.push(serde_json::json!({ "rev": 2, "time": time, "verifiers": { "0x7713": 37800, "0x7714": 57300, "0x7715": head["verifiers"]["0x7715"] } }));
    }
    c.extra_fields.insert("ostiaFrames".into(), rule_sets.into());
    c
}

/// The folders to replay, and whether they are this repository's own.
pub fn fixture_dirs() -> (Vec<PathBuf>, bool) {
    if let Ok(v) = std::env::var("FRAMES_FIXTURES") {
        return (v.split(':').filter(|s| !s.is_empty()).map(PathBuf::from).collect(), false);
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../../tests/frames/conformance");
    (["sample", "ar", "blocks"].iter().map(|d| root.join(d)).filter(|p| p.exists()).collect(), true)
}

fn decode_block(rlp: &[u8]) -> Result<OstiaBlock, String> {
    alloy_rlp::Decodable::decode(&mut &rlp[..]).map_err(|e| format!("the block does not decode: {e}"))
}

/// The name of the core crate's rule that refuses a transaction's bytes in its decoder, when it does.
fn decode_rule(raw: &[u8]) -> Option<String> {
    ostia_frames::decode(raw).err().map(|e| format!("{e:?}").split('(').next().unwrap_or("").to_string())
}

/// A block of the guest through its validation, with the keys recovered from the block's own signatures: the hash it commits to, and the
/// changes its execution made to the state.
fn run_block(block: OstiaBlock, witness: alloy_rpc_types_debug::ExecutionWitness, config: &alloy_genesis::ChainConfig) -> Result<(B256, BundleState), String> {
    let keys = guest_reth::recover_keys(&block.body.transactions).map_err(|e| format!("keys: {e:#}"))?;
    let spec = guest_reth::get_chain_spec(config);
    let recovered = guest_reth::verify_signatures(block, spec.clone(), keys).map_err(|e| format!("{e:?}"))?;
    let settings = cze_rules::mldsa_schedule(config).expect("the chain config's ostiaMlDsa is valid");
    let slhdsa = cze_rules::slhdsa_settings(config).expect("the chain config's ostiaSlhDsa is valid");
    let frames = cze_rules::frames_settings(config).expect("the chain config's ostiaFrames is valid");
    let evm_config = OstiaEvmConfig::new(spec.clone(), OstiaGuestFactory::from_schedule(settings, slhdsa).with_frames(frames));
    let out = stateless_reth::stateless_validation_recovered_with_trie::<SparseState, _, _>(recovered, witness, spec, evm_config)
        .map_err(|e| format!("{e:?}"))?;
    Ok((out.block_hash, out.execution_output.state))
}

/// The world after a block: the block's changes over it, as the guest's execution reports them.
fn apply(world: &mut World, bundle: &BundleState) {
    let by_hash: std::collections::BTreeMap<B256, Vec<u8>> =
        world.values().filter(|a| !a.code.is_empty()).map(|a| (alloy_primitives::keccak256(&a.code), a.code.clone())).collect();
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
        if account.status.was_destroyed() {
            entry.storage.clear();
        }
        entry.nonce = info.nonce;
        entry.balance = info.balance;
        entry.code = code;
        for (slot, value) in account.storage.iter() {
            if value.present_value().is_zero() {
                entry.storage.remove(slot);
            } else {
                entry.storage.insert(*slot, value.present_value());
            }
        }
    }
}

/// What a case gives the zkVM run: the block, the keys and the witness, with the chain config's name.
pub struct ZiskCase<'a> {
    pub id: &'a str,
    pub config: &'a str,
    pub chain_id: u64,
    pub frames: u64,
    pub rule_set_2: Option<u64>,
    pub block: &'a OstiaBlock,
    pub witness: &'a alloy_rpc_types_debug::ExecutionWitness,
    /// `accept <hash>` or `reject <rule>`.
    pub expect: String,
}

/// Writes a case as an input of the guest's ELF when `FRAMES_ZISK_OUT` is set: `<n>.bin`, a line of `index.tsv`, and the chain config
/// of its name (`<config>.config.json`, the `config` of the genesis its ELF is built for).
fn write_zisk(z: ZiskCase<'_>) {
    let Some(dir) = std::env::var_os("FRAMES_ZISK_OUT").map(PathBuf::from) else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let config = config_for(z.chain_id, z.frames, z.rule_set_2);
    let keys = guest_reth::recover_keys(&z.block.body.transactions).ok();
    // A block whose keys cannot be recovered is not an input of the program (its signatures are checked before it runs).
    let Some(keys) = keys else { return };
    let keys: Vec<Option<stateless_reth::UncompressedPublicKey>> = keys;
    let n = std::fs::read_dir(&dir).unwrap().filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|x| x == "bin")).count();
    let name = format!("n{n:05}");
    std::fs::write(dir.join(format!("{name}.bin")), block::zisk_input(z.block.clone(), keys, z.witness.clone(), &config)).unwrap();
    std::fs::write(dir.join(format!("{}.config.json", z.config)), serde_json::to_vec_pretty(&config).unwrap()).unwrap();
    use std::io::Write;
    let mut index = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("index.tsv")).unwrap();
    writeln!(index, "{name}\t{}\t{}\t{}", z.config, z.expect, z.id).unwrap();
}

/// The name of a chain config: the chain id, the time of the first rule set and the time of rule set 2 when there is one, which are all that differs between the fixtures'.
fn config_name(chain_id: u64, frames: u64, rule_set_2: Option<u64>) -> String {
    let rule_set_2 = rule_set_2.map(|time| format!("-rule-set-2-at-{time}")).unwrap_or_default();
    format!("chain-{chain_id}-frames-at-{frames}{rule_set_2}")
}

/// The expectation line of a block for the zkVM run: the rule it must be refused for, or the hash it must commit to.
fn zisk_expect(exception: Option<&str>, rule: Option<&str>, want: B256) -> String {
    match exception {
        None => format!("accept {want:x}"),
        Some(x) => {
            let rule = rule.map(String::from).or_else(|| class_rules(x).ok().map(|r| r.join("|"))).unwrap_or_default();
            format!("reject {rule}")
        }
    }
}

fn replay_chain(c: &ChainCase, t: &mut Tally) {
    let Some(frames) = frames_time(&c.network) else {
        t.skip(&c.id, format!("the network {} is not one this repository runs", c.network));
        return;
    };
    let config = config_for(c.chain_id, frames, rule_set_2_time(&c.network));
    let mut world = c.pre.clone();
    let (root, _, _) = root_and_witness_nodes(&to_state(&world));
    if root != c.genesis_root {
        t.fail(&c.id, format!("the pre-state's root {root} is not the genesis block's {}", c.genesis_root));
        return;
    }
    let genesis = decode_block(&c.genesis_rlp).expect("the genesis block").header;
    let mut headers = vec![Bytes::from(alloy_rlp::encode(&genesis))];
    let mut last_valid = None;
    for (i, b) in c.blocks.iter().enumerate() {
        let id = format!("{}#block{}", c.id, i + 1);
        let block = match decode_block(&b.rlp) {
            Ok(block) => block,
            Err(e) => {
                // A block that does not decode is refused by the decoder: a case of the FORMAT class may say so, and no other.
                match &b.exception {
                    Some(x) => match check_rule("Rlp", x, b.rule.as_deref()) {
                        Ok(()) => t.pass(),
                        Err(why) => t.fail(&id, format!("{why}: {e}")),
                    },
                    None => t.fail(&id, e),
                }
                return;
            }
        };
        let (state, nodes_codes) = {
            let state = to_state(&world);
            let (_, nodes, codes) = root_and_witness_nodes(&state);
            (state, (nodes, codes))
        };
        let _ = state;
        let witness = alloy_rpc_types_debug::ExecutionWitness { state: nodes_codes.0, codes: nodes_codes.1, keys: vec![], headers: headers.clone() };
        let want = block.header.hash_slow();
        write_zisk(ZiskCase {
            id: &id,
            config: &config_name(c.chain_id, frames, rule_set_2_time(&c.network)),
            chain_id: c.chain_id,
            frames,
            rule_set_2: rule_set_2_time(&c.network),
            block: &block,
            witness: &witness,
            expect: zisk_expect(b.exception.as_deref(), b.rule.as_deref(), want),
        });
        let header = block.header.clone();
        let result = run_block(block, witness, &config);
        match (&b.exception, result) {
            (None, Ok((got, bundle))) if got == want => {
                t.pass();
                apply(&mut world, &bundle);
                headers.push(Bytes::from(alloy_rlp::encode(&header)));
                last_valid = Some(got);
            }
            (None, Ok((got, _))) => {
                t.fail(&id, format!("accepted, but with the hash {got}, not {want}"));
                return;
            }
            (None, Err(e)) => {
                t.fail(&id, format!("a valid block was refused: {e}"));
                return;
            }
            (Some(x), Ok(_)) => {
                t.fail(&id, format!("an invalid block ({x}) was accepted"));
                return;
            }
            (Some(x), Err(e)) => {
                // The chain ends at the first invalid block.
                match check_refusal(&e, x, b.rule.as_deref()) {
                    Ok(()) => t.pass(),
                    Err(why) => t.fail(&id, why),
                }
                break;
            }
        }
    }
    // What the chain leaves is the fixture's `postState`, and its last valid block is the fixture's `lastblockhash`.
    if world_root(&world) != world_root(&c.post) {
        t.fail(&format!("{}#post", c.id), format!("the state after the chain has the root {}, not the fixture's {}", world_root(&world), world_root(&c.post)));
    }
    if last_valid.is_some_and(|h| h != c.last_hash) {
        t.fail(&format!("{}#last", c.id), format!("the last valid block is {:?}, not the fixture's {}", last_valid, c.last_hash));
    }
}

/// A state test's transaction as a block with the witness of its pre-state: the parent holds the pre-state, the header the roots the fixture gives
/// (the state root, the receipts root of the receipt's bytes, the gas and the bloom), the base fee and the gas limit of its environment. The hash is the one
/// the guest must commit to when the case is valid.
fn state_block(c: &StateCase, tx: OstiaTx) -> (OstiaBlock, alloy_rpc_types_debug::ExecutionWitness, B256) {
    let (pre_root, nodes, codes) = root_and_witness_nodes(&to_state(&c.pre));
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
    (block, witness, want)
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
    let config = config_for(c.chain_id, frames, rule_set_2_time(&c.network));
    let tx = match OstiaTx::decode_2718_exact(&c.tx) {
        Ok(tx) => tx,
        Err(e) => {
            // A transaction that does not decode at all: the block cannot hold it. It is refused by the decoder's rule, which the case's
            // class (and its `expectRule`) must allow.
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
    let (block, witness, want) = state_block(c, tx);
    let (exception, rule) = match &c.expect {
        Expect::Valid { .. } => (None, None),
        Expect::Invalid { exception, rule } => (Some(exception.as_str()), rule.as_deref()),
    };
    write_zisk(ZiskCase { id: &c.id, config: &config_name(c.chain_id, frames, rule_set_2_time(&c.network)), chain_id: c.chain_id, frames, rule_set_2: rule_set_2_time(&c.network), block: &block, witness: &witness, expect: zisk_expect(exception, rule, want) });
    let result = run_block(block, witness, &config);
    match (&c.expect, result) {
        (Expect::Valid { .. }, Ok((got, _))) if got == want => t.pass(),
        (Expect::Valid { .. }, Ok((got, _))) => t.fail(&c.id, format!("accepted with the hash {got}, not {want}")),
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
fn the_fixtures_replay_in_the_guest() {
    let mut t = Tally::default();
    let (dirs, default_run) = fixture_dirs();
    assert!(!dirs.is_empty(), "no fixture folder to replay");
    for dir in dirs {
        replay(load_dir(&dir), &mut t);
    }
    t.finish("the guest's replay", pinned_count(default_run));
}

// ---- the controls: the replay must be able to fail ----

/// The first case of the sample for which `pick` holds.
fn sample_state(pick: impl Fn(&StateCase) -> bool) -> StateCase {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../../tests/frames/conformance/sample");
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

    // The state root.
    let mut s = good.clone();
    s.post_root = B256::repeat_byte(0x11);
    assert_eq!(replays(&s).failed.len(), 1, "a changed state root");
    // The gas.
    let mut s = good.clone();
    if let Expect::Valid { gas_used, .. } = &mut s.expect {
        *gas_used += 1;
    }
    assert_eq!(replays(&s).failed.len(), 1, "a changed gas");
    // The receipt.
    let mut s = good.clone();
    if let Expect::Valid { receipt, .. } = &mut s.expect {
        let last = receipt.len() - 1;
        receipt[last] ^= 1;
    }
    assert_eq!(replays(&s).failed.len(), 1, "a changed receipt");
    // A valid case that says it is invalid.
    let mut s = good.clone();
    s.expect = Expect::Invalid { exception: "TransactionException.TYPE_6_INVALID_FRAME_EXECUTION".into(), rule: None };
    assert_eq!(replays(&s).failed.len(), 1, "a valid case that says it is invalid");
}

#[test]
fn a_refusal_must_be_for_the_rule_of_the_case() {
    let bad = sample_state(is_frame_refusal);
    let t = replays(&bad);
    assert!(t.failed.is_empty(), "the case as it is: {t:?}");
    // The other class.
    let mut s = bad.clone();
    s.expect = Expect::Invalid { exception: "TransactionException.TYPE_6_INVALID_FRAME_FORMAT".into(), rule: None };
    assert_eq!(replays(&s).failed.len(), 1, "the other class");
    // A rule that is not the one that refuses.
    let mut s = bad.clone();
    s.expect = Expect::Invalid { exception: "TransactionException.TYPE_6_INVALID_FRAME_EXECUTION".into(), rule: Some("NoPayer".into()) };
    let t = replays(&s);
    if t.failed.is_empty() {
        // The sample's case happens to be a refusal for that rule; use the other one.
        s.expect = Expect::Invalid { exception: "TransactionException.TYPE_6_INVALID_FRAME_EXECUTION".into(), rule: Some("SenderBeforeApproval".into()) };
        assert_eq!(replays(&s).failed.len(), 1, "a rule that is not the refusing one");
    }
    // A class nobody mapped.
    let mut s = bad;
    s.expect = Expect::Invalid { exception: "TransactionException.SOMETHING_NEW".into(), rule: None };
    assert_eq!(replays(&s).failed.len(), 1, "an unmapped class");
}

/// The control of 5.5 item 8 that tells a refusal for a rule from a refusal for a missing witness node. It takes a block exactly as the replay builds
/// it, and shows that the block is accepted with its whole witness (the twin); then it drops each node of the witness in turn. The nodes that the block's
/// execution reads (the root, and the accounts and storage its frames touch) each make the guest refuse the block, and none of those refusals is a rule of
/// a transaction: so a case that names a rule cannot pass on a missing node. A node that is missing where the state is read ends the guest's run in a panic
/// (in the zkVM a trap, as a refusal for a rule does), so the run is caught and the panic's text is the refusal. Returns the nodes whose absence the guest
/// refused, with the text of each.
fn refusals_without_a_node(
    block: &OstiaBlock,
    witness: &alloy_rpc_types_debug::ExecutionWitness,
    config: &alloy_genesis::ChainConfig,
    want: B256,
) -> Vec<(usize, String)> {
    let (got, _) = run_block(block.clone(), witness.clone(), config).expect("the twin: the block with its whole witness");
    assert_eq!(got, want, "the twin is accepted with the block's hash");
    let mut refused = vec![];
    for i in 0..witness.state.len() {
        let mut cut = witness.clone();
        cut.state.remove(i);
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_block(block.clone(), cut, config)));
        match run {
            Ok(Ok((hash, _))) => assert_eq!(hash, want, "a block that needs no node {i} is the same block"),
            Ok(Err(e)) => refused.push((i, e)),
            Err(panic) => {
                let text = panic.downcast_ref::<String>().cloned().or_else(|| panic.downcast_ref::<&str>().map(|t| t.to_string())).unwrap_or_default();
                refused.push((i, format!("panic: {text}")));
            }
        }
    }
    for (i, e) in &refused {
        assert!(rule_of(e).is_none(), "the refusal without the witness node {i} names a rule of a transaction: {e}");
        for rule in [None, Some("ClaimFailed"), Some("NoPayer")] {
            assert!(check_refusal(e, "TransactionException.TYPE_6_INVALID_FRAME_EXECUTION", rule).is_err(), "{e}");
        }
    }
    refused
}

#[test]
fn a_missing_witness_node_is_not_a_rule_refusal() {
    // A state test of the sample: the block as `replay_state` builds it.
    let s = sample_state(is_valid);
    let config = config_for(s.chain_id, frames_time(&s.network).unwrap(), rule_set_2_time(&s.network));
    let (block, witness, want) = state_block(&s, OstiaTx::decode_2718_exact(&s.tx).unwrap());
    let refused = refusals_without_a_node(&block, &witness, &config, want);
    // The root of the state, and at least one node that only the frames' execution reads.
    let (pre_root, _, _) = root_and_witness_nodes(&to_state(&s.pre));
    assert!(refused.iter().any(|(i, _)| alloy_primitives::keccak256(&witness.state[*i]) == pre_root), "the root of the state is needed");
    assert!(refused.len() >= 2, "a frame reads a node besides the root: {} refused of {}", refused.len(), witness.state.len());

    // A block of `blocks/` (the node's valid block at the first level), as `replay_chain` builds the witness of its first block.
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../../tests/frames/conformance/blocks");
    let chain = load_dir(&dir)
        .into_iter()
        .find_map(|c| match c {
            Case::Chain(c) if c.id.contains("valid-65") => Some(c),
            _ => None,
        })
        .expect("the valid block of blocks/");
    let config = config_for(chain.chain_id, frames_time(&chain.network).unwrap(), rule_set_2_time(&chain.network));
    let (_, nodes, codes) = root_and_witness_nodes(&to_state(&chain.pre));
    let genesis = decode_block(&chain.genesis_rlp).expect("the genesis block").header;
    let witness = alloy_rpc_types_debug::ExecutionWitness { state: nodes, codes, keys: vec![], headers: vec![Bytes::from(alloy_rlp::encode(&genesis))] };
    let block = decode_block(&chain.blocks[0].rlp).expect("the block");
    let want = block.header.hash_slow();
    let refused = refusals_without_a_node(&block, &witness, &config, want);
    assert!(refused.len() >= 2, "a frame reads a node besides the root: {} refused of {}", refused.len(), witness.state.len());
}
