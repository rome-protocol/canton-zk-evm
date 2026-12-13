// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The type `0x06` transaction as the node holds it: the EIP-2718 bytes exactly as received, with the sender (a field, no signature),
//! the two hashes and the few values the node's traits read. Every rule that decides what the transaction means is `ostia-frames`'s;
//! this file only keeps the bytes and answers the traits reth and alloy ask of a transaction.

use alloy_consensus::{
    crypto::RecoveryError,
    transaction::{SignerRecoverable, TxHashRef},
    InMemorySize, Transaction, Typed2718,
};
use alloy_eips::{
    eip2718::{Decodable2718, Eip2718Error, Eip2718Result, Encodable2718},
    eip2930::AccessList,
    eip7702::SignedAuthorization,
};
use alloy_primitives::{Address, Bytes, Keccak256, TxKind, B256, U256};
use alloy_rlp::{BufMut, Header};
use ostia_frames::{Anchors, FRAME_TX_TYPE};
use serde::Serialize as _;

/// Keccak-256 of the concatenation of the parts: the one function the core crate takes from its engine.
pub fn keccak_parts(parts: &[&[u8]]) -> [u8; 32] {
    let mut hasher = Keccak256::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().0
}

/// Why a byte string is not a type `0x06` transaction the node can hold.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum FrameTxError {
    #[error("not a frame transaction: {0:?}")]
    Decode(ostia_frames::Error),
    #[error("the transaction's hashes cannot be made: {0:?}")]
    Hash(ostia_frames::Error),
}

/// A frame transaction: `0x06 || rlp(payload)` as received, which decoded canonically, and what is derived from it once.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FrameTransaction {
    bytes: Bytes,
    sender: Address,
    nonce: u64,
    chain_id: Option<u64>,
    /// `compute_sig_hash`: what a proof frame's `0` message stands for, and `TXPARAM(0x08)`.
    sig_hash: B256,
    /// `compute_tx_hash`: the transaction's identity in receipts and the RPC.
    tx_hash: B256,
    /// The block gas the transaction reserves: `Anchors::execution_reservation`. If the anchors cannot be made, the sum of the limits.
    reservation: u64,
    max_fee: U256,
    max_priority_fee_per_gas: U256,
    value: U256,
}

impl FrameTransaction {
    /// Reads `0x06 || rlp(payload)`. The encoding must be canonical, with no trailing byte; the static rules are not applied here (the engines apply them
    /// before executing), but the two hashes must be computable, which they are for every well-formed encoding except one with a non-empty `nonce_keys`.
    pub fn from_envelope_bytes(bytes: Bytes) -> Result<Self, FrameTxError> {
        let tx = ostia_frames::decode(&bytes).map_err(FrameTxError::Decode)?;
        let sig_hash = ostia_frames::sig_hash(&tx, keccak_parts).map_err(FrameTxError::Hash)?;
        let tx_hash = ostia_frames::tx_hash(&tx, keccak_parts).map_err(FrameTxError::Hash)?;
        let reservation = reservation_of(&tx);
        let mut value = U256::ZERO;
        for frame in tx.frames() {
            value = value.saturating_add(U256::from_be_bytes(frame.value.to_be_bytes()));
        }
        Ok(Self {
            sender: Address::from(tx.sender),
            nonce: tx.nonce,
            chain_id: tx.chain_id.to_u64(),
            sig_hash: B256::from(sig_hash),
            tx_hash: B256::from(tx_hash),
            reservation,
            max_fee: U256::from_be_bytes(tx.max_fee.to_be_bytes()),
            max_priority_fee_per_gas: U256::from_be_bytes(tx.max_priority_fee_per_gas.to_be_bytes()),
            value,
            bytes,
        })
    }

    /// The transaction's `max_fee`, a total in wei.
    pub fn max_fee(&self) -> U256 {
        self.max_fee
    }

    /// The transaction's `max_priority_fee_per_gas`.
    pub fn max_priority_fee(&self) -> U256 {
        self.max_priority_fee_per_gas
    }

    /// The most the transaction may take: its `max_fee` (a total) and the frames' value.
    pub fn max_cost(&self) -> U256 {
        self.max_fee.saturating_add(self.value)
    }

    /// The EIP-2718 bytes: the type byte and the payload.
    pub fn as_bytes(&self) -> &Bytes {
        &self.bytes
    }

    pub fn sender(&self) -> Address {
        self.sender
    }

    /// `compute_sig_hash(tx)`.
    pub fn sig_hash(&self) -> B256 {
        self.sig_hash
    }

