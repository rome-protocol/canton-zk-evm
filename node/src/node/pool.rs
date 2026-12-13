// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The node's pooled transaction and its pool.
//!
//! reth's `EthPooledTransaction` implements `PoolTransaction` only for its stock transaction, so the node has its own, over [`OstiaTx`]: the stock types (0 to 4) go through
//! it as they go through reth's own, with reth's ordering and blob store. A frame transaction is pooled as it is (its pooled form is its own bytes, [`OstiaPooledVariant`]),
//! and the node's validator ([`OstiaValidator`]) hands the stock types to reth's own validator and a type `0x06` transaction to the rules of [`super::frame_pool`]: reth's
//! validator refuses any sender that has code, which is every sender of a frame transaction.

use crate::{
    frame_tx::FrameTransaction,
    primitives::{OstiaPrimitives, OstiaTx},
};
use alloy_consensus::{
    crypto::RecoveryError,
    error::ValueError,
    transaction::{Recovered, SignerRecoverable, TxHashRef},
    EthereumTxEnvelope, InMemorySize, Signed, Transaction, TransactionEnvelope, Typed2718,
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
use futures_util::StreamExt;
use reth_transaction_pool::{
    blobstore::{BlobCellAvailability, DiskFileBlobStore, PooledBlobSidecar},
    PriceBumpConfig,
    CoinbaseTipOrdering, EthBlobTransactionSidecar, FullTransactionEvent, TransactionPool, EthPoolTransaction, EthPooledTransaction, Pool, PoolTransaction, TransactionValidationTaskExecutor,
};
use reth_chainspec::EthChainSpec;
use super::validator::OstiaValidator;
use reth_primitives_traits::SignedTransaction;
use std::{sync::Arc, time::SystemTime};
use tracing::{debug, info, warn};

/// A transaction in the pool: reth's pooled-transaction record over the node's transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OstiaPooledTransaction(EthPooledTransaction<OstiaTx>, Option<Address>);

impl OstiaPooledTransaction {
    /// Whether this is a type `0x06` transaction.
    pub fn is_frame(&self) -> bool {
        self.ty() == ostia_frames::FRAME_TX_TYPE
    }

    /// Sets the cost the pool holds for the transaction (the most it may take from the account whose balance the pool compares it with).
    pub fn set_cost(&mut self, cost: U256) {
        self.0.cost = cost;
    }

    /// Records who pays for a frame transaction (the validator knows it from the validation prefix).
    pub fn set_payer(&mut self, payer: Address) {
        self.1 = Some(payer);
    }

    /// The row of the pool's payer rules for a frame transaction the validator admitted.
    pub fn frame_pending(&self) -> Option<super::frame_pool::Pending> {
        match (self.0.transaction.inner(), self.1) {
            (OstiaTx::Frame(frame), Some(payer)) => Some(super::frame_pool::Pending::of(frame, payer)),
            _ => None,
        }
    }

    fn new(transaction: Recovered<OstiaTx>, encoded_length: usize) -> Self {
        Self(EthPooledTransaction::new(transaction, encoded_length), None)
    }
}

/// The pooled form of a transaction, which is what `eth_sendRawTransaction` decodes: reth's own for the stock types (the blob transaction with its sidecar), and a frame
/// transaction as it is (it has no sidecar, and no signature to recover: its sender is a field).
#[derive(Clone, Debug, TransactionEnvelope)]
#[envelope(tx_type_name = OstiaPooledType)]
pub enum OstiaPooledVariant {
    #[envelope(flatten)]
    Eth(PooledTransactionVariant),
    #[envelope(ty = 6)]
    Frame(FrameTransaction),
}

impl InMemorySize for OstiaPooledVariant {
    fn size(&self) -> usize {
        match self {
            Self::Eth(t) => t.size(),
            Self::Frame(f) => f.size(),
        }
    }
}

impl InMemorySize for OstiaPooledType {
    fn size(&self) -> usize {
        core::mem::size_of::<Self>()
    }
}

impl TxHashRef for OstiaPooledVariant {
    fn tx_hash(&self) -> &B256 {
        match self {
            Self::Eth(t) => t.tx_hash(),
            Self::Frame(f) => TxHashRef::tx_hash(f),
        }
    }
}

impl SignerRecoverable for OstiaPooledVariant {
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

/// The pooled form of a transaction: the blob transaction with its sidecar slot, the others as they are.
impl TryFrom<OstiaTx> for OstiaPooledVariant {
    type Error = ValueError<OstiaTx>;

    fn try_from(tx: OstiaTx) -> Result<Self, Self::Error> {
        match tx {
            OstiaTx::Eth(eth) => PooledTransactionVariant::try_from(eth).map(Self::Eth).map_err(|e| e.map(OstiaTx::Eth)),
            OstiaTx::Frame(frame) => Ok(Self::Frame(frame)),
        }
    }
}

impl From<OstiaPooledVariant> for OstiaTx {
    fn from(tx: OstiaPooledVariant) -> Self {
        match tx {
            OstiaPooledVariant::Eth(eth) => Self::Eth(eth.into()),
            OstiaPooledVariant::Frame(frame) => Self::Frame(frame),
        }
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
    type Pooled = OstiaPooledVariant;

    fn clone_into_consensus(&self) -> Recovered<OstiaTx> {
        self.0.transaction().clone()
    }

    fn consensus_ref(&self) -> Recovered<&OstiaTx> {
        self.0.transaction.as_recovered_ref()
    }

    fn into_consensus(self) -> Recovered<OstiaTx> {
        self.0.transaction
    }

    fn from_pooled(tx: Recovered<OstiaPooledVariant>) -> Self {
        let encoded_length = tx.encode_2718_len();
        let (tx, signer) = tx.into_parts();
        match tx {
            OstiaPooledVariant::Eth(PooledTransactionVariant::Eip4844(tx)) => {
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
            OstiaPooledVariant::Eth(tx) => Self::new(Recovered::new_unchecked(OstiaTx::Eth(tx.into()), signer), encoded_length),
            OstiaPooledVariant::Frame(frame) => {
                // The most the transaction may take from its payer and its sender: `max_fee` (a total) and the frames' value.
                let cost = frame.max_cost();
                let mut pooled = Self::new(Recovered::new_unchecked(OstiaTx::Frame(frame), signer), encoded_length);
                pooled.0.cost = cost;
                pooled
            }
        }
    }

    fn hash(&self) -> &TxHash {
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

    /// A frame transaction is replaced by one that raises both `max_fee` and `max_priority_fee_per_gas` (the totals, as the EIP says) by the price bump: reth's own
    /// comparison is of `max_fee_per_gas`, which for a frame transaction is `max_fee` over its reservation. Anything else keeps reth's rule.
    fn is_replacement_underpriced(&self, replacement: &Self, price_bumps: &PriceBumpConfig) -> bool {
        match (self.0.transaction.inner(), replacement.0.transaction.inner()) {
            (OstiaTx::Frame(old), OstiaTx::Frame(new)) => {
                super::frame_pool::replacement_underpriced((old.max_fee(), old.max_priority_fee()), (new.max_fee(), new.max_priority_fee()), price_bumps.price_bump(old.ty()))
            }
            // A frame transaction and a stock one never replace each other.
            (OstiaTx::Frame(_), _) | (_, OstiaTx::Frame(_)) => true,
            _ => price_bumps.is_replacement_underpriced(self, replacement),
        }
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

    fn try_into_pooled_eip4844(self, sidecar: Arc<BlobTransactionSidecarVariant>) -> Option<Recovered<OstiaPooledVariant>> {
        self.into_consensus()
            .try_map(|tx| match tx {
                OstiaTx::Eth(eth) => eth.try_into_pooled_eip4844(Arc::unwrap_or_clone(sidecar)).map(OstiaPooledVariant::Eth).map_err(|_| ()),
                OstiaTx::Frame(_) => Err(()),
            })
            .ok()
    }

    fn try_from_eip4844(tx: Recovered<OstiaTx>, sidecar: BlobTransactionSidecarVariant) -> Option<Self> {
        let (tx, signer) = tx.into_parts();
        let OstiaTx::Eth(eth) = tx else { return None };
        eth.try_into_pooled_eip4844(sidecar).ok().map(|tx| OstiaPooledVariant::Eth(tx).with_signer(signer)).map(Self::from_pooled)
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

/// The node's pool: reth's pool over [`OstiaPooledTransaction`], with the node's validator.
pub type OstiaTransactionPool<Client, Evm> = Pool<TransactionValidationTaskExecutor<OstiaValidator<Client, Evm>>, CoinbaseTipOrdering<OstiaPooledTransaction>, DiskFileBlobStore>;

/// Builds the node's pool: reth's `EthereumPoolBuilder` over [`OstiaPooledTransaction`] (the same ordering, blob store and maintenance task), with [`OstiaValidator`]: reth's
/// own validator for the stock types and the frame rules for type `0x06`.
#[derive(Debug, Default, Clone, Copy)]
pub struct OstiaPoolBuilder;

impl<Types, Node, Evm> PoolBuilder<Node, Evm> for OstiaPoolBuilder
where
    Types: NodeTypes<ChainSpec = reth_chainspec::ChainSpec, Primitives = OstiaPrimitives>,
    Node: FullNodeTypes<Types = Types>,
    Evm: reth_evm::ConfigureEvm<Primitives = <Types as NodeTypes>::Primitives> + 'static,
{
    type Pool = OstiaTransactionPool<Node::Provider, Evm>;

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

        let settings = crate::chain_spec_settings(&ctx.chain_spec())?;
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

        let max_tx_input_bytes = ctx.config().txpool.max_tx_input_bytes;
        // The node's own fee settings, which reth's validator enforces for the stock types only.
        let policy = super::frame_pool::FeePolicy {
            max_tx_gas_limit: ctx.config().txpool.max_tx_gas_limit,
            minimum_priority_fee: ctx.config().txpool.minimum_priority_fee,
            fee_cap: Some(ctx.config().rpc.rpc_tx_fee_cap),
        };
        let price_bump = pool_config.price_bumps.default_price_bump;
        let validator = validator.map(|stock| OstiaValidator::new(stock, settings, max_tx_input_bytes, policy, price_bump, pool_config.pending_limit.max_txs));
        let book = validator.validator().book().clone();
        let transaction_pool = TxPoolBuilder::new(ctx).with_validator(validator).build_and_spawn_maintenance_task(blob_store, pool_config)?;
        // The payer rules count the frame transactions the pool holds; at each new head the pool's frame transactions are checked again.
        let view = transaction_pool.clone();
        book.set_pool(move || {
            let all = view.all_transactions();
            all.pending.iter().chain(all.queued.iter()).filter_map(|tx| tx.transaction.frame_pending()).collect()
        });
        // A transaction the pool takes in, includes, replaces or drops is no longer one that the validator admitted and waits for: its own view counts it, or it counts no more.
        let mut events = transaction_pool.all_transactions_event_listener();
        let released = book.clone();
        ctx.task_executor().spawn_task(async move {
            while let Some(event) = events.next().await {
                match event {
                    FullTransactionEvent::Pending(hash)
                    | FullTransactionEvent::Queued(hash, _)
                    | FullTransactionEvent::Mined { tx_hash: hash, .. }
                    | FullTransactionEvent::Discarded(hash)
                    | FullTransactionEvent::Invalid(hash) => released.release(&hash),
                    FullTransactionEvent::Replaced { transaction, .. } => released.release(transaction.hash()),
                    FullTransactionEvent::Propagated(_) => {}
                }
            }
        });
        let pool = transaction_pool.clone();
        ctx.task_executor().spawn_critical_task("frame transaction revalidation", async move {
            loop {
                book.head_changed.notified().await;
                let pool = pool.clone();
                let removed = tokio::task::spawn_blocking(move || {
                    let all = pool.all_transactions();
                    let txs: Vec<_> = all.pending.into_iter().chain(all.queued).collect();
                    let removed = pool.validator().validator().revalidate(&txs);
                    if !removed.is_empty() {
                        pool.remove_transactions(removed.clone());
                    }
                    removed
                })
                .await;
                match removed {
                    Ok(removed) if !removed.is_empty() => debug!(target: "txpool", count = removed.len(), "dropped frame transactions at the new head"),
                    Ok(_) => {}
                    Err(e) => warn!(target: "txpool", %e, "the revalidation of the frame transactions failed"),
                }
            }
        });

        info!(target: "reth::cli", "Transaction pool initialized");
        debug!(target: "reth::cli", "Spawned txpool maintenance task");

        Ok(transaction_pool)
    }
}
