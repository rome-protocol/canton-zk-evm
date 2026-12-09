// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The fixture of the chain test's frame step (`tests/frame-send.json`): an ML-DSA-65 send through the test account (a proof frame, the account's VERIFY frame and a SENDER
//! frame to an app that stores a value), signed with a fixed key, the two accounts it needs in the genesis, and what a block holding it must give. The numbers are the
//! ones this crate's own block executor gives, so the chain test compares the node image with them. `OSTIA_WRITE_FIXTURE=1 cargo test --test chain_fixture` writes the file.

mod common;

use alloy_consensus::{transaction::Recovered, Header};
use alloy_primitives::{Bytes, B256};
use common::*;
use evm2::evm::InMemoryDB;
use ostia_node::{FrameTransaction, OstiaEvmConfig, OstiaReceipt, OstiaTx};
use reth_chainspec::{Chain, ChainSpecBuilder};
use reth_evm::{
    execute::{BlockExecutor, BlockExecutorFactory},
    ConfigureEvm,
};
use reth_evm_ethereum::EthBlockExecutionCtx;
use std::{borrow::Cow, sync::Arc};

/// The most the transaction may pay in total: far above the cost at the chain's base fee (about 229,000 gas at 1 gwei).
const MAX_FEE: u64 = 10_000_000_000_000_000;
const FIXTURE: &str = include_str!("frame-send.json");

fn hex(b: &[u8]) -> String {
    format!("0x{}", b.iter().map(|x| format!("{x:02x}")).collect::<String>())
}

/// The second account of the fixture: the send the chain test offers to the pool (the first goes into a block through the builder's own call).
const POOL_SENDER: alloy_primitives::Address = alloy_primitives::Address::new([0x55; 20]);
const POOL_APP: alloy_primitives::Address = alloy_primitives::Address::new([0x66; 20]);
/// The third: a send the pool takes (its claim holds and its declared gas is in bounds) whose VERIFY frame cannot run in the gas it declares, so a block that is offered it
/// must leave it out, and the pool must drop it after the bounded number of failed builds.
const BAD_SENDER: alloy_primitives::Address = alloy_primitives::Address::new([0x77; 20]);

/// One send: an ML-DSA-65 transaction from `sender` through the test account to `app`, run by the node's own block executor over the accounts it needs.
fn send(sender: alloy_primitives::Address, app: alloy_primitives::Address) -> serde_json::Value {
    send_with(sender, app, 40_000, true)
}

