// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! A block through the node's `ConfigureEvm`: reth's block executor over the node's primitives, with two frame transactions and a type 2 transaction in it. A frame
//! transaction's receipt is the EIP's (the second one has a logged, a failed and a skipped frame), the receipts root over all three is the trie's, and the type 2
//! transaction runs and is receipted as it always was.

mod common;

use alloy_consensus::{
    proofs::calculate_receipt_root, transaction::Recovered, Eip2718EncodableReceipt, Header, Signed, TxEip1559, TxReceipt, TxType,
};
use alloy_primitives::{Address, Bytes, Signature, TxKind, B256, U256};
use common::*;
use evm2::evm::InMemoryDB;
use reth_chainspec::{Chain, ChainSpecBuilder};
use reth_evm::{execute::BlockExecutor, execute::BlockExecutorFactory, ConfigureEvm};
use reth_evm_ethereum::EthBlockExecutionCtx;
use ostia_node::{FramePayload, FrameTransaction, OstiaEvmConfig, OstiaReceipt, OstiaTx};
use std::{borrow::Cow, sync::Arc};

/// After Osaka's activation on the chain of the test (everything at time 0): the block's time is past the frame rule set's.
const BLOCK_TIME: u64 = 1_800_000_000;

/// Code accounts of the second frame transaction: one logs, one reverts.
const LOGGER: Address = Address::new([0x66; 20]);
const REVERTER: Address = Address::new([0x77; 20]);

fn config() -> OstiaEvmConfig {
    let spec = ChainSpecBuilder::mainnet().chain(Chain::from_id(CHAIN_ID)).osaka_activated().build();
    OstiaEvmConfig::new(Arc::new(spec), factory())
}

fn header() -> Header {
    Header {
        number: 1,
        timestamp: BLOCK_TIME,
        gas_limit: 30_000_000,
        base_fee_per_gas: Some(BASE_FEE),
        beneficiary: COINBASE,
        parent_beacon_block_root: Some(B256::ZERO),
        excess_blob_gas: Some(0),
        blob_gas_used: Some(0),
        ..Default::default()
    }
}

fn type_2(nonce: u64, to: Address) -> Recovered<OstiaTx> {
    let tx = TxEip1559 { chain_id: CHAIN_ID, nonce, gas_limit: 50_000, max_fee_per_gas: 100, max_priority_fee_per_gas: 2, to: TxKind::Call(to), value: U256::from(5), ..Default::default() };
    let signed = Signed::new_unhashed(tx, Signature::new(U256::from(1), U256::from(2), false));
    Recovered::new_unchecked(OstiaTx::Eth(signed.into()), OTHER)
}

/// The bytes of the core crate's one function for a payload, built from each frame's own status, gas and logs.
fn core_bytes(payload: &FramePayload) -> Vec<u8> {
    let logs: Vec<Vec<u8>> = payload.frame_receipts.iter().map(|f| alloy_rlp::encode(&f.logs)).collect();
    let frames: Vec<ostia_frames::FrameReceipt<'_>> = payload
        .frame_receipts
        .iter()
        .zip(&logs)
        .map(|(f, logs_rlp)| ostia_frames::FrameReceipt {
            status: match f.status {
                0 => ostia_frames::Status::Failure,
                1 => ostia_frames::Status::Success,
                2 => ostia_frames::Status::Skipped,
                other => panic!("a frame status is 0, 1 or 2, got {other}"),
            },
            gas_used_execution: f.gas_used.execution,
            gas_used_state: f.gas_used.state,
            logs_rlp,
        })
        .collect();
    let mut want = vec![0u8; ostia_frames::receipt_len(payload.cumulative_gas_used, &payload.payer.0 .0, &frames)];
    let n = ostia_frames::encode_receipt(payload.cumulative_gas_used, &payload.payer.0 .0, &frames, &mut want).unwrap();
    want.truncate(n);
    want
}

