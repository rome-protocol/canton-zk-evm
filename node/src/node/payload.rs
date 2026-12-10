// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The node's payload builder: a copy of reth's Ethereum payload builder (`reth-ethereum-payload-builder`, which is fixed to `EthPrimitives`) generic over the node's own
//! primitives, building the node's own [`OstiaBuiltPayload`] from the pool's best transactions, a type `0x06` transaction among them.
//!
//! The copy changes three things and nothing else: the primitives and the built payload; a frame transaction's reservation counts against the block's one gas limit (its
//! `gas_limit` is `Anchors::execution_reservation`, which is what the loop below compares); and a frame transaction that fails to run (its validation prefix does not approve,
//! or the payer cannot pay) is never included, and after [`MAX_FAILED_BUILDS`] such builds it is dropped from the pool (E:1164).

use super::engine::{OstiaBuiltPayload, OstiaEngineTypes};
use crate::primitives::{OstiaPrimitives, OstiaTx};
use alloy_consensus::{transaction::TxHashRef, Transaction};
use alloy_primitives::{TxHash, U256};
use alloy_rlp::Encodable;
use alloy_rpc_types_engine::PayloadAttributes;
use reth_basic_payload_builder::{is_better_payload, BuildArguments, BuildOutcome, MissingPayloadBehaviour, PayloadBuilder, PayloadConfig};
use reth_chainspec::{ChainSpecProvider, EthChainSpec, EthereumHardforks};
use reth_consensus_common::validation::MAX_RLP_BLOCK_SIZE;
use reth_errors::ConsensusError;
use reth_ethereum_payload_builder::EthereumBuilderConfig;
use reth_evm::{
    database::StateProviderDatabase,
    execute::{BlockBuilder, BlockBuilderOutcome, BlockExecutionError, BlockExecutor, BlockValidationError},
    ConfigureEvm, EvmEnv, NextBlockEnvAttributes, OnStateHook,
};
use reth_execution_cache::{CachedStateMetrics, CachedStateMetricsSource, CachedStateProvider};
use reth_node_api::{FullNodeTypes, NodeTypes, PrimitivesTy};
use reth_node_builder::{
    components::{BasicPayloadServiceBuilder, PayloadBuilderBuilder},
    BuilderContext, PayloadBuilderConfig,
};
use reth_payload_builder::BlobSidecars;
use reth_payload_builder_primitives::PayloadBuilderError;
use reth_payload_primitives::PayloadAttributes as _;
use reth_primitives_traits::transaction::error::InvalidTransactionError;
use reth_storage_api::{EvmStateProvider, StateProvider, StateProviderFactory};
use reth_transaction_pool::{
    error::{Eip4844PoolTransactionError, InvalidPoolTransactionError},
    BestTransactions, BestTransactionsAttributes, PoolTransaction, TransactionPool, ValidPoolTransaction,
};
use reth_trie_common::updates::TrieUpdates;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tracing::{debug, trace, warn};

/// How many builds a frame transaction may fail before the pool drops it: a transaction whose validation prefix stopped approving (the payer's balance went, the sender's
/// state changed) would otherwise be tried at every block.
pub const MAX_FAILED_BUILDS: u32 = 3;

/// The size at which the count of failed builds looks for entries to forget: those of transactions the pool no longer holds. It never forgets the count of a transaction the
/// pool still holds (the pool's own size limits bound those), so a large number of failing transactions cannot keep any of them from reaching [`MAX_FAILED_BUILDS`].
const FAILED_BUILDS_CAP: usize = 4096;

#[derive(Debug)]
struct Counts {
    counts: HashMap<TxHash, u32>,
    /// The size at which the next look for entries to forget is made.
    prune_at: usize,
}

impl Default for Counts {
    fn default() -> Self {
        Self { counts: HashMap::new(), prune_at: FAILED_BUILDS_CAP }
    }
}

/// The builds each frame transaction has failed, shared by the builder's clones and by the `testing_` build path.
#[derive(Debug, Clone, Default)]
pub struct FailedBuilds(Arc<Mutex<Counts>>);

