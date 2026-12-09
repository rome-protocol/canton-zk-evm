// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The node's primitives: the transaction envelope (the five Ethereum types and type `0x06`), its blocks and its receipts.
//!
//! The database format (`Compact`) of the envelope and of the type is reth's own, byte for byte, for types 0 to 4. A type `0x06` transaction uses the extended
//! identifier of the type (3, then the byte 6) and a flag bit that no stock row has (bit 4 of the first byte; the stock layout uses bits 0 to 3), followed by the
//! EIP-2718 bytes.

use alloy_consensus::{
    crypto::RecoveryError,
    transaction::{SignerRecoverable, TxHashRef},
    EthereumTxEnvelope, InMemorySize, TransactionEnvelope, TxEip4844, TxType, Typed2718,
};
use alloy_eips::eip2718::Decodable2718;
use alloy_eips::eip2718::Encodable2718;
use alloy_primitives::{Address, B256};
use reth_primitives_traits::NodePrimitives;

use crate::frame_tx::FrameTransaction;
pub use crate::receipt::OstiaReceipt;

/// The transaction envelope of the node.
#[derive(Clone, Debug, TransactionEnvelope)]
#[envelope(tx_type_name = OstiaTxType)]
pub enum OstiaTx {
    #[envelope(flatten)]
    Eth(EthereumTxEnvelope<TxEip4844>),
    #[envelope(ty = 6)]
    Frame(FrameTransaction),
}

pub type OstiaBlock = alloy_consensus::Block<OstiaTx>;
pub type OstiaBlockBody = alloy_consensus::BlockBody<OstiaTx>;

/// The node's primitives.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OstiaPrimitives;

impl NodePrimitives for OstiaPrimitives {
    type Block = OstiaBlock;
    type BlockHeader = alloy_consensus::Header;
    type BlockBody = OstiaBlockBody;
    type SignedTx = OstiaTx;
    type Receipt = OstiaReceipt;
}

impl InMemorySize for OstiaTx {
    fn size(&self) -> usize {
        match self {
            Self::Eth(t) => t.size(),
            Self::Frame(f) => f.size(),
        }
    }
}

impl TxHashRef for OstiaTx {
    fn tx_hash(&self) -> &B256 {
        match self {
            Self::Eth(t) => t.tx_hash(),
            Self::Frame(f) => TxHashRef::tx_hash(f),
        }
    }
}

impl SignerRecoverable for OstiaTx {
    fn recover_signer(&self) -> Result<Address, RecoveryError> {
        match self {
            Self::Eth(t) => t.recover_signer(),
            Self::Frame(f) => f.recover_signer(),
        }
    }

    fn recover_signer_unchecked(&self) -> Result<Address, RecoveryError> {
        match self {
            Self::Eth(t) => t.recover_signer_unchecked(),
            Self::Frame(f) => f.recover_signer_unchecked(),
        }
    }
}

impl InMemorySize for OstiaTxType {
    fn size(&self) -> usize {
        core::mem::size_of::<Self>()
    }
}

/// The stock layout of the type: an identifier of 2 bits for types 0 to 2, and 3 with the type in the next byte for any other.
impl reth_codecs::Compact for OstiaTxType {
    fn to_compact<B>(&self, buf: &mut B) -> usize
    where
        B: bytes::BufMut + AsMut<[u8]>,
    {
        match self.ty() {
            0 => 0,
            1 => 1,
            2 => 2,
            other => {
                buf.put_u8(other);
                3
            }
        }
    }

    fn from_compact(mut buf: &[u8], identifier: usize) -> (Self, &[u8]) {
        use bytes::Buf;
        let ty = match identifier {
            0 | 1 | 2 => identifier as u8,
            3 => buf.get_u8(),
            other => panic!("Unknown identifier for the transaction type: {other}"),
        };
        (Self::try_from(ty).expect("a stored transaction type"), buf)
    }
}

/// Bit 4 of the first byte of a row: set for a type `0x06` transaction and never for a stock one (whose flags use bits 0 to 3).
const FRAME_ROW_FLAG: u8 = 0b1_0000;
/// The extended identifier in the flags' two type bits (bits 1 and 2).
const EXTENDED_TYPE_BITS: u8 = 0b110;

impl reth_codecs::Compact for OstiaTx {
    fn to_compact<B>(&self, buf: &mut B) -> usize
    where
        B: bytes::BufMut + AsMut<[u8]>,
    {
        match self {
            Self::Eth(t) => t.to_compact(buf),
            Self::Frame(f) => {
                buf.put_u8(FRAME_ROW_FLAG | EXTENDED_TYPE_BITS);
                buf.put_u8(6);
                buf.put_slice(f.as_bytes());
                2 + f.as_bytes().len()
            }
        }
    }

    fn from_compact(buf: &[u8], len: usize) -> (Self, &[u8]) {
        if buf.first().is_some_and(|flags| flags & FRAME_ROW_FLAG != 0) {
            let end = len.min(buf.len());
            assert_eq!(buf[1], 6, "a stored type 0x06 transaction names its type");
            let tx = FrameTransaction::decode_2718_exact(&buf[2..end]).expect("a stored type 0x06 transaction decodes");
            (Self::Frame(tx), &buf[end..])
        } else {
            let (tx, rest) = EthereumTxEnvelope::<TxEip4844>::from_compact(buf, len);
            (Self::Eth(tx), rest)
        }
    }
}

/// The stock transaction type of a type 0 to 4 transaction.
pub fn eth_tx_type(ty: u8) -> Option<TxType> {
    TxType::try_from(ty).ok()
}

/// The transaction's own EIP-2718 bytes, as the block's transaction trie holds them.
pub fn encoded_2718(tx: &OstiaTx) -> Vec<u8> {
    tx.encoded_2718()
}

// The same (de)compression reth gives the stock transaction and receipt: the `Compact` row, as it is.
reth_codecs::impl_compression_for_compact!(OstiaTx, OstiaReceipt);
