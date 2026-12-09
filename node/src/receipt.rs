// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The receipts of the node: the receipts of types 0 to 4 exactly as reth stores and hashes them, and the type `0x06` receipt as a variant of its own, in the EIP's
//! shape `0x06 || rlp([cumulative_gas_used, payer, [[status, [execution, state], logs], ...]])`: no status and no bloom at the top.
//!
//! The database format (`Compact`) of the enum gives reth's own bytes for a receipt of types 0 to 4. A type `0x06` receipt is marked in the one flags byte by a value
//! that no stock receipt has: the stock layout packs `cumulative_gas_used`'s length in four bits, and it is at most 8, so the length 15 never occurs.

use alloy_consensus::{
    Eip2718EncodableReceipt, Eip658Value, EthereumReceipt, InMemorySize, ReceiptWithBloom, RlpDecodableReceipt, RlpEncodableReceipt, TxReceipt, TxType, Typed2718,
};
use alloy_primitives::{logs_bloom, Address, Bloom, Log};
use alloy_rlp::{BufMut, Decodable, Encodable, RlpDecodable, RlpEncodable};

pub const FRAME_RECEIPT_TYPE: u8 = 0x06;

/// What the frame used, in the two dimensions: `[execution, state]` (`state` is 0 in rule set 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, RlpEncodable, RlpDecodable, serde::Serialize, serde::Deserialize)]
pub struct FrameGasUsed {
    pub execution: u64,
    pub state: u64,
}

/// One frame's receipt: `[status, [execution, state], logs]`.
#[derive(Clone, Debug, PartialEq, Eq, RlpEncodable, RlpDecodable, serde::Serialize, serde::Deserialize)]
pub struct FrameReceiptItem {
    /// 0 failed, 1 succeeded, 2 skipped.
    pub status: u8,
    pub gas_used: FrameGasUsed,
    pub logs: Vec<Log>,
}

/// The consensus payload of a type `0x06` receipt.
#[derive(Clone, Debug, PartialEq, Eq, RlpEncodable, RlpDecodable, serde::Serialize, serde::Deserialize)]
pub struct FramePayload {
    pub cumulative_gas_used: u64,
    pub payer: Address,
    pub frame_receipts: Vec<FrameReceiptItem>,
}

/// A type `0x06` receipt: the payload, and the logs of all frames in frame order (derived once, so `TxReceipt::logs` can hand out a slice).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FrameReceipt {
    payload: FramePayload,
    logs: Vec<Log>,
}

impl FrameReceipt {
    pub fn new(payload: FramePayload) -> Self {
        let logs = payload.frame_receipts.iter().flat_map(|f| f.logs.iter().cloned()).collect();
        Self { payload, logs }
    }

    pub fn payload(&self) -> &FramePayload {
        &self.payload
    }

    pub fn payer(&self) -> Address {
        self.payload.payer
    }

    /// The payload carries no transaction-level status; the RPC's single status is 1 when no frame has status 0.
    pub fn all_succeeded(&self) -> bool {
        self.payload.frame_receipts.iter().all(|f| f.status != 0)
    }

    /// `0x06 || rlp(payload)`.
    pub fn encoded_2718(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(1 + self.payload.length());
        out.push(FRAME_RECEIPT_TYPE);
        self.payload.encode(&mut out);
        out
    }

    /// Reads `0x06 || rlp(payload)`.
    pub fn decode_2718(buf: &mut &[u8]) -> alloy_rlp::Result<Self> {
        let (&ty, rest) = buf.split_first().ok_or(alloy_rlp::Error::InputTooShort)?;
        if ty != FRAME_RECEIPT_TYPE {
            return Err(alloy_rlp::Error::Custom("not a type 0x06 receipt"));
        }
        *buf = rest;
        Ok(Self::new(FramePayload::decode(buf)?))
    }
}

/// The receipt of a transaction of the node: types 0 to 4 as they are, and type `0x06` as a variant of its own.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum OstiaReceipt {
    Eth(EthereumReceipt<TxType>),
    Frame(FrameReceipt),
}

impl Typed2718 for OstiaReceipt {
    fn ty(&self) -> u8 {
        match self {
            Self::Eth(r) => r.ty(),
            Self::Frame(_) => FRAME_RECEIPT_TYPE,
        }
    }
}

impl TxReceipt for OstiaReceipt {
    type Log = Log;

    fn status_or_post_state(&self) -> Eip658Value {
        match self {
            Self::Eth(r) => r.status_or_post_state(),
            Self::Frame(f) => Eip658Value::Eip658(f.all_succeeded()),
        }
    }

    fn status(&self) -> bool {
        match self {
            Self::Eth(r) => r.status(),
            Self::Frame(f) => f.all_succeeded(),
        }
    }

    fn bloom(&self) -> Bloom {
        logs_bloom(self.logs())
    }

    fn cumulative_gas_used(&self) -> u64 {
        match self {
            Self::Eth(r) => r.cumulative_gas_used(),
            Self::Frame(f) => f.payload.cumulative_gas_used,
        }
    }

