//! The guest's transaction type: Ethereum's own, plus the frame transaction (type `0x06`).
//!
//! canton-zk-evm change (new file). `OstiaTx` is the transaction of a block the guest validates. A
//! transaction of types 0 to 4 is Ethereum's `TransactionSigned` and keeps its signature and its key; a
//! frame transaction has no signature and names its sender in a field. The RLP of a block of types 0 to 4
//! is the same bytes as with Ethereum's own transaction type.

use alloy_consensus::{
    crypto::RecoveryError,
    transaction::{SignerRecoverable, TxHashRef},
    InMemorySize, Transaction, Typed2718,
};
use alloy_eips::{
    eip2718::{Decodable2718, Eip2718Error, Eip2718Result, Encodable2718, IsTyped2718},
    eip2930::AccessList,
    eip7702::SignedAuthorization,
};
use alloy_evm::{FromRecoveredTx, FromTxWithEncoded};
use alloy_primitives::{keccak256, Address, Bytes, ChainId, TxKind, B256, U256};
use revm::context::TxEnv;
use alloy_rlp::{BufMut, Decodable, Encodable};
use ostia_frames::{decode, tx_hash, Error as RuleError, FRAME_TX_TYPE};
use reth_ethereum_primitives::TransactionSigned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The keccak the core crate is given: `alloy-primitives`' `keccak256`, which is ZisK's accelerator in the guest
/// (the `native-keccak` feature of the guest's own build), the function the `KECCAK256` instruction uses.
pub fn keccak_parts(parts: &[&[u8]]) -> [u8; 32] {
    match parts {
        [] => keccak256([]).0,
        [one] => keccak256(one).0,
        many => {
            let mut buf = Vec::with_capacity(many.iter().map(|p| p.len()).sum());
            for p in many {
                buf.extend_from_slice(p);
            }
            keccak256(&buf).0
        }
    }
}

/// A frame transaction: the bytes `0x06 || rlp(payload)` as they are in the block, what is read from them once, and
/// the error of the core crate's decoder if they do not decode. A transaction that does not decode is invalid when it
/// is executed, by the rule that names it, and not when the block is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameTransaction {
    raw: Bytes,
    sender: Address,
    hash: B256,
    summary: Summary,
    decode_error: Option<RuleError>,
}

/// The fields of a frame transaction that `Transaction`'s accessors return.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Summary {
    chain_id: Option<ChainId>,
    nonce: u64,
    gas_limit: u64,
    max_fee_per_gas: u128,
    max_priority_fee_per_gas: u128,
}

// The bytes are the transaction: everything else is read from them.
impl core::hash::Hash for FrameTransaction {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        self.raw.hash(state);
    }
}

impl FrameTransaction {
    /// From `0x06 || rlp(payload)`.
    pub fn new(raw: Bytes) -> Self {
        match decode(&raw) {
            Ok(tx) => {
                let hash = tx_hash(&tx, keccak_parts).map(B256::from).unwrap_or_else(|_| keccak256(&raw));
                let gas_limit = tx.frames().iter().fold(0u64, |a, f| a.saturating_add(f.exec_limit));
                let summary = Summary {
                    chain_id: tx.chain_id.to_u64(),
                    nonce: tx.nonce,
                    gas_limit,
                    max_fee_per_gas: u128_of(&tx.max_fee),
                    max_priority_fee_per_gas: u128_of(&tx.max_priority_fee_per_gas),
                };
                Self { sender: Address::from(tx.sender), hash, summary, raw, decode_error: None }
            }
            Err(e) => Self {
                hash: keccak256(&raw),
                sender: Address::ZERO,
                summary: Summary::default(),
                raw,
                decode_error: Some(e),
            },
        }
    }

    /// `0x06 || rlp(payload)`.
    pub fn raw(&self) -> &Bytes {
        &self.raw
    }

    /// The sender, from the field; zero if the transaction does not decode.
    pub fn sender(&self) -> Address {
        self.sender
    }

    /// The error that the core crate's decoder gave, if the bytes do not decode.
    pub fn decode_error(&self) -> Option<RuleError> {
        self.decode_error
    }
}

fn u128_of(v: &ostia_frames::U256) -> u128 {
    let b = v.to_be_bytes();
    if b[..16].iter().any(|x| *x != 0) {
        u128::MAX
    } else {
        u128::from_be_bytes(b[16..].try_into().expect("16 bytes"))
    }
}

/// A block's transaction.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum OstiaTx {
    /// Types 0 to 4, as Ethereum's.
    Eth(TransactionSigned),
    /// Type `0x06`.
    Frame(FrameTransaction),
}

impl From<TransactionSigned> for OstiaTx {
    fn from(tx: TransactionSigned) -> Self {
        Self::Eth(tx)
    }
}

impl OstiaTx {
    /// The frame transaction, if it is one.
    pub fn as_frame(&self) -> Option<&FrameTransaction> {
        match self {
            Self::Frame(f) => Some(f),
            Self::Eth(_) => None,
        }
    }
}

static NO_INPUT: Bytes = Bytes::new();

