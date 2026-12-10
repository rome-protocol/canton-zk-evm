// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Blocks for the guest's validation: a pre-state and its witness, a block whose header carries the roots the test works out for itself
//! (the state root of the expected final accounts, the receipts root of the receipts' payload bytes, the transactions root of the
//! transactions' bytes), and the chain config the guest is built for, with frame transactions in force.
#![allow(dead_code)]

use std::collections::BTreeMap;

use alloy_consensus::{constants::EMPTY_OMMER_ROOT_HASH, BlockBody, Header};
use alloy_eips::{eip7685::EMPTY_REQUESTS_HASH, Encodable2718};
use alloy_primitives::{keccak256, logs_bloom, Address, Bytes, Log, B256, U256};
use alloy_rpc_types_debug::ExecutionWitness;
use alloy_trie::{
    proof::ProofRetainer,
    root::ordered_trie_root_with_encoder,
    HashBuilder, Nibbles, TrieAccount, EMPTY_ROOT_HASH, KECCAK_EMPTY,
};
use guest_reth::frame::{OstiaBlock, OstiaTx};

pub const GENESIS_TIME: u64 = 1_700_000_000;
/// The first rule set's time: the parent block is before it, the block after.
pub const RULES_TIME: u64 = GENESIS_TIME + 20;
pub const PARENT_TIME: u64 = GENESIS_TIME + 10;
pub const BLOCK_TIME: u64 = GENESIS_TIME + 22;
pub const GAS_LIMIT: u64 = 30_000_000;
pub use super::common::{BASE_FEE, COINBASE};

/// An account of the state a test works out.
#[derive(Clone, Default, Debug)]
pub struct Acct {
    pub nonce: u64,
    pub balance: U256,
    pub code: Vec<u8>,
    pub storage: BTreeMap<U256, U256>,
}

pub type State = BTreeMap<Address, Acct>;

fn trie(items: Vec<(B256, Vec<u8>)>) -> (B256, Vec<Bytes>) {
    if items.is_empty() {
        return (EMPTY_ROOT_HASH, vec![]);
    }
    let mut items = items;
    items.sort_by_key(|(k, _)| *k);
    let targets: Vec<Nibbles> = items.iter().map(|(k, _)| Nibbles::unpack(k)).collect();
    let mut hb = HashBuilder::default().with_proof_retainer(ProofRetainer::new(targets));
    for (k, v) in &items {
        hb.add_leaf(Nibbles::unpack(k), v);
    }
    let root = hb.root();
    let nodes = hb.take_proof_nodes().values().cloned().collect();
    (root, nodes)
}

/// The state root, every node of the account trie and the storage tries, and the code of every account.
pub fn root_and_witness_nodes(state: &State) -> (B256, Vec<Bytes>, Vec<Bytes>) {
    let mut nodes = vec![];
    let mut codes = vec![];
    let mut accounts = vec![];
    for (a, acct) in state {
        let storage: Vec<(B256, Vec<u8>)> = acct
            .storage
            .iter()
            .filter(|(_, v)| !v.is_zero())
            .map(|(k, v)| (keccak256(k.to_be_bytes::<32>()), alloy_rlp::encode(v)))
            .collect();
        let (storage_root, storage_nodes) = trie(storage);
        nodes.extend(storage_nodes);
        let code_hash = if acct.code.is_empty() {
            KECCAK_EMPTY
        } else {
            codes.push(Bytes::from(acct.code.clone()));
            keccak256(&acct.code)
        };
        let t = TrieAccount { nonce: acct.nonce, balance: acct.balance, storage_root, code_hash };
        accounts.push((keccak256(a), alloy_rlp::encode(t)));
    }
    let (root, account_nodes) = trie(accounts);
    nodes.extend(account_nodes);
    (root, nodes, codes)
}

/// The chain config the guest is built for (the default genesis's) with the ML-DSA settings and the first frame rule set at `rules_time`.
pub fn chain_config(rules_time: u64) -> alloy_genesis::ChainConfig {
    let mut c = cze_rules::chain_config();
    c.extra_fields.insert(
        "ostiaMlDsa".into(),
        serde_json::json!({ "time": 0, "base44": 39168, "base65": 65720, "perWord": 42, "time87": 0, "base87": 112000 }),
    );
    c.extra_fields.insert(
        "ostiaFrames".into(),
        serde_json::json!([{ "rev": 1, "time": rules_time, "mldsa65Gas": 66200, "mldsa87Gas": 112600 }]),
    );
    c
}

