// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The node's pooled transaction and its pool.
//!
//! reth's `EthPooledTransaction` implements `PoolTransaction` only for its stock transaction, so the node has its own, over [`OstiaTx`]: the stock types (0 to 4) go through
//! it as they go through reth's own, with reth's validator, ordering and blob store. A frame transaction has no pooled form: its bytes are not decoded as a pooled transaction
//! (`eth_sendRawTransaction` refuses them), and `try_from_consensus` fails for it. The pool's own rules for a type `0x06` transaction (the EIP's acceptance algorithm, one pending
//! transaction per sender, a validator that does not refuse a sender with code) are the next part of the build, with the payload builder.

use crate::primitives::{OstiaPrimitives, OstiaTx};
use alloy_consensus::{
    error::ValueError, transaction::Recovered, EthereumTxEnvelope, InMemorySize, Signed, Transaction, Typed2718,
};
use alloy_eips::{
    eip2930::AccessList, eip4844::BlobTransactionValidationError, eip7594::BlobTransactionSidecarVariant, eip7702::SignedAuthorization, Encodable2718,
};
use alloy_primitives::{Address, Bytes, TxHash, TxKind, B256, U256};
use reth_ethereum_primitives::PooledTransactionVariant;
use reth_node_api::{FullNodeTypes, NodeTypes};
use reth_node_builder::{
    components::{create_blob_store_with_cache, PoolBuilder, TxPoolBuilder},
    BuilderContext,
};
use reth_transaction_pool::{
    blobstore::{BlobCellAvailability, DiskFileBlobStore, PooledBlobSidecar},
    EthBlobTransactionSidecar, EthPoolTransaction, EthPooledTransaction, EthTransactionPool, PoolTransaction, TransactionValidationTaskExecutor,
};
use reth_chainspec::{EthChainSpec, EthereumHardforks};
use reth_primitives_traits::SignedTransaction;
use std::{sync::Arc, time::SystemTime};
use tracing::{debug, info};

/// A transaction in the pool: reth's pooled-transaction record over the node's transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OstiaPooledTransaction(EthPooledTransaction<OstiaTx>);

impl OstiaPooledTransaction {
    fn new(transaction: Recovered<OstiaTx>, encoded_length: usize) -> Self {
        Self(EthPooledTransaction::new(transaction, encoded_length))
    }
}

/// The pooled form of a stock transaction: the blob transaction with its sidecar slot, the others as they are. A frame transaction has none.
impl TryFrom<OstiaTx> for PooledTransactionVariant {
    type Error = ValueError<OstiaTx>;

    fn try_from(tx: OstiaTx) -> Result<Self, Self::Error> {
        match tx {
            OstiaTx::Eth(eth) => PooledTransactionVariant::try_from(eth).map_err(|e| e.map(OstiaTx::Eth)),
            frame @ OstiaTx::Frame(_) => Err(ValueError::new_static(frame, "a frame transaction has no pooled form")),
        }
    }
}

impl From<PooledTransactionVariant> for OstiaTx {
    fn from(tx: PooledTransactionVariant) -> Self {
        Self::Eth(tx.into())
    }
}

impl Typed2718 for OstiaPooledTransaction {
    fn ty(&self) -> u8 {
        self.0.ty()
    }
}

impl InMemorySize for OstiaPooledTransaction {
    fn size(&self) -> usize {
        self.0.size()
    }
}

