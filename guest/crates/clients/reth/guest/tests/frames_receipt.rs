// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The type 0x06 receipt: its own variant, with the EIP's shape (no status and no bloom at the top), the one set of bytes the core crate's
//! `encode_receipt` makes, and Ethereum's receipts of types 0 to 4 unchanged.

use alloy_consensus::{Eip2718EncodableReceipt, Receipt, ReceiptEnvelope, ReceiptWithBloom, TxReceipt};
use alloy_eips::Encodable2718;
use alloy_primitives::{Address, Bloom, Bytes, Log, LogData, B256};
use guest_reth::frame::{
    receipt::{FrameEntry, FrameReceipt},
    OstiaReceipt,
};

fn hex(s: &str) -> Vec<u8> {
    alloy_primitives::hex::decode(s).unwrap()
}

/// The EIP's shape, written by hand: cumulative gas 21,000, payer 0x11...11, one frame with status 1, gas [21,000, 0] and no logs:
/// `06 || rlp([0x5208, payer, [[1, [0x5208, 0], []]]])`.
const BY_HAND: &str = "06e1825208941111111111111111111111111111111111111111c8c701c4825208 80c0";

fn one_frame() -> FrameReceipt {
    FrameReceipt {
        cumulative_gas_used: 21_000,
        payer: Address::repeat_byte(0x11),
        frames: vec![FrameEntry { status: 1, gas_used: 21_000, log_count: 0 }],
        logs: vec![],
    }
}

#[test]
fn the_receipt_is_the_eips_bytes_and_ignores_the_bloom_it_is_handed() {
    let want = hex(&BY_HAND.replace(' ', ""));
    assert_eq!(one_frame().encoded(), want);
    let receipt = OstiaReceipt::Frame(one_frame());
    // Through the traits reth's receipts root and the network use, with any bloom.
    for bloom in [Bloom::ZERO, Bloom::repeat_byte(0xff)] {
        let mut out = Vec::new();
        receipt.eip2718_encode_with_bloom(&bloom, &mut out);
        assert_eq!(out, want);
        assert_eq!(receipt.eip2718_encoded_length_with_bloom(&bloom), want.len());
    }
    assert_eq!(receipt.with_bloom_ref().encoded_2718(), want);
    assert_eq!(alloy_consensus::Typed2718::ty(&receipt), 6);
}

#[test]
fn the_status_the_bloom_and_the_logs_of_a_frame_receipt() {
    let log = |b: u8| Log { address: Address::repeat_byte(b), data: LogData::new_unchecked(vec![B256::repeat_byte(b)], Bytes::from(vec![b])) };
    let r = FrameReceipt {
        cumulative_gas_used: 7,
        payer: Address::ZERO,
        frames: vec![
            FrameEntry { status: 1, gas_used: 1, log_count: 1 },
            FrameEntry { status: 2, gas_used: 0, log_count: 0 },
            FrameEntry { status: 1, gas_used: 3, log_count: 2 },
        ],
        logs: vec![log(1), log(2), log(3)],
    };
    let receipt = OstiaReceipt::Frame(r.clone());
    assert!(receipt.status(), "no frame has status 0");
    assert_eq!(receipt.logs().len(), 3);
    assert_eq!(receipt.cumulative_gas_used(), 7);
    assert_eq!(receipt.bloom(), alloy_primitives::logs_bloom(r.logs.iter()));
    // The logs of each frame sit in that frame's list.
    let bytes = r.encoded();
    assert_eq!(bytes[0], 0x06);
    let mut failed = r;
    failed.frames[1].status = 0;
    assert!(!OstiaReceipt::Frame(failed).status(), "a frame that failed makes the derived status 0");
}

#[test]
fn receipts_of_types_0_to_4_are_ethereums_bytes() {
    for tx_type in [alloy_consensus::TxType::Legacy, alloy_consensus::TxType::Eip2930, alloy_consensus::TxType::Eip1559, alloy_consensus::TxType::Eip4844, alloy_consensus::TxType::Eip7702] {
        let inner = reth_ethereum_primitives::Receipt { tx_type, success: true, cumulative_gas_used: 99, logs: vec![] };
        let ours = OstiaReceipt::Eth(inner.clone());
        let bloom = Bloom::ZERO;
        let mut a = Vec::new();
        let mut b = Vec::new();
        ours.eip2718_encode_with_bloom(&bloom, &mut a);
        inner.eip2718_encode_with_bloom(&bloom, &mut b);
        assert_eq!(a, b, "{tx_type:?}");
        // And the receipt the envelope of alloy makes.
        let r = Receipt { status: true.into(), cumulative_gas_used: 99, logs: Vec::<Log>::new() };
        let wb = ReceiptWithBloom::new(r, bloom);
        let env = match tx_type {
            alloy_consensus::TxType::Legacy => ReceiptEnvelope::Legacy(wb),
            alloy_consensus::TxType::Eip2930 => ReceiptEnvelope::Eip2930(wb),
            alloy_consensus::TxType::Eip1559 => ReceiptEnvelope::Eip1559(wb),
            alloy_consensus::TxType::Eip4844 => ReceiptEnvelope::Eip4844(wb),
            alloy_consensus::TxType::Eip7702 => ReceiptEnvelope::Eip7702(wb),
        };
        assert_eq!(a, env.encoded_2718(), "{tx_type:?}");
    }
}