    fn logs(&self) -> &[Log] {
        match self {
            Self::Eth(r) => r.logs(),
            Self::Frame(f) => &f.logs,
        }
    }
}

impl RlpEncodableReceipt for OstiaReceipt {
    fn rlp_encoded_length_with_bloom(&self, bloom: &Bloom) -> usize {
        match self {
            Self::Eth(r) => r.rlp_encoded_length_with_bloom(bloom),
            Self::Frame(f) => f.payload.length(),
        }
    }

    fn rlp_encode_with_bloom(&self, bloom: &Bloom, out: &mut dyn BufMut) {
        match self {
            Self::Eth(r) => r.rlp_encode_with_bloom(bloom, out),
            Self::Frame(f) => f.payload.encode(out),
        }
    }
}

impl Eip2718EncodableReceipt for OstiaReceipt {
    fn eip2718_encoded_length_with_bloom(&self, bloom: &Bloom) -> usize {
        match self {
            Self::Eth(r) => r.eip2718_encoded_length_with_bloom(bloom),
            Self::Frame(f) => 1 + f.payload.length(),
        }
    }

    /// The bloom the trait hands in is ignored for a type `0x06` receipt: its payload has none.
    fn eip2718_encode_with_bloom(&self, bloom: &Bloom, out: &mut dyn BufMut) {
        match self {
            Self::Eth(r) => r.eip2718_encode_with_bloom(bloom, out),
            Self::Frame(f) => {
                out.put_u8(FRAME_RECEIPT_TYPE);
                f.payload.encode(out);
            }
        }
    }
}

/// The plain (untyped) receipt decoding has no type byte, so it reads the receipts of types 0 to 4 only; a type `0x06` receipt goes through `FrameReceipt::decode_2718`.
impl RlpDecodableReceipt for OstiaReceipt {
    fn rlp_decode_with_bloom(buf: &mut &[u8]) -> alloy_rlp::Result<ReceiptWithBloom<Self>> {
        let ReceiptWithBloom { receipt, logs_bloom } = <EthereumReceipt<TxType> as RlpDecodableReceipt>::rlp_decode_with_bloom(buf)?;
        Ok(ReceiptWithBloom { receipt: Self::Eth(receipt), logs_bloom })
    }
}

impl Encodable for OstiaReceipt {
    fn encode(&self, out: &mut dyn BufMut) {
        match self {
            Self::Eth(r) => r.encode(out),
            Self::Frame(f) => f.payload.encode(out),
        }
    }

    fn length(&self) -> usize {
        match self {
            Self::Eth(r) => r.length(),
            Self::Frame(f) => f.payload.length(),
        }
    }
}

impl Decodable for OstiaReceipt {
    fn decode(buf: &mut &[u8]) -> alloy_rlp::Result<Self> {
        Ok(Self::Eth(EthereumReceipt::<TxType>::decode(buf)?))
    }
}

impl InMemorySize for OstiaReceipt {
    fn size(&self) -> usize {
        match self {
            Self::Eth(r) => r.size(),
            Self::Frame(f) => core::mem::size_of::<Self>() + f.logs.iter().map(|l| l.size()).sum::<usize>() * 2 + f.payload.frame_receipts.len() * 64,
        }
    }
}

/// The flags byte of a type `0x06` receipt: `tx_type_len` 3 (the extended identifier), `success_len` bit as derived, `cumulative_gas_used_len` 15 (never in a stock
/// receipt), no compression.
const FRAME_FLAGS_BASE: u8 = 0b0_1111_0_11;
const SUCCESS_BIT: u8 = 0b100;

fn is_frame_flags(flags: u8) -> bool {
    flags & 0b1_1111_0_11 == FRAME_FLAGS_BASE
}

impl reth_codecs::Compact for OstiaReceipt {
    fn to_compact<B>(&self, buf: &mut B) -> usize
    where
        B: bytes::BufMut + AsMut<[u8]>,
    {
        match self {
            Self::Eth(r) => r.to_compact(buf),
            Self::Frame(f) => {
                let flags = FRAME_FLAGS_BASE | if f.all_succeeded() { SUCCESS_BIT } else { 0 };
                let mut payload = Vec::with_capacity(f.payload.length());
                f.payload.encode(&mut payload);
                buf.put_u8(flags);
                buf.put_u8(FRAME_RECEIPT_TYPE);
                buf.put_slice(&payload);
                2 + payload.len()
            }
        }
    }

    fn from_compact(buf: &[u8], len: usize) -> (Self, &[u8]) {
        if buf.first().is_some_and(|flags| is_frame_flags(*flags)) {
            let end = len.min(buf.len());
            let mut body = &buf[2..end];
            assert_eq!(buf[1], FRAME_RECEIPT_TYPE, "a stored type 0x06 receipt names its type");
            let payload = FramePayload::decode(&mut body).expect("a stored type 0x06 receipt decodes");
            (Self::Frame(FrameReceipt::new(payload)), &buf[end..])
        } else {
            let (receipt, rest) = EthereumReceipt::<TxType>::from_compact(buf, len);
            (Self::Eth(receipt), rest)
        }
    }
}