    /// `compute_tx_hash(tx)`.
    pub fn tx_hash(&self) -> B256 {
        self.tx_hash
    }

    /// The transaction's own fields (a view over the bytes). The bytes were decoded when the value was made, so this does not fail.
    pub fn with_fields<R>(&self, f: impl FnOnce(&ostia_frames::FrameTx<'_>) -> R) -> R {
        let tx = ostia_frames::decode(&self.bytes).expect("the bytes decoded when the transaction was made");
        f(&tx)
    }

    /// The gas anchors of the transaction, or the rule that refuses it.
    pub fn anchors(&self, rules: &ostia_frames::Rules) -> Result<Anchors, ostia_frames::Error> {
        self.with_fields(|tx| ostia_frames::static_checks(tx, rules))
    }
}

/// `max(intrinsic + the frames' limits, calldata floor)` when the anchors can be made, else the sum of the limits saturated.
fn reservation_of(tx: &ostia_frames::FrameTx<'_>) -> u64 {
    // The anchors do not read the rules' values; the rules argument is the interface's.
    let rules = ostia_frames::Rules { entry: ostia_frames::RuleEntry { rev: 1, time: 0, gas: [None; ostia_frames::VERIFIERS.len()] }, mldsa: ostia_mldsa::Settings { time: 0, base44: 0, base65: 0, per_word: 0, l87: None } };
    match ostia_frames::anchors(tx, &rules) {
        Ok(a) => a.execution_reservation,
        Err(_) => tx.frames().iter().fold(0u64, |sum, f| sum.saturating_add(f.exec_limit)),
    }
}

impl From<FrameTransaction> for Bytes {
    fn from(tx: FrameTransaction) -> Bytes {
        tx.bytes
    }
}

impl TryFrom<Bytes> for FrameTransaction {
    type Error = FrameTxError;

    fn try_from(bytes: Bytes) -> Result<Self, Self::Error> {
        Self::from_envelope_bytes(bytes)
    }
}

/// One frame as the RPC shows it.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct RpcFrame<'a> {
    mode: u8,
    flags: u8,
    target: Option<Address>,
    #[serde(with = "alloy_serde::quantity")]
    gas_limit: u64,
    #[serde(with = "alloy_serde::quantity")]
    state_gas_limit: u64,
    value: U256,
    data: &'a Bytes,
}

/// The transaction as the RPC shows it (no `v`, `r` or `s`: a frame transaction has no signature): its fields, and `input`, the EIP-2718 bytes, from which it is
/// read back. `from` is added by the RPC's own wrapper, and `type` by the envelope.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct RpcFields<'a> {
    hash: B256,
    #[serde(with = "alloy_serde::quantity")]
    nonce: u64,
    #[serde(with = "alloy_serde::quantity")]
    gas: u64,
    max_fee_per_gas: U256,
    max_priority_fee_per_gas: U256,
    max_fee: U256,
    sender: Address,
    frames: Vec<RpcFrame<'a>>,
    input: &'a Bytes,
}

impl serde::Serialize for FrameTransaction {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let datas: Vec<Bytes> = self.with_fields(|tx| tx.frames().iter().map(|f| Bytes::copy_from_slice(f.data)).collect());
        let frames = self.with_fields(|tx| {
            tx.frames()
                .iter()
                .zip(&datas)
                .map(|(f, data)| RpcFrame {
                    mode: f.mode as u8,
                    flags: f.flags,
                    target: f.target.map(Address::from),
                    gas_limit: f.exec_limit,
                    state_gas_limit: f.state_limit,
                    value: U256::from_be_bytes(f.value.to_be_bytes()),
                    data,
                })
                .collect()
        });
        RpcFields {
            hash: self.tx_hash,
            nonce: self.nonce,
            gas: self.reservation,
            max_fee_per_gas: U256::from(Transaction::max_fee_per_gas(self)),
            max_priority_fee_per_gas: self.max_priority_fee_per_gas,
            max_fee: self.max_fee,
            sender: self.sender,
            frames,
            input: &self.bytes,
        }
        .serialize(s)
    }
}

/// Only `input` is read: the other fields are what the bytes say.
impl<'de> serde::Deserialize<'de> for FrameTransaction {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        struct Input {
            input: Bytes,
        }
        let Input { input } = Input::deserialize(d)?;
        Self::from_envelope_bytes(input).map_err(serde::de::Error::custom)
    }
}

impl Typed2718 for FrameTransaction {
    fn ty(&self) -> u8 {
        FRAME_TX_TYPE
    }
}