impl Typed2718 for OstiaTx {
    fn ty(&self) -> u8 {
        match self {
            Self::Eth(tx) => tx.ty(),
            Self::Frame(_) => FRAME_TX_TYPE,
        }
    }
}

impl IsTyped2718 for OstiaTx {
    fn is_type(type_id: u8) -> bool {
        <TransactionSigned as IsTyped2718>::is_type(type_id) || type_id == FRAME_TX_TYPE
    }
}

impl Transaction for OstiaTx {
    fn chain_id(&self) -> Option<ChainId> {
        match self {
            Self::Eth(tx) => tx.chain_id(),
            Self::Frame(f) => f.summary.chain_id,
        }
    }

    fn nonce(&self) -> u64 {
        match self {
            Self::Eth(tx) => tx.nonce(),
            Self::Frame(f) => f.summary.nonce,
        }
    }

    fn gas_limit(&self) -> u64 {
        match self {
            Self::Eth(tx) => tx.gas_limit(),
            Self::Frame(f) => f.summary.gas_limit,
        }
    }

    fn gas_price(&self) -> Option<u128> {
        match self {
            Self::Eth(tx) => tx.gas_price(),
            Self::Frame(_) => None,
        }
    }

    fn max_fee_per_gas(&self) -> u128 {
        match self {
            Self::Eth(tx) => tx.max_fee_per_gas(),
            Self::Frame(f) => f.summary.max_fee_per_gas,
        }
    }

    fn max_priority_fee_per_gas(&self) -> Option<u128> {
        match self {
            Self::Eth(tx) => tx.max_priority_fee_per_gas(),
            Self::Frame(f) => Some(f.summary.max_priority_fee_per_gas),
        }
    }

    fn max_fee_per_blob_gas(&self) -> Option<u128> {
        match self {
            Self::Eth(tx) => tx.max_fee_per_blob_gas(),
            Self::Frame(_) => None,
        }
    }

    fn priority_fee_or_price(&self) -> u128 {
        match self {
            Self::Eth(tx) => tx.priority_fee_or_price(),
            Self::Frame(f) => f.summary.max_priority_fee_per_gas,
        }
    }

    fn effective_gas_price(&self, base_fee: Option<u64>) -> u128 {
        match self {
            Self::Eth(tx) => tx.effective_gas_price(base_fee),
            Self::Frame(f) => f.summary.max_fee_per_gas,
        }
    }

    fn is_dynamic_fee(&self) -> bool {
        match self {
            Self::Eth(tx) => tx.is_dynamic_fee(),
            Self::Frame(_) => true,
        }
    }

    fn kind(&self) -> TxKind {
        match self {
            Self::Eth(tx) => tx.kind(),
            Self::Frame(f) => TxKind::Call(f.sender),
        }
    }

    fn is_create(&self) -> bool {
        match self {
            Self::Eth(tx) => tx.is_create(),
            Self::Frame(_) => false,
        }
    }

    fn value(&self) -> U256 {
        match self {
            Self::Eth(tx) => tx.value(),
            Self::Frame(_) => U256::ZERO,
        }
    }

    fn input(&self) -> &Bytes {
        match self {
            Self::Eth(tx) => tx.input(),
            Self::Frame(_) => &NO_INPUT,
        }
    }

    fn access_list(&self) -> Option<&AccessList> {
        match self {
            Self::Eth(tx) => tx.access_list(),
            Self::Frame(_) => None,
        }
    }

    fn blob_versioned_hashes(&self) -> Option<&[B256]> {
        match self {
            Self::Eth(tx) => tx.blob_versioned_hashes(),
            Self::Frame(_) => None,
        }
    }

    fn authorization_list(&self) -> Option<&[SignedAuthorization]> {
        match self {
            Self::Eth(tx) => tx.authorization_list(),
            Self::Frame(_) => None,
        }
    }
}

impl Encodable2718 for OstiaTx {
    fn type_flag(&self) -> Option<u8> {
        match self {
            Self::Eth(tx) => tx.type_flag(),
            Self::Frame(_) => Some(FRAME_TX_TYPE),
        }
    }

    fn encode_2718_len(&self) -> usize {
        match self {
            Self::Eth(tx) => tx.encode_2718_len(),
            Self::Frame(f) => f.raw.len(),
        }
    }

    fn encode_2718(&self, out: &mut dyn BufMut) {
        match self {
            Self::Eth(tx) => tx.encode_2718(out),
            Self::Frame(f) => out.put_slice(&f.raw),
        }
    }

    fn trie_hash(&self) -> B256 {
        match self {
            Self::Eth(tx) => tx.trie_hash(),
            Self::Frame(f) => f.hash,
        }
    }
}

