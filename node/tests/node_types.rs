// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The node assembled on its own primitives: reth's types for it (`OstiaNode`), the Engine API's payload with a type `0x06` transaction in it (to the node's block and back,
//! with the transactions' bytes and the block hash unchanged), the engine EVM's transaction iterator, the database's compression of a row, the pooled transaction, and the RPC's
//! shape of a frame transaction and of its receipt.

mod common;

use alloy_consensus::{
    transaction::Recovered, Block, BlockBody, Header, Signed, TxEip1559, TxReceipt, TxType,
};
use alloy_eips::eip2718::Encodable2718;
use alloy_primitives::{Address, Bytes, Signature, TxKind, B256, U256};
use alloy_rpc_types_engine::ExecutionData;
use common::*;
use ostia_node::{
    node::{
        engine::{OstiaEngineTypes, OstiaEngineValidator},
        pool::{OstiaPooledTransaction, OstiaPooledVariant},
        rpc::{rpc_receipt, OstiaRpcReceipt},
    },
    FrameTransaction, OstiaBlock, OstiaEvmConfig, OstiaNode, OstiaPrimitives, OstiaReceipt, OstiaTx,
};
use reth_chainspec::{Chain, ChainSpec, ChainSpecBuilder};
use reth_codecs::{Compress, Decompress};
use reth_engine_primitives::PayloadValidator;
use reth_evm::{ConfigureEngineEvm, ConvertTx, ExecutableTxIterator, ExecutableTxParts, ExecutableTxTuple, RecoveredTx};
use reth_node_api::NodeTypes;
use reth_payload_primitives::PayloadTypes;
use reth_primitives_traits::{SealedBlock, TransactionMeta};
use reth_transaction_pool::PoolTransaction;
use std::sync::Arc;

const BLOCK_TIME: u64 = 1_800_000_000;

fn spec() -> Arc<ChainSpec> {
    Arc::new(ChainSpecBuilder::mainnet().chain(Chain::from_id(CHAIN_ID)).osaka_activated().build())
}

fn frame_tx() -> FrameTransaction {
    let key = key65(1);
    FrameTransaction::from_envelope_bytes(Bytes::from(signed(&key, vec![verify(), call(APP, 100_000)], 1))).unwrap()
}

fn type_2() -> OstiaTx {
    let tx = TxEip1559 { chain_id: CHAIN_ID, nonce: 0, gas_limit: 50_000, max_fee_per_gas: 100, max_priority_fee_per_gas: 2, to: TxKind::Call(OTHER), value: U256::from(5), ..Default::default() };
    OstiaTx::Eth(Signed::new_unhashed(tx, Signature::new(U256::from(1), U256::from(2), false)).into())
}

fn block_of(txs: Vec<OstiaTx>) -> SealedBlock<OstiaBlock> {
    let header = Header {
        transactions_root: alloy_consensus::proofs::calculate_transaction_root(&txs),
        ommers_hash: alloy_consensus::EMPTY_OMMER_ROOT_HASH,
        number: 1,
        timestamp: BLOCK_TIME,
        gas_limit: 30_000_000,
        base_fee_per_gas: Some(BASE_FEE),
        beneficiary: COINBASE,
        parent_beacon_block_root: Some(B256::ZERO),
        excess_blob_gas: Some(0),
        blob_gas_used: Some(0),
        withdrawals_root: Some(alloy_consensus::EMPTY_ROOT_HASH),
        requests_hash: Some(alloy_eips::eip7685::EMPTY_REQUESTS_HASH),
        ..Default::default()
    };
    let body = BlockBody { transactions: txs, ommers: vec![], withdrawals: Some(Default::default()) };
    SealedBlock::seal_slow(Block { header, body })
}

