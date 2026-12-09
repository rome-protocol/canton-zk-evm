// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The node's primitives: the database format (`Compact`) of the transaction envelope, of the type and of the receipt is reth's own for types 0 to 4, byte for byte,
//! and a type `0x06` row is told apart from every stock row. The EIP's transaction-hash vectors through the node's own transaction type.

use alloy_consensus::{
    EthereumReceipt, EthereumTxEnvelope, Signed, TxEip1559, TxEip2930, TxEip4844, TxEip7702, TxLegacy, TxType,
};
use alloy_eips::{
    eip2718::{Decodable2718, Encodable2718},
    eip2930::{AccessList, AccessListItem},
    eip7702::{Authorization, SignedAuthorization},
};
use alloy_primitives::{Address, Bytes, Log, LogData, Signature, TxKind, B256, U256};
use ostia_node::{FrameGasUsed, FramePayload, FrameReceipt, FrameReceiptItem, FrameTransaction, OstiaReceipt, OstiaTx, OstiaTxType};
use reth_codecs::Compact;

const HASH_VECTORS: &str = include_str!("../../guest/frames/vectors/eip8141-transaction-hash-vectors.json");

fn unhex(s: &str) -> Vec<u8> {
    let s = s.strip_prefix("0x").unwrap_or(s);
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

fn sig() -> Signature {
    Signature::new(U256::from(0x1234_5678u64), U256::from(0x9abc_def0u64), true)
}

fn access_list() -> AccessList {
    AccessList(vec![AccessListItem { address: Address::repeat_byte(7), storage_keys: vec![B256::repeat_byte(9)] }])
}

/// One stock transaction of each type 0 to 4, each with calldata of a short and of a long form (the long form takes the stock encoding's compressed path).
fn stock_txs() -> Vec<EthereumTxEnvelope<TxEip4844>> {
    let mut all = Vec::new();
    for input in [Bytes::from(vec![1u8, 2, 3]), Bytes::from((0..200u32).map(|i| (i % 251) as u8).collect::<Vec<_>>())] {
        all.push(EthereumTxEnvelope::Legacy(Signed::new_unhashed(
            TxLegacy { chain_id: Some(770_101), nonce: 5, gas_price: 7, gas_limit: 90_000, to: TxKind::Call(Address::repeat_byte(1)), value: U256::from(3), input: input.clone() },
            sig(),
        )));
        all.push(EthereumTxEnvelope::Eip2930(Signed::new_unhashed(
            TxEip2930 { chain_id: 770_101, nonce: 6, gas_price: 7, gas_limit: 90_000, to: TxKind::Create, value: U256::ZERO, access_list: access_list(), input: input.clone() },
            sig(),
        )));
        all.push(EthereumTxEnvelope::Eip1559(Signed::new_unhashed(
            TxEip1559 { chain_id: 770_101, nonce: 7, gas_limit: 90_000, max_fee_per_gas: 100, max_priority_fee_per_gas: 2, to: TxKind::Call(Address::repeat_byte(2)), value: U256::from(1), access_list: access_list(), input: input.clone() },
            sig(),
        )));
        all.push(EthereumTxEnvelope::Eip4844(Signed::new_unhashed(
            TxEip4844 { chain_id: 770_101, nonce: 8, gas_limit: 90_000, max_fee_per_gas: 100, max_priority_fee_per_gas: 2, to: Address::repeat_byte(3), value: U256::from(1), access_list: access_list(), blob_versioned_hashes: vec![B256::repeat_byte(0x01)], max_fee_per_blob_gas: 9, input: input.clone() },
            sig(),
        )));
        all.push(EthereumTxEnvelope::Eip7702(Signed::new_unhashed(
            TxEip7702 {
                chain_id: 770_101,
                nonce: 9,
                gas_limit: 90_000,
                max_fee_per_gas: 100,
                max_priority_fee_per_gas: 2,
                to: Address::repeat_byte(4),
                value: U256::ZERO,
                access_list: access_list(),
                authorization_list: vec![SignedAuthorization::new_unchecked(Authorization { chain_id: U256::from(770_101), address: Address::repeat_byte(5), nonce: 1 }, 1, U256::from(11), U256::from(12))],
                input,
            },
            sig(),
        )));
    }
    all
}

fn log(n: u8) -> Log {
    Log { address: Address::repeat_byte(n), data: LogData::new_unchecked(vec![B256::repeat_byte(n)], Bytes::from(vec![n; 40])) }
}

/// One stock receipt of each type 0 to 4, with no logs, with one log and with several, and with the cumulative gas of each byte length 0 to 8.
fn stock_receipts() -> Vec<EthereumReceipt<TxType>> {
    let mut all = Vec::new();
    for tx_type in [TxType::Legacy, TxType::Eip2930, TxType::Eip1559, TxType::Eip4844, TxType::Eip7702] {
        for success in [true, false] {
            for cumulative_gas_used in [0u64, 1, 0xff, 0x1_0000, 21_000, 0xff_ffff_ffff, u64::MAX] {
                for logs in [vec![], vec![log(1)], vec![log(1), log(2), log(3)]] {
                    all.push(EthereumReceipt { tx_type, success, cumulative_gas_used, logs });
                }
            }
        }
    }
    all
}

fn frame_payload(statuses: &[u8]) -> FramePayload {
    FramePayload {
        cumulative_gas_used: 229_000,
        payer: Address::repeat_byte(0x11),
        frame_receipts: statuses
            .iter()
            .enumerate()
            .map(|(i, status)| FrameReceiptItem { status: *status, gas_used: FrameGasUsed { execution: 1000 * (i as u64 + 1), state: 0 }, logs: if *status == 1 { vec![log(i as u8 + 1)] } else { vec![] } })
            .collect(),
    }
}

fn compact<T: Compact>(v: &T) -> Vec<u8> {
    let mut buf = Vec::new();
    v.to_compact(&mut buf);
    buf
}

#[test]
fn a_stock_transaction_row_is_read_and_written_back_byte_for_byte() {
    for tx in stock_txs() {
        let stock = compact(&tx);
        assert_eq!(stock[0] & 0b1_0000, 0, "a stock row never sets the bit that marks a type 0x06 row");
        let (ours, _) = OstiaTx::from_compact(&stock, stock.len());
        assert_eq!(ours, OstiaTx::Eth(tx.clone()));
        assert_eq!(compact(&ours), stock, "type {}", tx.ty());
    }
}

use alloy_consensus::Typed2718;

#[test]
fn a_stock_receipt_row_is_read_and_written_back_byte_for_byte() {
    let receipts = stock_receipts();
    assert!(receipts.len() >= 200);
    for r in receipts {
        let stock = compact(&r);
        let (ours, _) = OstiaReceipt::from_compact(&stock, stock.len());
        assert_eq!(ours, OstiaReceipt::Eth(r.clone()));
        assert_eq!(compact(&ours), stock, "{r:?}");
    }
}

#[test]
fn no_stock_receipt_has_the_flags_of_a_type_0x06_row() {
    // The flags byte packs cumulative_gas_used's byte length in four bits; it is at most 8, so 15 never occurs.
    for r in stock_receipts() {
        let flags = compact(&r)[0];
        assert_ne!((flags >> 3) & 0xf, 0xf, "{r:?}");
    }
}

#[test]
fn a_type_0x06_receipt_row_round_trips_and_is_marked() {
    for statuses in [&[1u8][..], &[1, 1, 1], &[1, 0], &[0, 2, 2], &[2]] {
        let receipt = OstiaReceipt::Frame(FrameReceipt::new(frame_payload(statuses)));
        let row = compact(&receipt);
        assert_eq!((row[0] >> 3) & 0xf, 0xf);
        assert_eq!(row[0] & 0b11, 0b11, "the extended identifier");
        assert_eq!(row[1], 6);
        let (back, rest) = OstiaReceipt::from_compact(&row, row.len());
        assert!(rest.is_empty());
        assert_eq!(back, receipt);
        assert_eq!(compact(&back), row);
    }
}

#[test]
fn a_type_0x06_receipt_row_followed_by_other_bytes_leaves_them() {
    let receipt = OstiaReceipt::Frame(FrameReceipt::new(frame_payload(&[1, 1])));
    let mut row = compact(&receipt);
    let n = row.len();
    row.extend_from_slice(&[0xde, 0xad]);
    let (back, rest) = OstiaReceipt::from_compact(&row, n);
    assert_eq!(back, receipt);
    assert_eq!(rest, [0xde, 0xad]);
}

#[test]
fn the_type_compact_is_the_stock_one_for_types_0_to_4_and_the_extended_identifier_for_6() {
    for (tx_type, ty) in [(TxType::Legacy, 0u8), (TxType::Eip2930, 1), (TxType::Eip1559, 2), (TxType::Eip4844, 3), (TxType::Eip7702, 4)] {
        let ours = OstiaTxType::try_from(ty).unwrap();
        let (mut a, mut b) = (Vec::new(), Vec::new());
        assert_eq!(ours.to_compact(&mut a), tx_type.to_compact(&mut b), "type {ty}");
        assert_eq!(a, b, "type {ty}");
        let (back, rest) = OstiaTxType::from_compact(&a, ours.to_compact(&mut Vec::new()));
        assert!(rest.is_empty());
        assert_eq!(back, ours);
    }
    let frame = OstiaTxType::try_from(6u8).unwrap();
    let mut buf = Vec::new();
    assert_eq!(frame.to_compact(&mut buf), 3);
    assert_eq!(buf, [6]);
    assert_eq!(OstiaTxType::from_compact(&buf, 3).0, frame);
}

fn hash_vectors() -> Vec<serde_json::Value> {
    serde_json::from_str::<serde_json::Value>(HASH_VECTORS).unwrap().as_array().unwrap().clone()
}

#[test]
fn the_eips_hash_vectors_through_the_nodes_transaction_type() {
    for v in hash_vectors() {
        let raw = unhex(v["rawTransaction"].as_str().unwrap());
        let tx = FrameTransaction::from_envelope_bytes(Bytes::from(raw.clone())).unwrap();
        assert_eq!(tx.sig_hash(), B256::from_slice(&unhex(v["sigHash"].as_str().unwrap())), "{} sigHash", v["name"]);
        assert_eq!(tx.tx_hash(), B256::from_slice(&unhex(v["txHash"].as_str().unwrap())), "{} txHash", v["name"]);
        assert_eq!(tx.encoded_2718(), raw, "{} re-encodes to the received bytes", v["name"]);
        assert_eq!(tx.trie_hash(), tx.tx_hash());
        let by_2718 = FrameTransaction::decode_2718_exact(&raw).unwrap();
        assert_eq!(by_2718, tx);
        let envelope = OstiaTx::decode_2718_exact(&raw).unwrap();
        assert_eq!(envelope, OstiaTx::Frame(tx.clone()));
        assert_eq!(envelope.ty(), 6);
    }
}

#[test]
fn a_type_0x06_transaction_row_round_trips_and_is_marked() {
    for v in hash_vectors() {
        let raw = unhex(v["rawTransaction"].as_str().unwrap());
        let tx = OstiaTx::decode_2718_exact(&raw).unwrap();
        let row = compact(&tx);
        assert_eq!(row[0] & 0b1_0000, 0b1_0000);
        assert_eq!((row[0] >> 1) & 0b11, 0b11, "the extended identifier");
        assert_eq!(row[1], 6);
        let (back, rest) = OstiaTx::from_compact(&row, row.len());
        assert!(rest.is_empty());
        assert_eq!(back, tx);
    }
}

#[test]
fn a_frame_transaction_with_a_byte_more_or_less_is_not_a_transaction() {
    let raw = unhex(hash_vectors()[0]["rawTransaction"].as_str().unwrap());
    let mut longer = raw.clone();
    longer.push(0);
    assert!(FrameTransaction::decode_2718_exact(&longer).is_err());
    assert!(FrameTransaction::decode_2718_exact(&raw[..raw.len() - 1]).is_err());
    assert!(FrameTransaction::decode_2718_exact(&[0x07, 0xc0]).is_err());
}

#[test]
fn the_receipt_payload_is_the_eips_shape_and_a_stock_receipt_is_alloys() {
    // 5.7: the 35 bytes written by hand from the EIP's shape.
    let payload = FramePayload { cumulative_gas_used: 21_000, payer: Address::repeat_byte(0x11), frame_receipts: vec![FrameReceiptItem { status: 1, gas_used: FrameGasUsed { execution: 21_000, state: 0 }, logs: vec![] }] };
    let r = FrameReceipt::new(payload);
    let want = unhex(&format!("06e1825208{}{}c8c701c482520880c0", "94", "11".repeat(20)));
    assert_eq!(r.encoded_2718(), want);
    let ours = OstiaReceipt::Frame(r);
    let mut via_trait = Vec::new();
    use alloy_consensus::{Eip2718EncodableReceipt, TxReceipt};
    ours.eip2718_encode_with_bloom(&alloy_primitives::Bloom::repeat_byte(0xff), &mut via_trait);
    assert_eq!(via_trait, want, "the bloom the trait hands in is ignored");
    assert!(ours.status());
    let stock = EthereumReceipt { tx_type: TxType::Eip1559, success: true, cumulative_gas_used: 21_000, logs: vec![log(1)] };
    let (mut a, mut b) = (Vec::new(), Vec::new());
    OstiaReceipt::Eth(stock.clone()).eip2718_encode_with_bloom(&stock.bloom(), &mut a);
    stock.eip2718_encode_with_bloom(&stock.bloom(), &mut b);
    assert_eq!(a, b);
}
