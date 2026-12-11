// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The node assembled on its own primitives: reth's types for it (`OstiaNode`), the Engine API's payload with a type `0x06` transaction in it (to the node's block and back,
//! with the transactions' bytes and the block hash unchanged), the engine EVM's transaction iterator, the database's compression of a row, the pooled transaction, and the RPC's
//! shape of a frame transaction and of its receipt.

mod common;

use alloy_consensus::{
    transaction::Recovered, Block, BlockBody, Header, Signed, TxEip1559, TxReceipt, TxType,
};
use alloy_consensus::Typed2718;
use alloy_eips::eip2718::Encodable2718;
use alloy_primitives::{Address, Bytes, Signature, TxKind, B256, U256};
use alloy_rpc_types_engine::ExecutionData;
use common::*;
use ostia_node::{
    node::{
        engine::{OstiaEngineTypes, OstiaEngineValidator},
        pool::{OstiaPooledTransaction, OstiaPooledVariant},
        rpc::{rpc_converter, rpc_receipt, OstiaRpcReceipt, OstiaRpcTxConverter},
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
use reth_rpc_convert::transaction::RpcTxConverter;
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

/// The block as `eth_getBlockByNumber(n, true)` answers it for a block that holds a frame transaction (one that moves a value) and a stock one, made by the node's own types, with
/// what the explorer and the builder must read from it; the block's receipts (`eth_getBlockReceipts`, `eth_getTransactionReceipt`: their logs and gas are given by the test, not executed);
/// and the frame transaction as the pool shows it (`txpool_content`, `eth_getTransactionByHash` while it is pending). `OSTIA_WRITE_FIXTURE=1 cargo test --test node_types` writes the file.
const BLOCK_FIXTURE: &str = include_str!("../../explorer/test/fixtures/frames/node-rpc-block.json");

fn value_frame_tx() -> FrameTransaction {
    let key = key65(1);
    FrameTransaction::from_envelope_bytes(Bytes::from(signed(&key, vec![verify(), call(APP, 100_000).value(5), call(OTHER, 30_000).value(7)], nz(1)))).unwrap()
}

fn rpc_block_fixture() -> serde_json::Value {
    use alloy_consensus::Transaction as ConsensusTx;
    use alloy_rpc_types_eth::BlockTransactions;
    let (frame, stock) = (value_frame_tx(), type_2());
    let block = block_of(vec![OstiaTx::Frame(frame.clone()), stock.clone()]);
    let header = alloy_rpc_types_eth::Header::from_consensus(block.clone_sealed_header().into(), None, Some(U256::from(block.rlp_length())));
    // Each transaction is what the node's own converter makes of it, as `eth_getBlockByNumber(n, true)` does: its gas price is what it pays at the block's base fee.
    let rpc_tx = |tx: OstiaTx, signer: Address, index: u64| {
        let info = alloy_rpc_types_eth::TransactionInfo { block_hash: Some(block.hash()), block_number: Some(1), index: Some(index), base_fee: Some(BASE_FEE), block_timestamp: Some(BLOCK_TIME), ..Default::default() };
        OstiaRpcTxConverter.convert_rpc_tx(tx, signer, info).expect("the node's converter takes its own transaction")
    };
    let txs = vec![rpc_tx(OstiaTx::Frame(frame.clone()), SENDER, 0), rpc_tx(stock.clone(), OTHER, 1)];
    let rpc = alloy_rpc_types_eth::Block::new(header, BlockTransactions::Full(txs)).with_withdrawals(Some(Default::default()));
    let frames = frame.with_fields(|tx| tx.frames().iter().map(|f| (f.mode as u8, f.flags, f.exec_limit, f.state_limit, f.value.to_be_bytes())).collect::<Vec<_>>());
    let value = frames.iter().fold(U256::ZERO, |sum, f| sum + U256::from_be_bytes(f.4));
    // The receipts are what eth_getTransactionReceipt answers: reth's own conversion over the block's receipts, which the test chooses (no execution).
    let log = |address: Address, topic: u8, data: &[u8]| alloy_primitives::Log::new_unchecked(address, vec![B256::repeat_byte(topic)], Bytes::copy_from_slice(data));
    let item = |execution: u64, logs| ostia_node::FrameReceiptItem { status: 1, gas_used: ostia_node::FrameGasUsed { execution, state: 0 }, logs };
    let payload = ostia_node::FramePayload {
        cumulative_gas_used: 91_000,
        payer: SENDER,
        frame_receipts: vec![item(21_000, vec![]), item(40_000, vec![log(APP, 0xa1, b"one")]), item(30_000, vec![log(OTHER, 0xa2, b"two")])],
    };
    let primitive = vec![
        OstiaReceipt::Frame(ostia_node::FrameReceipt::new(payload)),
        OstiaReceipt::Eth(alloy_consensus::EthereumReceipt { tx_type: TxType::Eip1559, success: true, cumulative_gas_used: 112_000, logs: vec![log(OTHER, 0xa3, b"three")] }),
    ];
    let recovered = reth_primitives_traits::RecoveredBlock::new_sealed(block, vec![SENDER, OTHER]);
    let converter = rpc_converter(spec());
    let receipts = [frame.tx_hash(), alloy_primitives::keccak256(stock.encoded_2718())]
        .iter()
        .zip(&primitive)
        .map(|(hash, receipt)| {
            let tx = recovered.find_indexed(*hash).expect("the block holds the transaction");
            let rpc = reth_rpc_eth_types::block::convert_transaction_receipt(&recovered, &primitive, tx, receipt, &converter);
            serde_json::to_value(rpc.expect("the block holds the receipt").expect("the node's converter takes its own receipt")).unwrap()
        })
        .collect::<Vec<_>>();
    // The pool's view of the frame transaction, as reth's txpool_content makes it for each one: no block, no index.
    let pending = reth_rpc_convert::RpcConvert::fill_pending(&converter, OstiaPooledTransaction::recover_raw_transaction(frame.as_bytes()).expect("a frame transaction is a pooled transaction").clone_into_consensus())
        .expect("the node's converter takes its own transaction");
    serde_json::json!({
        "about": "A block as the node's eth_getBlockByNumber(n, true) answers it: a frame transaction (type 0x06) and a stock one. It also holds the block's receipts (eth_getBlockReceipts, eth_getTransactionReceipt; their logs and gas are given by the test, not executed) and the frame transaction as the pool shows it (txpool_content, eth_getTransactionByHash while pending). Made by node/tests/node_types.rs (OSTIA_WRITE_FIXTURE=1 cargo test --test node_types); the explorer's and the builder's tests read the block and expect.",
        "block": serde_json::to_value(&rpc).unwrap(),
        "receipts": receipts,
        "pending": serde_json::to_value(&pending).unwrap(),
        "expect": {
            "hash": frame.tx_hash(),
            "from": SENDER,
            "nonce": ConsensusTx::nonce(&frame),
            "gas": ConsensusTx::gas_limit(&frame),
            "value": value.to_string(),
            "frames": frames.iter().map(|f| serde_json::json!({ "mode": f.0, "flags": f.1, "gasLimit": f.2, "stateGasLimit": f.3 })).collect::<Vec<_>>(),
            "stockHash": alloy_primitives::keccak256(stock.encoded_2718()),
        },
    })
}

#[test]
fn the_block_fixture_of_the_explorer_and_the_builder_is_what_the_nodes_rpc_gives() {
    let made = rpc_block_fixture();
    if std::env::var_os("OSTIA_WRITE_FIXTURE").is_some() {
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/../explorer/test/fixtures/frames/node-rpc-block.json"), serde_json::to_string_pretty(&made).unwrap() + "\n").unwrap();
        return;
    }
    let have: serde_json::Value = serde_json::from_str(BLOCK_FIXTURE).expect("the fixture is JSON");
    assert_eq!(have, made, "explorer/test/fixtures/frames/node-rpc-block.json is not what the node's RPC gives: OSTIA_WRITE_FIXTURE=1 cargo test --test node_types writes it");
    // The numbers a reader has to take: a frame's mode and flags are JSON numbers, its gas limits are quantities.
    let first = &made["block"]["transactions"][0]["frames"][0];
    assert!(first["mode"].is_number() && first["flags"].is_number(), "mode and flags are numbers");
    assert!(first["gasLimit"].is_string() && first["stateGasLimit"].is_string(), "the gas limits are quantities");
    assert!(first.get("executionGas").is_none() && first.get("stateGas").is_none());
    // The frame receipt's logs are numbered across frames (an empty frame takes none), the top level holds all of them in frame order, and the bloom is of them.
    let frame_receipt = &made["receipts"][0];
    let frames = &frame_receipt["frameReceipts"];
    assert_eq!(frames[0]["logs"], serde_json::json!([]));
    assert_eq!(frames[1]["logs"][0]["logIndex"], "0x0");
    assert_eq!(frames[2]["logs"][0]["logIndex"], "0x1");
    let both: Vec<_> = frames[1]["logs"].as_array().unwrap().iter().chain(frames[2]["logs"].as_array().unwrap()).collect();
    assert_eq!(frame_receipt["logs"].as_array().unwrap().iter().collect::<Vec<_>>(), both);
    assert_ne!(frame_receipt["logsBloom"], serde_json::json!(alloy_primitives::Bloom::ZERO), "the bloom is of the logs");
    // A stock receipt goes the same way, and its log is numbered after the frame transaction's.
    assert_eq!(made["receipts"][1]["type"], "0x2");
    assert_eq!(made["receipts"][1]["logs"][0]["logIndex"], "0x2");
    // The pool's view: the sender and the fee fields of a pending transaction, which is in no block.
    let pending = &made["pending"];
    assert_eq!(pending["from"], serde_json::json!(SENDER));
    assert_eq!(pending["gas"], serde_json::json!(U256::from(alloy_consensus::Transaction::gas_limit(&value_frame_tx()))));
    assert_eq!(pending["maxFeePerGas"], serde_json::json!(U256::from(alloy_consensus::Transaction::max_fee_per_gas(&value_frame_tx()))));
    assert!(pending["blockHash"].is_null() && pending["blockNumber"].is_null());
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