/// What the engine's transaction iterator gives for a payload: each transaction and its sender.
fn decoded(it: impl ExecutableTxIterator<OstiaEvmConfig<ChainSpec>>) -> Vec<(OstiaTx, Address)> {
    let (raw, convert) = it.into_parts();
    raw.into_iter()
        .map(|r| {
            let tx = convert.convert(r).unwrap();
            let (_env, recovered) = tx.into_parts();
            (recovered.tx().clone(), *recovered.signer())
        })
        .collect()
}

#[test]
fn the_node_types_are_the_nodes_primitives_and_engine_types() {
    fn types<N: NodeTypes<Primitives = OstiaPrimitives, Payload = OstiaEngineTypes>>() {}
    types::<OstiaNode>();
}

#[test]
fn a_payload_with_a_frame_transaction_is_the_nodes_block_again() {
    let (frame, other) = (frame_tx(), type_2());
    let block = block_of(vec![OstiaTx::Frame(frame.clone()), other.clone()]);
    let hash = block.hash();
    let payload: ExecutionData = <OstiaEngineTypes as PayloadTypes>::block_to_payload(block, None);
    // The payload carries the transactions' EIP-2718 bytes: a type 0x06 one as `0x06 || rlp`.
    let txs = payload.payload.transactions();
    assert_eq!(txs[0].as_ref(), frame.as_bytes().as_ref());
    assert_eq!(txs[1].as_ref(), other.encoded_2718().as_slice());

    let validator = OstiaEngineValidator::new(spec());
    let back: SealedBlock<OstiaBlock> = PayloadValidator::<OstiaEngineTypes>::convert_payload_to_block(&validator, payload).expect("a well-formed payload");
    assert_eq!(back.hash(), hash, "the block hash is the same");
    let OstiaTx::Frame(f) = &back.body().transactions[0] else { panic!("the first transaction is a frame transaction") };
    assert_eq!(f.tx_hash(), frame.tx_hash());
    assert!(matches!(back.body().transactions[1], OstiaTx::Eth(_)));
}

#[test]
fn the_engine_evm_reads_a_frame_transaction_of_a_payload_and_recovers_its_sender_from_the_field() {
    let frame = frame_tx();
    let block = block_of(vec![OstiaTx::Frame(frame.clone())]);
    let payload: ExecutionData = <OstiaEngineTypes as PayloadTypes>::block_to_payload(block, None);
    let config = OstiaEvmConfig::new(spec(), factory());
    let env = config.evm_env_for_payload(&payload).unwrap();
    assert_eq!(env.block.timestamp, U256::from(BLOCK_TIME));
    let decoded = decoded(config.tx_iterator_for_payload(&payload).unwrap());
    assert_eq!(decoded.len(), 1);
    assert_eq!(decoded[0].1, SENDER, "the sender of a frame transaction is its field");
    assert!(matches!(decoded[0].0, OstiaTx::Frame(_)));
    let ctx = config.context_for_payload(&payload).unwrap();
    assert_eq!(ctx.tx_count_hint, Some(1));
}

#[test]
fn a_row_of_the_database_is_the_compact_row_and_reads_back() {
    // A frame transaction and a stock one: the compressed row is the Compact bytes, and decompression gives the value again.
    for tx in [OstiaTx::Frame(frame_tx()), type_2()] {
        let compressed = tx.clone().compress();
        let back = <OstiaTx as Decompress>::decompress(compressed.as_ref()).unwrap();
        assert_eq!(back.encoded_2718(), tx.encoded_2718());
    }
    // A stock transaction's row is the stock envelope's own, byte for byte.
    let OstiaTx::Eth(stock) = type_2() else { unreachable!() };
    assert_eq!(OstiaTx::Eth(stock.clone()).compress(), stock.compress());
    for receipt in [OstiaReceipt::Eth(alloy_consensus::EthereumReceipt { tx_type: TxType::Eip1559, success: true, cumulative_gas_used: 21_000, logs: vec![] })] {
        let back = <OstiaReceipt as Decompress>::decompress(receipt.clone().compress().as_ref()).unwrap();
        assert_eq!(back, receipt);
    }
}