impl Decodable2718 for OstiaTx {
    fn typed_decode(ty: u8, buf: &mut &[u8]) -> Eip2718Result<Self> {
        if ty == FRAME_TX_TYPE {
            // `buf` runs on to whatever follows the transaction (the next ones of the block): take exactly the payload's list.
            let mut peek = *buf;
            let header = alloy_rlp::Header::decode(&mut peek)?;
            if !header.list {
                return Err(alloy_rlp::Error::UnexpectedString.into());
            }
            let total = (buf.len() - peek.len()) + header.payload_length;
            if buf.len() < total {
                return Err(alloy_rlp::Error::InputTooShort.into());
            }
            let mut raw = Vec::with_capacity(1 + total);
            raw.push(FRAME_TX_TYPE);
            raw.extend_from_slice(&buf[..total]);
            *buf = &buf[total..];
            return Ok(Self::Frame(FrameTransaction::new(raw.into())));
        }
        Ok(Self::Eth(TransactionSigned::typed_decode(ty, buf)?))
    }

    fn fallback_decode(buf: &mut &[u8]) -> Eip2718Result<Self> {
        Ok(Self::Eth(TransactionSigned::fallback_decode(buf)?))
    }
}

impl Encodable for OstiaTx {
    fn encode(&self, out: &mut dyn BufMut) {
        self.network_encode(out);
    }

    fn length(&self) -> usize {
        self.network_len()
    }
}

impl Decodable for OstiaTx {
    fn decode(buf: &mut &[u8]) -> alloy_rlp::Result<Self> {
        Self::network_decode(buf).map_err(|e| match e {
            Eip2718Error::RlpError(e) => e,
            Eip2718Error::UnexpectedType(_) => alloy_rlp::Error::Custom("unexpected transaction type"),
            _ => alloy_rlp::Error::Custom("unsupported transaction"),
        })
    }
}

impl TxHashRef for OstiaTx {
    fn tx_hash(&self) -> &B256 {
        match self {
            Self::Eth(tx) => tx.tx_hash(),
            Self::Frame(f) => &f.hash,
        }
    }
}

impl SignerRecoverable for OstiaTx {
    fn recover_signer(&self) -> Result<Address, RecoveryError> {
        match self {
            Self::Eth(tx) => tx.recover_signer(),
            Self::Frame(f) if f.decode_error.is_none() => Ok(f.sender),
            Self::Frame(_) => Err(RecoveryError::new()),
        }
    }

    fn recover_signer_unchecked(&self) -> Result<Address, RecoveryError> {
        match self {
            Self::Eth(tx) => tx.recover_signer_unchecked(),
            _ => self.recover_signer(),
        }
    }
}

impl InMemorySize for OstiaTx {
    fn size(&self) -> usize {
        match self {
            Self::Eth(tx) => tx.size(),
            Self::Frame(f) => core::mem::size_of::<FrameTransaction>() + f.raw.len(),
        }
    }
}

// Serde: the EIP-2718 bytes. The guest's block goes through its RLP adapter; this is for the trait bound only.
impl Serialize for OstiaTx {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        Bytes::from(self.encoded_2718()).serialize(s)
    }
}

impl<'de> Deserialize<'de> for OstiaTx {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let bytes = Bytes::deserialize(d)?;
        Self::decode_2718_exact(&bytes).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_transaction_that_does_not_decode_keeps_its_bytes_and_names_the_error() {
        let tx = FrameTransaction::new(Bytes::from_static(&[0x06, 0xc0]));
        assert!(tx.decode_error().is_some());
        assert_eq!(tx.raw().as_ref(), &[0x06, 0xc0]);
        assert_eq!(tx.sender(), Address::ZERO);
    }
}

impl stateless_reth::StatelessSender for OstiaTx {
    fn verify_sender(
        &self,
        key: Option<&stateless_reth::UncompressedPublicKey>,
        is_homestead: bool,
    ) -> Result<Address, stateless_reth::validation::StatelessValidationError> {
        use stateless_reth::validation::StatelessValidationError::Custom;
        match (self, key) {
            // A transaction of types 0 to 4 needs its key and its signature must verify against it.
            (Self::Eth(tx), Some(_)) => tx.verify_sender(key, is_homestead),
            (Self::Eth(_), None) => Err(Custom("KeyPairing: a transaction signed with ECDSA needs a public key")),
            // A frame transaction has no signature: its sender is its field, and it takes no key.
            (Self::Frame(f), None) => Ok(f.sender),
            (Self::Frame(_), Some(_)) => Err(Custom("KeyPairing: a frame transaction takes no public key")),
        }
    }
}

impl FromRecoveredTx<OstiaTx> for TxEnv {
    fn from_recovered_tx(tx: &OstiaTx, sender: Address) -> Self {
        match tx {
            OstiaTx::Eth(t) => Self::from_recovered_tx(t, sender),
            // The frames do not fit a `TxEnv`: the block executor runs a frame transaction through the frame loop, and
            // this is only what the traits ask for.
            OstiaTx::Frame(f) => Self { tx_type: FRAME_TX_TYPE, caller: sender, gas_limit: f.summary.gas_limit, ..Default::default() },
        }
    }
}

impl FromTxWithEncoded<OstiaTx> for TxEnv {
    fn from_encoded_tx(tx: &OstiaTx, sender: Address, encoded: Bytes) -> Self {
        match tx {
            OstiaTx::Eth(t) => Self::from_encoded_tx(t, sender, encoded),
            OstiaTx::Frame(_) => Self::from_recovered_tx(tx, sender),
        }
    }
}