/// What a test says a block is: its transactions and what they leave.
pub struct Expected {
    pub pre: State,
    pub post: State,
    pub txs: Vec<OstiaTx>,
    /// The receipts' EIP-2718 bytes, written out by the test.
    pub receipts: Vec<Vec<u8>>,
    pub logs: Vec<Log>,
    pub gas_used: u64,
}

pub struct Built {
    pub block: OstiaBlock,
    pub witness: ExecutionWitness,
}

pub fn build(e: &Expected, timestamp: u64) -> Built {
    let (pre_root, nodes, codes) = root_and_witness_nodes(&e.pre);
    let (post_root, _, _) = root_and_witness_nodes(&e.post);
    let parent = Header {
        number: 99,
        gas_limit: GAS_LIMIT,
        gas_used: GAS_LIMIT / 2,
        timestamp: PARENT_TIME,
        state_root: pre_root,
        base_fee_per_gas: Some(BASE_FEE),
        ommers_hash: EMPTY_OMMER_ROOT_HASH,
        withdrawals_root: Some(EMPTY_ROOT_HASH),
        blob_gas_used: Some(0),
        excess_blob_gas: Some(0),
        parent_beacon_block_root: Some(B256::ZERO),
        requests_hash: Some(EMPTY_REQUESTS_HASH),
        ..Default::default()
    };
    let parent_hash = parent.hash_slow();
    let bloom = logs_bloom(e.logs.iter());
    let header = Header {
        parent_hash,
        ommers_hash: EMPTY_OMMER_ROOT_HASH,
        beneficiary: COINBASE,
        state_root: post_root,
        transactions_root: ordered_trie_root_with_encoder(&e.txs, |t, out| out.extend_from_slice(&t.encoded_2718())),
        receipts_root: ordered_trie_root_with_encoder(&e.receipts, |r, out| out.extend_from_slice(r)),
        logs_bloom: bloom,
        difficulty: U256::ZERO,
        number: 100,
        gas_limit: GAS_LIMIT,
        gas_used: e.gas_used,
        timestamp,
        base_fee_per_gas: Some(BASE_FEE),
        withdrawals_root: Some(EMPTY_ROOT_HASH),
        blob_gas_used: Some(0),
        excess_blob_gas: Some(0),
        parent_beacon_block_root: Some(B256::ZERO),
        requests_hash: Some(EMPTY_REQUESTS_HASH),
        ..Default::default()
    };
    let body = BlockBody { transactions: e.txs.clone(), ommers: vec![], withdrawals: Some(Default::default()) };
    let witness = ExecutionWitness { state: nodes, codes, keys: vec![], headers: vec![Bytes::from(alloy_rlp::encode(&parent))] };
    Built { block: OstiaBlock { header, body }, witness }
}

/// The block through the guest's own functions: the keys the block's transactions need, the senders, the validation.
pub fn validate(
    block: OstiaBlock,
    keys: Vec<Option<stateless_reth::UncompressedPublicKey>>,
    witness: ExecutionWitness,
    config: &alloy_genesis::ChainConfig,
) -> Result<B256, String> {
    let spec = guest_reth::get_chain_spec(config);
    let recovered = guest_reth::verify_signatures(block, spec.clone(), keys).map_err(|e| format!("{e:?}"))?;
    guest_reth::validate_block_stateless_for(recovered, witness, spec, config).map_err(|e| format!("{e:?}"))
}

fn frame_of(bytes: &[u8]) -> Vec<u8> {
    // One frame of a ZisK input: an 8-byte little-endian length, the bytes, zeros up to an 8-byte boundary.
    let mut out = (bytes.len() as u64).to_le_bytes().to_vec();
    out.extend_from_slice(bytes);
    out.resize(8 + bytes.len().next_multiple_of(8), 0);
    out
}

/// The input of the guest's ELF for a block: the public input (the block, the chain config, the keys) and the witness.
pub fn zisk_input(
    block: OstiaBlock,
    keys: Vec<Option<stateless_reth::UncompressedPublicKey>>,
    witness: ExecutionWitness,
    config: &alloy_genesis::ChainConfig,
) -> Vec<u8> {
    let public = guest_reth::RethInputPublic { block, chain_config: config.clone(), public_keys: keys }.serialize().unwrap();
    let witness = guest_reth::RethInputWitness::new(witness).serialize().unwrap();
    let mut out = frame_of(&public);
    out.extend_from_slice(&frame_of(&witness));
    out
}