#[test]
fn the_rpc_shows_a_frame_transaction_by_its_fields() {
    let frame = frame_tx();
    let tx = alloy_rpc_types_eth::Transaction {
        inner: Recovered::new_unchecked(OstiaTx::Frame(frame.clone()), SENDER),
        block_hash: Some(B256::repeat_byte(5)),
        block_number: Some(1),
        block_timestamp: Some(BLOCK_TIME),
        transaction_index: Some(0),
        effective_gas_price: Some(BASE_FEE as u128),
    };
    let json = serde_json::to_value(&tx).unwrap();
    assert_eq!(json["type"], "0x6");
    assert_eq!(json["from"], serde_json::json!(SENDER));
    assert_eq!(json["hash"], serde_json::json!(frame.tx_hash()));
    assert_eq!(json["nonce"], "0x1");
    assert_eq!(json["frames"].as_array().unwrap().len(), 3);
    assert_eq!(json["frames"][0]["mode"], 3, "the proof frame");
    assert_eq!(json["frames"][2]["target"], serde_json::json!(APP));
    assert_eq!(json["input"], serde_json::json!(frame.as_bytes()));
    assert!(json.get("v").is_none() && json.get("r").is_none() && json.get("s").is_none(), "a frame transaction has no signature");
    let back: alloy_rpc_types_eth::Transaction<OstiaTx> = serde_json::from_value(json).unwrap();
    assert_eq!(back.inner.inner().encoded_2718(), frame.as_bytes().to_vec());
    assert_eq!(back.inner.signer(), SENDER);
}

#[test]
fn the_rpc_shows_a_stock_transaction_as_reth_does() {
    let OstiaTx::Eth(stock) = type_2() else { unreachable!() };
    let ours = alloy_rpc_types_eth::Transaction { inner: Recovered::new_unchecked(OstiaTx::Eth(stock.clone()), OTHER), block_hash: None, block_number: None, block_timestamp: None, transaction_index: None, effective_gas_price: Some(9) };
    let theirs = alloy_rpc_types_eth::Transaction { inner: Recovered::new_unchecked(alloy_consensus::TxEnvelope::from(stock), OTHER), block_hash: None, block_number: None, block_timestamp: None, transaction_index: None, effective_gas_price: Some(9) };
    assert_eq!(serde_json::to_value(&ours).unwrap(), serde_json::to_value(&theirs).unwrap());
}

#[test]
fn the_rpc_shows_a_frame_receipt_by_payer_and_frame_receipts() {
    let payload = ostia_node::FramePayload {
        cumulative_gas_used: 229_000,
        payer: SENDER,
        frame_receipts: vec![
            ostia_node::FrameReceiptItem { status: 1, gas_used: ostia_node::FrameGasUsed { execution: 66_300, state: 0 }, logs: vec![] },
            ostia_node::FrameReceiptItem { status: 2, gas_used: ostia_node::FrameGasUsed { execution: 0, state: 0 }, logs: vec![] },
        ],
    };
    let meta = TransactionMeta { tx_hash: B256::repeat_byte(1), index: 0, block_hash: B256::repeat_byte(2), block_number: 1, base_fee: Some(7), excess_blob_gas: None, timestamp: BLOCK_TIME };
    let rpc = rpc_receipt(OstiaReceipt::Frame(ostia_node::FrameReceipt::new(payload)), 0, meta);
    let json = serde_json::to_value(&rpc).unwrap();
    assert_eq!(json["type"], "0x6");
    assert_eq!(json["payer"], serde_json::json!(SENDER));
    assert_eq!(json["cumulativeGasUsed"], "0x37e88");
    assert_eq!(json["status"], "0x1", "no frame failed");
    assert_eq!(json["frameReceipts"][0]["gasUsed"]["execution"], "0x102fc");
    assert_eq!(json["frameReceipts"][1]["status"], "0x2");
    assert!(rpc.status());
    let back: OstiaRpcReceipt = serde_json::from_value(json).unwrap();
    assert_eq!(back, rpc);
    let _ = Address::ZERO;
}

