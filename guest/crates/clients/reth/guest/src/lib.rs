use alloy_rlp::{Decodable, Encodable};
use anyhow::{anyhow, Context, Result};
use rayon::prelude::*;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_with::{serde_as, DeserializeAs, SerializeAs};

use alloy_genesis::ChainConfig;
use alloy_rpc_types_debug::ExecutionWitness;

use reth_ethereum_primitives::{Block, TransactionSigned};
use stateless_reth::{StatelessInput, UncompressedPublicKey};

use frame::{OstiaBlock, OstiaTx};

mod crypto;
pub mod frame;
pub mod mldsa;
mod run;
mod utils;
mod validation;

pub use crypto::*;
pub use run::*;
pub use utils::*;
pub use validation::*;

#[serde_as]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RethInput {
    /// The stateless input for the stateless validation function.
    pub stateless_input: StatelessInput,
    /// The recovered signers for the transactions in the block.
    pub public_keys: Vec<UncompressedPublicKey>,
}

impl RethInput {
    pub fn new(stateless_input: &StatelessInput) -> anyhow::Result<Self> {
        let public_keys = recover_signers(&stateless_input.block.body.transactions)
            .context("Failed to recover public keys from block transactions")?;

        Ok(Self {
            stateless_input: stateless_input.clone(),
            public_keys,
        })
    }

    /// Serialize to bytes
    pub fn serialize(&self) -> Result<Vec<u8>> {
        bincode::serde::encode_to_vec(self, bincode::config::standard())
            .context("Failed to serialize RethInput")
    }

    /// Deserialize from bytes
    pub fn deserialize(bytes: &[u8]) -> Result<Self> {
        bincode::serde::decode_from_slice(bytes, bincode::config::standard())
            .map(|(v, _)| v)
            .context("Failed to deserialize RethInput")
    }
}

/// The witness part of the input
#[serde_as]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RethInputWitness {
    /// `ExecutionWitness` for the stateless validation function
    pub witness: ExecutionWitness,
}

impl RethInputWitness {
    pub fn new(witness: ExecutionWitness) -> Self {
        Self { witness }
    }

    /// Get the execution witness
    pub fn witness(&self) -> &ExecutionWitness {
        &self.witness
    }

    /// Serialize to bytes
    pub fn serialize(&self) -> Result<Vec<u8>> {
        bincode::serde::encode_to_vec(self, bincode::config::standard())
            .context("Failed to serialize witness")
    }

    /// Deserialize from bytes
    pub fn deserialize(bytes: &[u8]) -> Result<Self> {
        bincode::serde::decode_from_slice(bytes, bincode::config::standard())
            .map(|(v, _)| v)
            .context("Failed to deserialize witness")
    }
}

/// RLP-based serde adapter for the block. Replaces the
/// `reth_primitives_traits::serde_bincode_compat::Block` helper that was
/// removed in reth v2.1.0; `Header` carries `Option<_>` fields with
/// `skip_serializing_if`, which bincode's serde encoding may not round-trip
/// without an explicit adapter.
struct BlockRlp;

impl SerializeAs<OstiaBlock> for BlockRlp {
    fn serialize_as<S: Serializer>(source: &OstiaBlock, serializer: S) -> Result<S::Ok, S::Error> {
        let mut buf = Vec::with_capacity(source.length());
        source.encode(&mut buf);
        buf.serialize(serializer)
    }
}

impl<'de> DeserializeAs<'de, OstiaBlock> for BlockRlp {
    fn deserialize_as<D: Deserializer<'de>>(deserializer: D) -> Result<OstiaBlock, D::Error> {
        let buf = Vec::<u8>::deserialize(deserializer)?;
        OstiaBlock::decode(&mut buf.as_slice()).map_err(serde::de::Error::custom)
    }
}

/// The public input part of the input
#[serde_as]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RethInputPublic {
    /// The block being executed in the stateless validation function: Ethereum's header and transactions of types 0 to 4,
    /// or type `0x06` (a frame transaction).
    #[serde_as(as = "BlockRlp")]
    pub block: OstiaBlock,
    /// Chain configuration for the stateless validation function
    #[serde_as(as = "alloy_genesis::serde_bincode_compat::ChainConfig<'_>")]
    pub chain_config: ChainConfig,
    /// One entry for each transaction, in order: the public key recovered from its signature for a transaction of types 0 to 4,
    /// and `None` exactly for a frame transaction, which has no signature. The guest requires exactly that pairing.
    pub public_keys: Vec<Option<UncompressedPublicKey>>,
}

impl RethInputPublic {
    pub fn new(block: OstiaBlock, chain_config: ChainConfig) -> anyhow::Result<Self> {
        // Recover the public keys from the block's transactions
        let public_keys = recover_keys(&block.body.transactions)?;

        Ok(Self {
            block,
            chain_config,
            public_keys,
        })
    }

    /// Get the block
    pub fn block(&self) -> &OstiaBlock {
        &self.block
    }

    /// Get the chain config
    pub fn chain_config(&self) -> &ChainConfig {
        &self.chain_config
    }

    /// Get the public keys
    pub fn public_keys(&self) -> &Vec<Option<UncompressedPublicKey>> {
        &self.public_keys
    }

    /// Serialize to bytes
    pub fn serialize(&self) -> Result<Vec<u8>> {
        bincode::serde::encode_to_vec(self, bincode::config::standard())
            .context("Failed to serialize public keys")
    }

    /// Deserialize from bytes
    pub fn deserialize(bytes: &[u8]) -> Result<Self> {
        bincode::serde::decode_from_slice(bytes, bincode::config::standard())
            .map(|(v, _)| v)
            .context("Failed to deserialize public keys")
    }
}

/// The keys of a block's transactions: recovered for types 0 to 4, `None` for a frame transaction, which has no signature.
pub fn recover_keys(txs: &[OstiaTx]) -> Result<Vec<Option<UncompressedPublicKey>>> {
    txs.par_iter()
        .enumerate()
        .map(|(i, tx)| match tx {
            OstiaTx::Eth(tx) => recover_signers(std::slice::from_ref(tx))
                .map(|mut k| k.pop())
                .with_context(|| format!("Failed to recover signature for tx #{i}")),
            OstiaTx::Frame(_) => Ok(None),
        })
        .collect()
}

// Recovers the public keys from a list of signed transactions
pub fn recover_signers(txs: &[TransactionSigned]) -> Result<Vec<UncompressedPublicKey>> {
    txs.par_iter()
        .enumerate()
        .map(|(i, tx)| {
            let keys = tx
                .signature()
                .recover_from_prehash(&tx.signature_hash())
                .with_context(|| format!("Failed to recover signature for tx #{i}"))?;

            let encoded_point: [u8; 65] = keys
                .to_encoded_point(false)
                .as_bytes()
                .try_into()
                .map_err(|e| anyhow!("Failed to encode public key for tx #{i}, error: {e}"))?;

            Ok(UncompressedPublicKey(encoded_point))
        })
        .collect()
}