impl Transaction for OstiaPooledTransaction {
    fn chain_id(&self) -> Option<u64> {
        self.0.chain_id()
    }
    fn nonce(&self) -> u64 {
        self.0.nonce()
    }
    fn gas_limit(&self) -> u64 {
        self.0.gas_limit()
    }
    fn gas_price(&self) -> Option<u128> {
        self.0.gas_price()
    }
    fn max_fee_per_gas(&self) -> u128 {
        self.0.max_fee_per_gas()
    }
    fn max_priority_fee_per_gas(&self) -> Option<u128> {
        self.0.max_priority_fee_per_gas()
    }
    fn max_fee_per_blob_gas(&self) -> Option<u128> {
        self.0.max_fee_per_blob_gas()
    }
    fn priority_fee_or_price(&self) -> u128 {
        self.0.priority_fee_or_price()
    }
    fn effective_gas_price(&self, base_fee: Option<u64>) -> u128 {
        self.0.effective_gas_price(base_fee)
    }
    fn is_dynamic_fee(&self) -> bool {
        self.0.is_dynamic_fee()
    }
    fn kind(&self) -> TxKind {
        self.0.kind()
    }
    fn is_create(&self) -> bool {
        self.0.is_create()
    }
    fn value(&self) -> U256 {
        self.0.value()
    }
    fn input(&self) -> &Bytes {
        self.0.input()
    }
    fn access_list(&self) -> Option<&AccessList> {
        self.0.access_list()
    }
    fn blob_versioned_hashes(&self) -> Option<&[B256]> {
        self.0.blob_versioned_hashes()
    }
    fn authorization_list(&self) -> Option<&[SignedAuthorization]> {
        self.0.authorization_list()
    }
}

impl PoolTransaction for OstiaPooledTransaction {
    type TryFromConsensusError = ValueError<OstiaTx>;
    type Consensus = OstiaTx;
    type Pooled = PooledTransactionVariant;

    fn clone_into_consensus(&self) -> Recovered<OstiaTx> {
        self.0.transaction().clone()
    }

    fn consensus_ref(&self) -> Recovered<&OstiaTx> {
        self.0.transaction.as_recovered_ref()
    }

    fn into_consensus(self) -> Recovered<OstiaTx> {
        self.0.transaction
    }

    fn from_pooled(tx: Recovered<PooledTransactionVariant>) -> Self {
        let encoded_length = tx.encode_2718_len();
        let (tx, signer) = tx.into_parts();
        match tx {
            PooledTransactionVariant::Eip4844(tx) => {
                // The blob sidecar goes in its slot, as reth's own does.
                let (tx, sig, hash) = tx.into_parts();
                let (tx, blob) = tx.into_parts();
                let tx = OstiaTx::Eth(EthereumTxEnvelope::from(Signed::new_unchecked(tx, sig, hash)));
                let mut pooled = Self::new(Recovered::new_unchecked(tx, signer), encoded_length);
                if let Some(availability) = pooled.0.blob_cell_availability.clone() {
                    pooled.0.blob_sidecar = EthBlobTransactionSidecar::Present(PooledBlobSidecar::new(blob, availability));
                }
                pooled
            }
            tx => Self::new(Recovered::new_unchecked(OstiaTx::Eth(tx.into()), signer), encoded_length),
        }
    }

    fn hash(&self) -> &TxHash {
        use alloy_consensus::transaction::TxHashRef;
        self.0.transaction.inner().tx_hash()
    }

    fn sender(&self) -> Address {
        self.0.transaction.signer()
    }

    fn sender_ref(&self) -> &Address {
        self.0.transaction.signer_ref()
    }

    fn cost(&self) -> &U256 {
        &self.0.cost
    }

    fn encoded_length(&self) -> usize {
        self.0.encoded_length
    }
}

impl EthPoolTransaction for OstiaPooledTransaction {
    fn take_blob(&mut self) -> EthBlobTransactionSidecar {
        if self.is_eip4844() {
            std::mem::replace(&mut self.0.blob_sidecar, EthBlobTransactionSidecar::Missing)
        } else {
            EthBlobTransactionSidecar::None
        }
    }

    fn blob_cell_availability(&self) -> Option<&BlobCellAvailability> {
        self.0.blob_cell_availability()
    }

    fn try_into_pooled_eip4844(self, sidecar: Arc<BlobTransactionSidecarVariant>) -> Option<Recovered<PooledTransactionVariant>> {
        self.into_consensus()
            .try_map(|tx| match tx {
                OstiaTx::Eth(eth) => eth.try_into_pooled_eip4844(Arc::unwrap_or_clone(sidecar)).map_err(|_| ()),
                OstiaTx::Frame(_) => Err(()),
            })
            .ok()
    }