/// The same with the VERIFY frame's gas limit.
fn send_with(sender: alloy_primitives::Address, app: alloy_primitives::Address, verify_limit: u64, runs: bool) -> serde_json::Value {
    let verify = || f(ostia_frames::Mode::Verify, 3, None, verify_limit, &[]);
    let key = key65(1);
    let raw = signed_from(sender, &key, vec![verify(), call(app, 100_000)], nz(1), MAX_FEE, |_, sig| sig);
    // The same send with one byte of the signature changed, and at the nonce after: the pool must refuse each.
    let forged = signed_from(sender, &key, vec![verify(), call(app, 100_000)], nz(1), MAX_FEE, |_, mut sig| {
        sig[10] ^= 1;
        sig
    });
    let later_nonce = signed_from(sender, &key, vec![verify(), call(app, 100_000)], nz(2), MAX_FEE, |_, sig| sig);
    let tx = FrameTransaction::from_envelope_bytes(Bytes::from(raw.clone())).unwrap();
    let account_code = test_account_code(key.verifier(), key.key_hash());

    // The block, through the node's own executor, at the base fee the test uses (the gas does not depend on it).
    let mut db = InMemoryDB::default();
    for (address, info) in [(sender, code_account(&account_code, 1_000_000_000_000_000_000, nz(1))), (COINBASE, eoa(0)), (app, code_account(STORE, 0, nz(1)))] {
        db.insert_account_info(&address, info);
    }
    let spec = ChainSpecBuilder::mainnet().chain(Chain::from_id(CHAIN_ID)).osaka_activated().build();
    let config = OstiaEvmConfig::new(Arc::new(spec), factory());
    let header = Header {
        number: 1,
        timestamp: 1_800_000_000,
        gas_limit: 30_000_000,
        base_fee_per_gas: Some(BASE_FEE),
        beneficiary: COINBASE,
        parent_beacon_block_root: Some(B256::ZERO),
        excess_blob_gas: Some(0),
        blob_gas_used: Some(0),
        ..Default::default()
    };
    let env = config.evm_env(&header).unwrap();
    let evm = config.evm_with_env(db, env);
    let ctx = EthBlockExecutionCtx {
        tx_count_hint: Some(1),
        parent_hash: B256::ZERO,
        parent_beacon_block_root: header.parent_beacon_block_root,
        ommers: &[],
        withdrawals: Some(Cow::Owned(vec![])),
        extra_data: Bytes::new(),
        slot_number: None,
    };
    let mut executor = config.block_executor_factory().create_executor(evm, ctx);
    executor.apply_pre_execution_changes().unwrap();
    let ran = executor.execute_transaction(Recovered::new_unchecked(OstiaTx::Frame(tx.clone()), sender));
    if !runs {
        // The node's executor refuses it as an invalid transaction (not as a fatal error of the block), which is what lets a payload builder leave it out.
        assert!(
            matches!(ran, Err(reth_evm::execute::BlockExecutionError::Validation(reth_evm::execute::BlockValidationError::InvalidTx { .. }))),
            "the executor refuses the send as an invalid transaction: {:?}",
            ran.map(|_| ())
        );
        return serde_json::json!({
            "sender": hex(sender.as_slice()),
            "alloc": { hex(sender.as_slice()).trim_start_matches("0x"): { "balance": "0xde0b6b3a7640000", "nonce": "0x1", "code": hex(&account_code) } },
            "raw": hex(&raw),
            "txHash": hex(tx.tx_hash().as_slice()),
        });
    }
    ran.unwrap();
    let output = executor.finish().unwrap();
    let OstiaReceipt::Frame(receipt) = &output.receipts[0] else { panic!("a frame receipt") };
    let payload = receipt.payload();
    assert!(receipt.all_succeeded() && payload.frame_receipts.iter().all(|f| f.status == 1), "the send succeeds in every frame");

    serde_json::json!({
        "sender": hex(sender.as_slice()),
        "app": hex(app.as_slice()),
        "alloc": {
            hex(sender.as_slice()).trim_start_matches("0x"): { "balance": "0xde0b6b3a7640000", "nonce": "0x1", "code": hex(&account_code) },
            hex(app.as_slice()).trim_start_matches("0x"): { "balance": "0x0", "nonce": "0x1", "code": hex(STORE) },
        },
        "raw": hex(&raw),
        "txHash": hex(tx.tx_hash().as_slice()),
        "forgedRaw": hex(&forged),
        "laterNonceRaw": hex(&later_nonce),
        "expect": {
            "frameStatuses": payload.frame_receipts.iter().map(|f| f.status).collect::<Vec<_>>(),
            "frameGasExecution": payload.frame_receipts.iter().map(|f| f.gas_used.execution).collect::<Vec<_>>(),
            "cumulativeGasUsed": payload.cumulative_gas_used,
            "payer": hex(payload.payer.as_slice()),
            "appSlot0": 1,
            "senderNonceAfter": 2,
            "receiptStatus": u8::from(receipt.all_succeeded()),
        }
    })
}

fn make() -> serde_json::Value {
    let mut first = send(SENDER, APP);
    let object = first.as_object_mut().unwrap();
    object.insert("about".into(), "The chain test's frame step: an ML-DSA-65 send through the test account, once into a block through the builder's call and once through the node's pool and payload builder (`pool`). Made by node/tests/chain_fixture.rs (OSTIA_WRITE_FIXTURE=1); the numbers are the node's own block executor's.".into());
    object.insert("chainId".into(), CHAIN_ID.into());
    object.insert("rule".into(), serde_json::json!({ "rev": 1, "mldsa65Gas": 66_200, "mldsa87Gas": 112_600 }));
    object.insert("pool".into(), send(POOL_SENDER, POOL_APP));
    object.insert("bad".into(), send_with(BAD_SENDER, POOL_APP, 50, false));
    first
}

#[test]
fn the_fixture_is_what_the_nodes_own_executor_gives() {
    let made = make();
    if std::env::var_os("OSTIA_WRITE_FIXTURE").is_some() {
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/frame-send.json"), serde_json::to_string_pretty(&made).unwrap() + "\n").unwrap();
        return;
    }
    let have: serde_json::Value = serde_json::from_str(FIXTURE).expect("tests/frame-send.json is JSON");
    assert_eq!(have, made, "tests/frame-send.json is not what the executor gives: OSTIA_WRITE_FIXTURE=1 cargo test --test chain_fixture writes it");
}