impl Transaction for FrameTransaction {
    fn chain_id(&self) -> Option<u64> {
        self.chain_id
    }

    fn nonce(&self) -> u64 {
        self.nonce
    }

    /// What the block must have room for (`execution_reservation`), which is what a block's gas check compares.
    fn gas_limit(&self) -> u64 {
        self.reservation
    }

    fn gas_price(&self) -> Option<u128> {
        None
    }

    /// The most per gas the sender pays: `max_fee` is a total, so its share of the reservation.
    fn max_fee_per_gas(&self) -> u128 {
        let per_gas = self.max_fee / U256::from(self.reservation.max(1));
        u128::try_from(per_gas).unwrap_or(u128::MAX)
    }

    fn max_priority_fee_per_gas(&self) -> Option<u128> {
        Some(u128::try_from(self.max_priority_fee_per_gas).unwrap_or(u128::MAX))
    }

    fn max_fee_per_blob_gas(&self) -> Option<u128> {
        None
    }

    fn priority_fee_or_price(&self) -> u128 {
        u128::try_from(self.max_priority_fee_per_gas).unwrap_or(u128::MAX)
    }

    fn effective_gas_price(&self, base_fee: Option<u64>) -> u128 {
        let tip = self.priority_fee_or_price();
        let cap = self.max_fee_per_gas();
        match base_fee {
            None => cap,
            Some(base) => cap.min(u128::from(base).saturating_add(tip)),
        }
    }

    fn is_dynamic_fee(&self) -> bool {
        true
    }

    fn kind(&self) -> TxKind {
        TxKind::Call(self.sender)
    }

    fn is_create(&self) -> bool {
        false
    }

    /// The sum of the frames' values.
    fn value(&self) -> U256 {
        self.value
    }

    fn input(&self) -> &Bytes {
        static EMPTY: Bytes = Bytes::new();
        &EMPTY
    }

    fn access_list(&self) -> Option<&AccessList> {
        None
    }

    fn blob_versioned_hashes(&self) -> Option<&[B256]> {
        None
    }

    fn authorization_list(&self) -> Option<&[SignedAuthorization]> {
        None
    }
}

impl Encodable2718 for FrameTransaction {
    fn type_flag(&self) -> Option<u8> {
        Some(FRAME_TX_TYPE)
    }

    fn encode_2718_len(&self) -> usize {
        self.bytes.len()
    }

    fn encode_2718(&self, out: &mut dyn BufMut) {
        out.put_slice(&self.bytes);
    }

    /// The transaction's hash is the EIP's, not the keccak of the bytes.
    fn trie_hash(&self) -> B256 {
        self.tx_hash
    }
}

impl Decodable2718 for FrameTransaction {
    fn typed_decode(ty: u8, buf: &mut &[u8]) -> Eip2718Result<Self> {
        if ty != FRAME_TX_TYPE {
            return Err(Eip2718Error::UnexpectedType(ty));
        }
        // The payload is one RLP list: take exactly it, so that the core crate sees no trailing byte.
        let mut peek = *buf;
        let header = Header::decode(&mut peek)?;
        if !header.list {
            return Err(alloy_rlp::Error::UnexpectedString.into());
        }
        let total = (buf.len() - peek.len()) + header.payload_length;
        if buf.len() < total {
            return Err(alloy_rlp::Error::InputTooShort.into());
        }
        let mut bytes = Vec::with_capacity(1 + total);
        bytes.push(FRAME_TX_TYPE);
        bytes.extend_from_slice(&buf[..total]);
        let tx = Self::from_envelope_bytes(Bytes::from(bytes)).map_err(|_| alloy_rlp::Error::Custom("a frame transaction the rules cannot read"))?;
        *buf = &buf[total..];
        Ok(tx)
    }

    fn fallback_decode(_buf: &mut &[u8]) -> Eip2718Result<Self> {
        Err(Eip2718Error::UnexpectedType(0))
    }
}

impl InMemorySize for FrameTransaction {
    fn size(&self) -> usize {
        core::mem::size_of::<Self>() + self.bytes.len()
    }
}

impl TxHashRef for FrameTransaction {
    fn tx_hash(&self) -> &B256 {
        &self.tx_hash
    }
}

impl SignerRecoverable for FrameTransaction {
    /// A frame transaction has no signature: the sender is a field.
    fn recover_signer(&self) -> Result<Address, RecoveryError> {
        Ok(self.sender)
    }

    fn recover_signer_unchecked(&self) -> Result<Address, RecoveryError> {
        Ok(self.sender)
    }
}