impl FailedBuilds {
    /// Records one failed build of the transaction. True when it has now failed [`MAX_FAILED_BUILDS`] times, which is when the pool drops it (and the count is forgotten).
    /// `held` says whether the pool still holds a transaction: when the count has grown to [`FAILED_BUILDS_CAP`] entries, those of transactions the pool no longer holds go.
    pub fn record(&self, hash: TxHash, held: impl Fn(&TxHash) -> bool) -> bool {
        let mut state = self.0.lock().expect("the count is never held across a panic");
        if state.counts.len() >= state.prune_at {
            state.counts.retain(|hash, _| held(hash));
            // If the pool holds all of them, the next look is when the count has doubled.
            state.prune_at = FAILED_BUILDS_CAP.max(state.counts.len().saturating_mul(2));
        }
        let count = state.counts.entry(hash).or_default();
        *count += 1;
        if *count >= MAX_FAILED_BUILDS {
            state.counts.remove(&hash);
            true
        } else {
            false
        }
    }

    /// Forgets a transaction (it was included).
    pub fn forget(&self, hash: &TxHash) {
        self.0.lock().expect("the count is never held across a panic").counts.remove(hash);
    }

    /// How many transactions have a count.
    pub fn len(&self) -> usize {
        self.0.lock().expect("the count is never held across a panic").counts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Whether the executor's refusal of a frame transaction is one that counts as a failed build: the transaction itself cannot run (its validation prefix does not approve, or
/// the payer cannot pay), not a nonce that was already used and not a block that has no gas left for it.
pub fn counts_as_failed_build(err: &BlockExecutionError) -> bool {
    match err {
        BlockExecutionError::Validation(BlockValidationError::InvalidTx { error, .. }) => !error.is_nonce_too_low(),
        _ => false,
    }
}

type BestTransactionsIter<Pool> = Box<dyn BestTransactions<Item = Arc<ValidPoolTransaction<<Pool as TransactionPool>::Transaction>>>>;

/// The node's payload builder.
#[derive(Debug, Clone)]
pub struct OstiaPayloadBuilder<Pool, Client, EvmConfig> {
    client: Client,
    pool: Pool,
    evm_config: EvmConfig,
    builder_config: EthereumBuilderConfig,
    failed: FailedBuilds,
}

impl<Pool, Client, EvmConfig> OstiaPayloadBuilder<Pool, Client, EvmConfig> {
    pub fn new(client: Client, pool: Pool, evm_config: EvmConfig, builder_config: EthereumBuilderConfig) -> Self {
        Self { client, pool, evm_config, builder_config, failed: FailedBuilds::default() }
    }
}

impl<Pool, Client, EvmConfig> PayloadBuilder for OstiaPayloadBuilder<Pool, Client, EvmConfig>
where
    EvmConfig: ConfigureEvm<Primitives = OstiaPrimitives, NextBlockEnvCtx = NextBlockEnvAttributes>,
    Client: StateProviderFactory + ChainSpecProvider<ChainSpec: EthereumHardforks> + Clone,
    Pool: TransactionPool<Transaction: PoolTransaction<Consensus = OstiaTx>>,
{
    type Attributes = PayloadAttributes;
    type BuiltPayload = OstiaBuiltPayload;

    fn try_build(&self, args: BuildArguments<PayloadAttributes, OstiaBuiltPayload>) -> Result<BuildOutcome<OstiaBuiltPayload>, PayloadBuilderError> {
        build_payload(self.evm_config.clone(), self.client.clone(), self.pool.clone(), self.builder_config.clone(), &self.failed, args, |attributes| {
            self.pool.best_transactions_with_attributes(attributes)
        })
    }

    fn on_missing_payload(&self, _args: BuildArguments<Self::Attributes, Self::BuiltPayload>) -> MissingPayloadBehaviour<Self::BuiltPayload> {
        if self.builder_config.await_payload_on_missing {
            MissingPayloadBehaviour::AwaitInProgress
        } else {
            MissingPayloadBehaviour::RaceEmptyPayload
        }
    }

    fn build_empty_payload(&self, config: PayloadConfig<Self::Attributes>) -> Result<OstiaBuiltPayload, PayloadBuilderError> {
        let args = BuildArguments::new(Default::default(), Default::default(), None, config, Default::default(), None);
        build_payload(self.evm_config.clone(), self.client.clone(), self.pool.clone(), self.builder_config.clone(), &self.failed, args, |_| -> BestTransactionsIter<Pool> {
            Box::new(std::iter::empty())
        })?
        .into_payload()
        .ok_or_else(|| PayloadBuilderError::MissingPayload)
    }
}

/// Builds a payload from the best transactions of the pool: reth's `default_ethereum_payload` over the node's primitives.
#[inline]
pub fn build_payload<EvmConfig, Client, Pool, F>(
    evm_config: EvmConfig,
    client: Client,
    pool: Pool,
    builder_config: EthereumBuilderConfig,
    failed: &FailedBuilds,
    args: BuildArguments<PayloadAttributes, OstiaBuiltPayload>,
    best_txs: F,
) -> Result<BuildOutcome<OstiaBuiltPayload>, PayloadBuilderError>
where
    EvmConfig: ConfigureEvm<Primitives = OstiaPrimitives, NextBlockEnvCtx = NextBlockEnvAttributes>,
    Client: StateProviderFactory + ChainSpecProvider<ChainSpec: EthereumHardforks>,
    Pool: TransactionPool<Transaction: PoolTransaction<Consensus = OstiaTx>>,
    F: FnOnce(BestTransactionsAttributes) -> BestTransactionsIter<Pool>,
{
    let BuildArguments { mut cached_reads, execution_cache, mut state_root_handle, config, cancel, best_payload } = args;
    let PayloadConfig { parent_header, attributes, payload_id, .. } = config;
    let skip_state_root = builder_config.skip_state_root;

    let state_provider = client.state_by_block_hash(parent_header.hash())?;
    let evm_state_provider = (&state_provider).into_evm_state_provider();
    let cached_state_provider = execution_cache.map(|execution_cache| {
        CachedStateProvider::new(&evm_state_provider, execution_cache.cache().clone(), Some(CachedStateMetrics::zeroed(CachedStateMetricsSource::Builder)))
    });
    let state = StateProviderDatabase::new(cached_state_provider.as_ref().map(|provider| provider as &dyn EvmStateProvider).unwrap_or(&evm_state_provider));
    let chain_spec = client.chain_spec();
    let is_amsterdam = chain_spec.is_amsterdam_active_at_timestamp(attributes.timestamp());
    let gas_limit = builder_config.gas_limit_with_target(parent_header.gas_limit, attributes.target_gas_limit());
    let blob_params = chain_spec.blob_params_at_timestamp(attributes.timestamp());

    debug!(target: "payload_builder", id = %payload_id, parent_header = ?parent_header.hash(), parent_number = parent_header.number, "building payload");

    let cached_db = cached_reads.as_db_mut(state);
    let evm_config = evm_config.with_jit_support();
    let stream_state_updates = state_root_handle.is_some() && !skip_state_root;
    let next_block_env_attributes = NextBlockEnvAttributes {
        timestamp: attributes.timestamp(),
        suggested_fee_recipient: attributes.suggested_fee_recipient,
        prev_randao: attributes.prev_randao,
        gas_limit,
        parent_beacon_block_root: attributes.parent_beacon_block_root(),
        withdrawals: attributes.withdrawals.clone().map(Into::into),
        extra_data: builder_config.extra_data.clone(),
        slot_number: attributes.slot_number(),
    };
    let mut builder = evm_config.builder_for_next_block(cached_db, &parent_header, next_block_env_attributes).map_err(PayloadBuilderError::other)?;
    if is_amsterdam {
        builder.executor_mut().enable_block_access_list_builder();
    }
    let base_fee = builder.evm_env().block_base_fee();
    let blob_fee = blob_params.as_ref().map(|_| builder.evm_env().block_blob_base_fee());
    let separate_block_gas = builder.evm_env().uses_separate_block_gas();
    let regular_gas_limit_cap = builder.evm_env().regular_gas_limit_cap();

    // If we have a state-root task, wire a state hook that streams per-tx state diffs.
    let use_state_root_task = if let Some(task) = state_root_handle.as_mut().filter(|_| stream_state_updates) {
        let mut hook = task.take_state_hook();
        builder.set_state_hook(move |state| hook.on_state(state))
    } else {
        false
    };

    builder.apply_pre_execution_changes().map_err(|err| {
        warn!(target: "payload_builder", %err, "failed to apply pre-execution changes");
        PayloadBuilderError::Internal(err.into())
    })?;

    let mut best_txs = best_txs(BestTransactionsAttributes::new(base_fee, blob_fee));
    let mut total_fees = U256::ZERO;
    let mut cumulative_tx_gas_used = 0u64;
    let mut block_regular_gas_used = 0u64;
    let mut block_state_gas_used = 0u64;
    let mut blob_sidecars = BlobSidecars::Empty;
    let mut block_blob_count = 0;
    let mut block_transactions_rlp_length = 0;
    let protocol_max_blob_count = blob_params.as_ref().map(|params| params.max_blob_count).unwrap_or_default();
    // The user-configured blob limit (EIP-7872): if the minimum is zero, it is one.
    let max_blob_count = builder_config.max_blobs_per_block.map(|user_limit| std::cmp::min(user_limit, protocol_max_blob_count).max(1)).unwrap_or(protocol_max_blob_count);
    let is_osaka = chain_spec.is_osaka_active_at_timestamp(attributes.timestamp());
    let withdrawals_rlp_length = attributes.withdrawals.as_ref().map(|withdrawals| withdrawals.length()).unwrap_or(0);

    while let Some(pool_tx) = best_txs.next() {
        // check if the job was cancelled, if so we can exit early
        if cancel.is_cancelled() {
            return Ok(BuildOutcome::Cancelled);
        }

        // ensure we still have capacity for this transaction
        let exceeds_gas_limit = if separate_block_gas {
            let regular_available = gas_limit.saturating_sub(block_regular_gas_used);
            let state_available = gas_limit.saturating_sub(block_state_gas_used);
            let regular_limit = pool_tx.gas_limit().min(regular_gas_limit_cap);
            if regular_limit > regular_available {
                Some((regular_limit, regular_available))
            } else if pool_tx.gas_limit() > state_available {
                Some((pool_tx.gas_limit(), state_available))
            } else {
                None
            }
        } else {
            let available = gas_limit.saturating_sub(cumulative_tx_gas_used);
            (pool_tx.gas_limit() > available).then_some((pool_tx.gas_limit(), available))
        };
        if let Some((transaction_gas_limit, block_available_gas)) = exceeds_gas_limit {
            // we can't fit this transaction into the block, so we mark it as invalid, which also removes all dependent transactions from the iterator
            best_txs.mark_invalid(&pool_tx, InvalidPoolTransactionError::ExceedsGasLimit(transaction_gas_limit, block_available_gas));
            continue;
        }

        // convert tx to a signed transaction
        let tx = pool_tx.to_consensus();
        let tx_rlp_len = tx.inner().length();
        let estimated_block_size_with_tx = block_transactions_rlp_length + tx_rlp_len + withdrawals_rlp_length + 1024; // 1Kb of overhead for the block header

        if is_osaka && estimated_block_size_with_tx > MAX_RLP_BLOCK_SIZE {
            best_txs.mark_invalid(&pool_tx, InvalidPoolTransactionError::OversizedData { size: estimated_block_size_with_tx, limit: MAX_RLP_BLOCK_SIZE });
            continue;
        }

        // There's only limited amount of blob space available per block, so we need to check if the EIP-4844 can still fit in the block
        let mut blob_tx_sidecar = None;
        let tx_blob_count = tx.blob_count();
        if let Some(tx_blob_count) = tx_blob_count {
            if block_blob_count + tx_blob_count > max_blob_count {
                trace!(target: "payload_builder", tx = ?tx.tx_hash(), ?block_blob_count, "skipping blob transaction because it would exceed the max blob count per block");
                best_txs.mark_invalid(
                    &pool_tx,
                    InvalidPoolTransactionError::Eip4844(Eip4844PoolTransactionError::TooManyEip4844Blobs { have: block_blob_count + tx_blob_count, permitted: max_blob_count }),
                );
                continue;
            }

            let blob_sidecar_result = 'sidecar: {
                let Some(sidecar) = pool.get_blob(*tx.tx_hash()).map_err(PayloadBuilderError::other)? else { break 'sidecar Err(Eip4844PoolTransactionError::MissingEip4844BlobSidecar) };

                if is_osaka {
                    if sidecar.is_eip7594() {
                        Ok(sidecar)
                    } else {
                        Err(Eip4844PoolTransactionError::UnexpectedEip4844SidecarAfterOsaka)
                    }
                } else if sidecar.is_eip4844() {
                    Ok(sidecar)
                } else {
                    Err(Eip4844PoolTransactionError::UnexpectedEip7594SidecarBeforeOsaka)
                }
            };

            blob_tx_sidecar = match blob_sidecar_result {
                Ok(sidecar) => Some(sidecar),
                Err(error) => {
                    best_txs.mark_invalid(&pool_tx, InvalidPoolTransactionError::Eip4844(error));
                    continue;
                }
            };
        }

        let miner_fee = tx.effective_tip_per_gas(base_fee);
        let tx_hash = *tx.tx_hash();
        let is_frame = matches!(tx.inner(), OstiaTx::Frame(_));
        let gas_output = match builder.execute_transaction(tx) {
            Ok(gas_output) => gas_output,
            Err(BlockExecutionError::Validation(BlockValidationError::InvalidTx { error, .. })) => {
                if error.is_nonce_too_low() {
                    // if the nonce is too low, we can skip this transaction
                    trace!(target: "payload_builder", %error, ?tx_hash, "skipping nonce too low transaction");
                } else {
                    // if the transaction is invalid, we can skip it and all of its descendants
                    trace!(target: "payload_builder", %error, ?tx_hash, "skipping invalid transaction and its descendants");
                    best_txs.mark_invalid(&pool_tx, InvalidPoolTransactionError::Consensus(InvalidTransactionError::TxTypeNotSupported));
                    // A frame transaction whose prefix no longer approves is dropped from the pool after a bounded number of such builds.
                    if is_frame && failed.record(tx_hash, |hash| pool.contains(hash)) {
                        debug!(target: "payload_builder", ?tx_hash, "dropping a frame transaction that failed {MAX_FAILED_BUILDS} builds");
                        pool.remove_transactions(vec![tx_hash]);
                    }
                }
                continue;
            }
            // The executor is the source of truth for block gas availability. Keep this non-fatal in case local builder accounting diverges from executor rules.
            Err(BlockExecutionError::Validation(BlockValidationError::TransactionGasLimitMoreThanAvailableBlockGas { transaction_gas_limit, block_available_gas })) => {
                trace!(target: "payload_builder", %transaction_gas_limit, %block_available_gas, ?tx_hash, "skipping transaction exceeding block gas limit");
                best_txs.mark_invalid(&pool_tx, InvalidPoolTransactionError::ExceedsGasLimit(transaction_gas_limit, block_available_gas));
                continue;
            }
            // this is an error that we should treat as fatal for this attempt
            Err(err) => return Err(PayloadBuilderError::evm(err)),
        };
        if is_frame {
            failed.forget(&tx_hash);
        }

        // add to the total blob gas used if the transaction successfully executed
        if let Some(blob_count) = tx_blob_count {
            block_blob_count += blob_count;

            // if we've reached the max blob count, we can skip blob txs entirely
            if block_blob_count == max_blob_count {
                best_txs.skip_blobs();
            }
        }

        block_transactions_rlp_length += tx_rlp_len;

        // update and add to total fees
        let gas_used = gas_output.tx_gas_used();
        let miner_fee = miner_fee.expect("fee is always valid; execution succeeded");
        total_fees += U256::from(miner_fee) * U256::from(gas_used);
        cumulative_tx_gas_used += gas_used;
        block_regular_gas_used += gas_output.regular_gas_used();
        block_state_gas_used += gas_output.state_gas_used();

        // Add blob tx sidecar to the payload.
        if let Some(sidecar) = blob_tx_sidecar {
            blob_sidecars.push_sidecar_variant(sidecar.as_ref().clone());
        }
    }

    // check if we have a better block
    if !is_better_payload(best_payload.as_ref(), total_fees) {
        // Release db
        drop(builder);
        // can skip building the block
        return Ok(BuildOutcome::Aborted { fees: total_fees, cached_reads });
    }

    let BlockBuilderOutcome { execution_result, block, block_access_list, .. } = if skip_state_root {
        debug!(target: "payload_builder", id = %payload_id, state_root = ?parent_header.state_root, "skipping payload state-root computation");
        builder.finish(state_provider.as_ref(), Some((parent_header.state_root, TrieUpdates::default())))?
    } else if use_state_root_task {
        let mut task = state_root_handle.expect("state-root task exists if hook was installed");
        // The state-root task has been computing incrementally alongside tx execution. This recv() waits for the final root hash. Fall back to sync state root if the trie
        // pipeline fails.
        builder.finish_with_state_root(state_provider.as_ref(), |_| match task.state_root() {
            Ok(outcome) => {
                debug!(target: "payload_builder", id = %payload_id, state_root = ?outcome.state_root, job = task.name(), "received state root from state-root job");
                Ok(Some((outcome.state_root, Arc::unwrap_or_clone(outcome.trie_updates))))
            }
            Err(err) => {
                warn!(target: "payload_builder", id = %payload_id, %err, "state-root job failed, falling back to sync state root");
                Ok(None)
            }
        })?
    } else {
        builder.finish(state_provider.as_ref(), None)?
    };

    let requests = chain_spec.is_prague_active_at_timestamp(attributes.timestamp()).then_some(execution_result.requests);

    debug!(target: "payload_builder", id = %payload_id, sealed_block_header = ?block.sealed_header(), "sealed built block");

    if is_osaka && block.rlp_length() > MAX_RLP_BLOCK_SIZE {
        return Err(PayloadBuilderError::other(ConsensusError::BlockTooLarge { rlp_length: block.rlp_length(), max_rlp_length: MAX_RLP_BLOCK_SIZE }));
    }

    let block_access_list = block_access_list.map(|bal| bal.split().1);
    let payload = OstiaBuiltPayload::new(Arc::new(block), total_fees, requests, block_access_list)
        // add blob sidecars from the executed txs
        .with_sidecars(blob_sidecars);

    Ok(BuildOutcome::Better { payload, cached_reads })
}

/// Builds the node's payload builder over the pool, the provider and the node's EVM, with the builder settings of the node's command line.
#[derive(Debug, Default, Clone, Copy)]
pub struct OstiaPayloadBuilderBuilder;

impl<Types, Node, Pool, Evm> PayloadBuilderBuilder<Node, Pool, Evm> for OstiaPayloadBuilderBuilder
where
    Types: NodeTypes<ChainSpec: EthereumHardforks, Primitives = OstiaPrimitives, Payload = OstiaEngineTypes>,
    Node: FullNodeTypes<Types = Types>,
    Pool: TransactionPool<Transaction: PoolTransaction<Consensus = OstiaTx>> + Unpin + 'static,
    Evm: ConfigureEvm<Primitives = PrimitivesTy<Types>, NextBlockEnvCtx = NextBlockEnvAttributes> + 'static,
{
    type PayloadBuilder = OstiaPayloadBuilder<Pool, Node::Provider, Evm>;

    async fn build_payload_builder(self, ctx: &BuilderContext<Node>, pool: Pool, evm_config: Evm) -> eyre::Result<Self::PayloadBuilder> {
        let conf = ctx.payload_builder_config();
        let chain = ctx.chain_spec().chain();
        let gas_limit = conf.gas_limit_for(chain);
        let skip_state_root = ctx.config().tree_config().skip_state_root();
        Ok(OstiaPayloadBuilder::new(
            ctx.provider().clone(),
            pool,
            evm_config,
            EthereumBuilderConfig::new().with_gas_limit(gas_limit).with_max_blobs_per_block(conf.max_blobs_per_block()).with_extra_data(conf.extra_data()).with_skip_state_root(skip_state_root),
        ))
    }
}

/// The payload service: reth's basic payload job generator over the node's payload builder.
pub type OstiaPayloadServiceBuilder = BasicPayloadServiceBuilder<OstiaPayloadBuilderBuilder>;

/// The payload service builder of the node.
pub const fn payload_service() -> OstiaPayloadServiceBuilder {
    BasicPayloadServiceBuilder::new(OstiaPayloadBuilderBuilder)
}