#[test]
fn a_block_with_a_frame_transaction_and_a_type_2_transaction() {
    let key = key65(1);
    let mut db = InMemoryDB::default();
    let extra = [
        (OTHER, eoa(1_000_000_000_000_000_000)),
        (Address::new([0x55; 20]), eoa(0)),
        (LOGGER, code_account(LOG_STORE, 0, nz(1))),
        (REVERTER, code_account(REVERT, 0, nz(1))),
    ];
    for (address, info) in world65(&key, &extra) {
        db.insert_account_info(&address, info);
    }
    let config = config();
    let header = header();
    let env = config.evm_env(&header).unwrap();
    let evm = config.evm_with_env(db, env);
    let ctx = EthBlockExecutionCtx {
        tx_count_hint: Some(2),
        parent_hash: B256::ZERO,
        parent_beacon_block_root: header.parent_beacon_block_root,
        ommers: &[],
        withdrawals: Some(Cow::Owned(vec![])),
        extra_data: Bytes::new(),
        slot_number: None,
    };
    let mut executor = config.block_executor_factory().create_executor(evm, ctx);
    executor.apply_pre_execution_changes().unwrap();

    let frame = FrameTransaction::from_envelope_bytes(Bytes::from(signed(&key, vec![verify(), call(APP, 100_000)], 1))).unwrap();
    let frame_tx = Recovered::new_unchecked(OstiaTx::Frame(frame.clone()), SENDER);
    executor.execute_transaction(frame_tx).unwrap();
    executor.execute_transaction(type_2(0, Address::new([0x55; 20]))).unwrap();
    // A second frame transaction from the same account: a frame that logs, one that succeeds, one that fails and the one after it, skipped.
    let second = FrameTransaction::from_envelope_bytes(Bytes::from(signed(
        &key,
        vec![verify(), call(LOGGER, 100_000), call(APP, 100_000).flags(4), call(REVERTER, 50_000).flags(4), call(APP, 100_000)],
        nz(2),
    )))
    .unwrap();
    executor.execute_transaction(Recovered::new_unchecked(OstiaTx::Frame(second), SENDER)).unwrap();
    let output = executor.finish().unwrap();

    let receipts = &output.receipts;
    assert_eq!(receipts.len(), 3);
    // The frame transaction's receipt: the EIP's shape, three frames succeeded, the account paid.
    let OstiaReceipt::Frame(r) = &receipts[0] else { panic!("a frame receipt, got {:?}", receipts[0]) };
    assert_eq!(r.payload().payer, SENDER);
    let statuses: Vec<u8> = r.payload().frame_receipts.iter().map(|f| f.status).collect();
    assert_eq!(statuses, [1, 1, 1]);
    assert_eq!(r.payload().frame_receipts[0].gas_used.execution, 66_300);
    // The calldata floor binds for a send this small (about 229,000), and nothing but a frame transaction's own gas is in the receipt.
    assert!(r.payload().cumulative_gas_used > 200_000 && r.payload().cumulative_gas_used < 400_000, "{}", r.payload().cumulative_gas_used);
    // It is the bytes of the core's one function for the payload.
    let mut got = Vec::new();
    receipts[0].eip2718_encode_with_bloom(&alloy_primitives::Bloom::ZERO, &mut got);
    assert_eq!(got, core_bytes(r.payload()), "the node's receipt variant and the core crate give the same bytes");

    // The type 2 transaction: the stock receipt, cumulative over both.
    let OstiaReceipt::Eth(stock) = &receipts[1] else { panic!("a stock receipt") };
    assert_eq!(stock.tx_type, TxType::Eip1559);
    assert!(stock.success);
    assert_eq!(stock.cumulative_gas_used, r.payload().cumulative_gas_used + 21_000);

    // The second frame transaction: the proof, the check and the logging call and the first app call succeeded, the reverting call failed, the last was skipped.
    let OstiaReceipt::Frame(second) = &receipts[2] else { panic!("a frame receipt, got {:?}", receipts[2]) };
    let statuses: Vec<u8> = second.payload().frame_receipts.iter().map(|f| f.status).collect();
    assert_eq!(statuses, [1, 1, 1, 1, 0, 2]);
    assert_eq!(second.payload().frame_receipts[2].logs.len(), 1);
    let mut got = Vec::new();
    receipts[2].eip2718_encode_with_bloom(&alloy_primitives::Bloom::ZERO, &mut got);
    assert_eq!(got, core_bytes(second.payload()), "a failed, a skipped and a logged frame give the core crate's bytes too");

    // The receipts root is the trie's over the receipts, and the block's gas is the last one's cumulative gas.
    let with_bloom: Vec<_> = receipts.iter().map(TxReceipt::with_bloom_ref).collect();
    let root = calculate_receipt_root(&with_bloom);
    assert_ne!(root, alloy_consensus::EMPTY_ROOT_HASH);
    assert_eq!(output.result.gas_used, receipts[2].cumulative_gas_used());
    let _ = frame.tx_hash();
}