    fn try_from_eip4844(tx: Recovered<OstiaTx>, sidecar: BlobTransactionSidecarVariant) -> Option<Self> {
        let (tx, signer) = tx.into_parts();
        let OstiaTx::Eth(eth) = tx else { return None };
        eth.try_into_pooled_eip4844(sidecar).ok().map(|tx| tx.with_signer(signer)).map(Self::from_pooled)
    }

    fn validate_blob(&self, sidecar: &BlobTransactionSidecarVariant, settings: &alloy_eips::eip4844::env_settings::KzgSettings) -> Result<(), BlobTransactionValidationError> {
        match self.0.transaction.inner() {
            OstiaTx::Eth(eth) => match eth.as_eip4844() {
                Some(tx) => tx.tx().validate_blob(sidecar, settings),
                None => Err(BlobTransactionValidationError::NotBlobTransaction(self.ty())),
            },
            OstiaTx::Frame(_) => Err(BlobTransactionValidationError::NotBlobTransaction(self.ty())),
        }
    }
}

/// Builds the node's pool: reth's `EthereumPoolBuilder` over [`OstiaPooledTransaction`] (the same validator, ordering, blob store and maintenance task).
#[derive(Debug, Default, Clone, Copy)]
pub struct OstiaPoolBuilder;

impl<Types, Node, Evm> PoolBuilder<Node, Evm> for OstiaPoolBuilder
where
    Types: NodeTypes<ChainSpec: EthChainSpec + EthereumHardforks, Primitives = OstiaPrimitives>,
    Node: FullNodeTypes<Types = Types>,
    Evm: reth_evm::ConfigureEvm<Primitives = <Types as NodeTypes>::Primitives> + 'static,
{
    type Pool = EthTransactionPool<Node::Provider, DiskFileBlobStore, Evm, OstiaPooledTransaction>;

    async fn build_pool(self, ctx: &BuilderContext<Node>, evm_config: Evm) -> eyre::Result<Self::Pool> {
        let pool_config = ctx.pool_config();

        let blobs_disabled = ctx.config().txpool.disable_blobs_support || ctx.config().txpool.blobpool_max_count == 0;

        let blob_cache_size = if let Some(blob_cache_size) = pool_config.blob_cache_size {
            Some(blob_cache_size)
        } else {
            let current_timestamp = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?.as_secs();
            let blob_params = ctx.chain_spec().blob_params_at_timestamp(current_timestamp).unwrap_or_else(alloy_eips::eip7840::BlobParams::cancun);
            Some((blob_params.target_blob_count * alloy_eips::merge::EPOCH_SLOTS * 2) as u32)
        };

        let blob_store = create_blob_store_with_cache(ctx, blob_cache_size)?;

        let validator = TransactionValidationTaskExecutor::eth_builder(ctx.provider().clone(), evm_config)
            .set_eip4844(!blobs_disabled)
            .kzg_settings(ctx.kzg_settings()?)
            .with_max_tx_input_bytes(ctx.config().txpool.max_tx_input_bytes)
            .with_local_transactions_config(pool_config.local_transactions_config.clone())
            .set_tx_fee_cap(ctx.config().rpc.rpc_tx_fee_cap)
            .with_max_tx_gas_limit(ctx.config().txpool.max_tx_gas_limit)
            .with_minimum_priority_fee(ctx.config().txpool.minimum_priority_fee)
            .with_additional_tasks(ctx.config().txpool.additional_validation_tasks)
            .build_with_tasks::<OstiaPooledTransaction, _>(ctx.task_executor().clone(), blob_store.clone());

        if validator.validator().eip4844() && !ctx.config().debug.lazy_kzg_settings {
            // initializing the KZG settings can be expensive, this is done upfront so that it does not slow the first blob transaction
            let kzg_settings = validator.validator().kzg_settings().clone();
            ctx.task_executor().spawn_blocking_task(async move {
                let _ = kzg_settings.get();
                debug!(target: "reth::cli", "Initialized KZG settings");
            });
        }

        let transaction_pool = TxPoolBuilder::new(ctx).with_validator(validator).build_and_spawn_maintenance_task(blob_store, pool_config)?;

        info!(target: "reth::cli", "Transaction pool initialized");
        debug!(target: "reth::cli", "Spawned txpool maintenance task");

        Ok(transaction_pool)
    }
}