#[test]
fn the_payload_service_takes_a_subscription_and_builds_no_payload() {
    use ostia_node::node::payload::OstiaPayloadService;
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let (service, handle) = OstiaPayloadService::<OstiaEngineTypes>::new();
        let service = tokio::spawn(service);
        // The node's launch subscribes to the service's events, and stops if it cannot.
        handle.subscribe().await.expect("the service takes a subscription");
        let id = alloy_rpc_types_engine::PayloadId::new([7; 8]);
        assert!(handle.best_payload(id).await.is_none(), "no payload is held");
        drop(handle);
        service.await.expect("the service ends when its handle is dropped");
    });
}

#[test]
fn the_pool_takes_the_stock_types_as_it_always_did() {
    use reth_ethereum_primitives::PooledTransactionVariant;
    // A type 2 transaction: pooled, and back to the consensus form it came from.
    let OstiaTx::Eth(stock) = type_2() else { unreachable!() };
    let pooled_form = PooledTransactionVariant::try_from(stock.clone()).expect("a type 2 transaction has a pooled form");
    let tx = Recovered::new_unchecked(OstiaPooledVariant::Eth(pooled_form), OTHER);
    let pooled = OstiaPooledTransaction::from_pooled(tx.clone());
    assert_eq!(pooled.sender(), OTHER);
    assert_eq!(pooled.clone().into_consensus().into_inner(), OstiaTx::Eth(stock.clone()));
    assert_eq!(pooled.clone().try_into_pooled().unwrap(), tx);
    // The raw bytes of a stock transaction decode as before.
    let raw = alloy_eips::eip2718::Encodable2718::encoded_2718(&OstiaTx::Eth(stock));
    assert!(matches!(OstiaPooledTransaction::decode_raw_transaction(&raw), Ok(OstiaPooledVariant::Eth(_))));
}

#[test]
fn a_frame_transaction_has_a_pooled_form_which_eth_send_raw_transaction_decodes() {
    let frame = frame_tx();
    // What eth_sendRawTransaction does: decode the pooled form from the bytes, recover the sender (a field), make the pool transaction.
    let pooled = OstiaPooledTransaction::recover_raw_transaction(frame.as_bytes()).expect("a frame transaction is a pooled transaction");
    assert_eq!(pooled.sender(), SENDER, "the sender is the field");
    assert_eq!(pooled.ty(), 6);
    assert_eq!(*pooled.hash(), frame.tx_hash(), "the pool's key is the EIP's transaction hash");
    assert_eq!(pooled.encoded_length(), frame.as_bytes().len());
    assert_eq!(pooled.encoded_2718_consensus().as_ref(), frame.as_bytes().as_ref());
    // The cost the pool keeps is the most the transaction may take: max_fee and the frames' value.
    assert_eq!(*pooled.cost(), frame.with_fields(|tx| U256::from_be_bytes(tx.max_fee.to_be_bytes())));
    // Back to the consensus form and to the pooled one.
    let back = pooled.clone().into_consensus();
    assert!(matches!(back.inner(), OstiaTx::Frame(f) if f.tx_hash() == frame.tx_hash()));
    assert_eq!(pooled.clone().try_into_pooled().unwrap().into_inner().encoded_2718(), frame.as_bytes().to_vec());
    assert!(OstiaPooledTransaction::try_from_consensus(Recovered::new_unchecked(OstiaTx::Frame(frame.clone()), SENDER)).is_ok());
    // Trailing bytes and a cut encoding are not a pooled transaction.
    let mut longer = frame.as_bytes().to_vec();
    longer.push(0);
    assert!(OstiaPooledTransaction::decode_raw_transaction(&longer).is_err());
    assert!(OstiaPooledTransaction::decode_raw_transaction(&frame.as_bytes()[..frame.as_bytes().len() - 1]).is_err());
}
