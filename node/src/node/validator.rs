// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The node's transaction validator: reth's own for the stock types, and the rules of [`super::frame_pool`] for a type `0x06` transaction.
//!
//! reth's validator checks the sender against EIP-3607 and refuses any sender that has code, which is every sender of a frame transaction, so a frame transaction cannot go
//! through it. This wrapper hands each transaction to the validator that knows its type; the stock types are validated exactly as reth validates them.

use super::{
    frame_pool::{self, AccountView, AdmitError, Env, FeePolicy, Head, Pending, Prefix, Refusal, SimFailure, Simulator, StateView},
    pool::OstiaPooledTransaction,
};
use crate::{
    activation::ChainSettings,
    config::block_env_with_blob_params,
    exec::{
        validate::{simulate_prefix, PrefixPlan, SimError},
        OstiaTypes,
    },
    frame_factory::FrameEvmFactory,
    frame_tx::FrameTransaction,
    primitives::{OstiaBlock, OstiaTx},
};
use alloy_consensus::{BlockHeader, Header, Transaction};
use alloy_primitives::{Address, TxHash, KECCAK256_EMPTY};
use evm2::evm::Db;
use reth_chainspec::{ChainSpecProvider, EthChainSpec, EthereumHardforks};
use reth_evm::{database::StateProviderDatabase, ConfigureEvm};
use reth_evm_ethereum::{spec_id_by_timestamp_and_block_number, EvmFactory};
use reth_primitives_traits::SealedBlock;
use reth_storage_api::{errors::provider::ProviderError, BlockReaderIdExt, EvmStateProvider, StateProvider, StateProviderFactory};
use reth_transaction_pool::{
    error::{InvalidPoolTransactionError, PoolTransactionError},
    validate::{ValidPoolTransaction, ValidTransaction},
    EthTransactionValidator, PoolTransaction, TransactionOrigin, TransactionValidationOutcome, TransactionValidator,
};
use std::{
    any::Any,
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

/// How long a transaction the validator admitted is counted as pending before the pool holds it (a transaction the pool then refuses, for its own price rule, is forgotten
/// after this).
const PROVISIONAL_TTL: Duration = Duration::from_secs(10);

/// What the payer rules count: the frame transactions the pool holds, and those the validator has admitted that the pool does not hold yet. One lock covers a check and the
/// record of what it admitted, so two transactions that name the same payer cannot both pass on the same view of the pool.
#[derive(Default)]
pub struct FrameBook {
    admitted: Mutex<HashMap<TxHash, (Instant, Pending)>>,
    pool: OnceLock<Box<dyn Fn() -> Vec<Pending> + Send + Sync>>,
    /// Notified at each new head: the revalidation task runs then.
    pub head_changed: tokio::sync::Notify,
}

impl std::fmt::Debug for FrameBook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrameBook").finish_non_exhaustive()
    }
}

impl FrameBook {
    /// Gives the book the view of the pool's frame transactions (set once, when the pool is built).
    pub fn set_pool(&self, view: impl Fn() -> Vec<Pending> + Send + Sync + 'static) {
        let _ = self.pool.set(Box::new(view));
    }

    /// The frame transactions the pool holds, and the ones admitted that it does not hold yet.
    fn held(&self, admitted: &mut HashMap<TxHash, (Instant, Pending)>) -> Vec<Pending> {
        let in_pool = self.pool.get().map(|view| view()).unwrap_or_default();
        let hashes: HashSet<TxHash> = in_pool.iter().map(|p| p.hash).collect();
        admitted.retain(|hash, (since, _)| !hashes.contains(hash) && since.elapsed() < PROVISIONAL_TTL);
        in_pool.into_iter().chain(admitted.values().map(|(_, pending)| *pending)).collect()
    }
}

/// The pool's refusal of a frame transaction, as the pool's own error.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct FrameRefusal(pub Refusal);

impl PoolTransactionError for FrameRefusal {
    /// A refusal on the rules of the transaction itself is a bad transaction; one that depends on the chain's state (a nonce, a balance, the block time) is not.
    fn is_bad_transaction(&self) -> bool {
        matches!(
            self.0,
            Refusal::Static(_) | Refusal::Prefix(_) | Refusal::VerifyGas { .. } | Refusal::ClaimFails { .. } | Refusal::ProofVerifierNotProtocol { .. } | Refusal::ChainId { .. }
        )
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The latest state as the pool's rules read it.
struct Latest<'a>(&'a dyn StateProvider);

impl StateView for Latest<'_> {
    type Error = ProviderError;

    fn account(&self, address: Address) -> Result<AccountView, ProviderError> {
        Ok(self.0.basic_account(&address)?.map_or_else(AccountView::default, |account| AccountView {
            nonce: account.nonce,
            balance: account.balance,
            has_code: account.bytecode_hash.is_some_and(|hash| hash != KECCAK256_EMPTY),
            code_hash: account.bytecode_hash,
        }))
    }
}

/// reth's validator for the stock types and the frame rules for type `0x06`.
pub struct OstiaValidator<Client, Evm> {
    stock: EthTransactionValidator<Client, OstiaPooledTransaction, Evm>,
    settings: ChainSettings,
    max_tx_input_bytes: usize,
    policy: FeePolicy,
    price_bump: u128,
    factory: FrameEvmFactory,
    book: Arc<FrameBook>,
}

impl<Client, Evm> std::fmt::Debug for OstiaValidator<Client, Evm> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OstiaValidator").field("settings", &self.settings).field("max_tx_input_bytes", &self.max_tx_input_bytes).finish_non_exhaustive()
    }
}

impl<Client, Evm> OstiaValidator<Client, Evm> {
    /// `policy` is the node's `--txpool.minimum-priority-fee` and `--rpc.txfeecap`, and `price_bump` the pool's replacement bump in percent.
    pub fn new(stock: EthTransactionValidator<Client, OstiaPooledTransaction, Evm>, settings: ChainSettings, max_tx_input_bytes: usize, policy: FeePolicy, price_bump: u128) -> Self {
        let factory = FrameEvmFactory::new(settings.mldsa).with_frames(settings.frames);
        Self { stock, settings, max_tx_input_bytes, policy, price_bump, factory, book: Arc::default() }
    }

    /// The book of the payer rules: the pool's view is given to it once the pool exists, and its notifier wakes the revalidation task.
    pub fn book(&self) -> &Arc<FrameBook> {
        &self.book
    }
}

/// The simulation of a prefix on a state and a head.
struct StateSim<'a, Client, Evm> {
    validator: &'a OstiaValidator<Client, Evm>,
    state: &'a dyn EvmStateProvider,
    header: &'a Header,
}

impl<Client, Evm> Simulator for StateSim<'_, Client, Evm>
where
    Client: ChainSpecProvider<ChainSpec: EthChainSpec + EthereumHardforks>,
{
    fn simulate(&self, tx: &FrameTransaction, prefix: &Prefix) -> Result<(), SimFailure> {
        let factory = &self.validator.factory;
        let chain_spec = self.validator.stock.client().chain_spec();
        let spec = spec_id_by_timestamp_and_block_number(chain_spec.as_ref(), self.header.timestamp, self.header.number);
        let blob_params = chain_spec.blob_params_at_timestamp(self.header.timestamp);
        let block = factory.block_env(block_env_with_blob_params(self.header, blob_params));
        let version = factory.version(spec, self.validator.stock.chain_id());
        let config = factory.execution_config(factory.spec_id(spec), version);
        let db = Db::new(StateProviderDatabase::new(self.state));
        let mut evm = evm2::Evm::<OstiaTypes>::new_with_execution_config(config, factory.spec_id(spec), block, factory.tx_registry(spec), db, factory.precompiles(spec));
        factory.configure_evm(&mut evm);
        let plan = PrefixPlan { sender: tx.sender(), payer: prefix.payer, deploy: prefix.deploy_frame, expiry: prefix.expiry_frame };
        simulate_prefix(&mut evm, tx, plan).map_err(|e| match e {
            SimError::Trace(violation) => SimFailure::Refused(Refusal::Trace(violation)),
            SimError::Prefix(text) => SimFailure::Refused(Refusal::PrefixFails(text)),
            SimError::Internal(text) => SimFailure::Internal(text),
        })
    }
}

impl<Client, Evm> OstiaValidator<Client, Evm>
where
    Client: ChainSpecProvider<ChainSpec: EthChainSpec + EthereumHardforks> + StateProviderFactory + BlockReaderIdExt<Header = alloy_consensus::Header>,
    Evm: ConfigureEvm,
{
    /// A type `0x06` transaction through the frame rules, over the latest state and the latest block.
    fn validate_frame(&self, origin: TransactionOrigin, mut transaction: OstiaPooledTransaction) -> TransactionValidationOutcome<OstiaPooledTransaction> {
        let hash = *transaction.hash();
        let error = |e: ProviderError| TransactionValidationOutcome::Error(hash, Box::new(e));
        let OstiaTx::Frame(frame) = transaction.consensus_ref().into_inner().clone() else {
            unreachable!("only a type 0x06 transaction is validated here")
        };
        let state = match self.stock.client().latest() {
            Ok(state) => state,
            Err(e) => return error(e),
        };
        let header = match self.stock.client().latest_header() {
            Ok(Some(header)) => header,
            Ok(None) => return error(ProviderError::HeaderNotFound(alloy_eips::BlockHashOrNumber::Number(0))),
            Err(e) => return error(e),
        };
        let head = Head { timestamp: header.timestamp(), base_fee: header.base_fee_per_gas().unwrap_or_default(), gas_limit: header.gas_limit() };
        let evm_state = (&state).into_evm_state_provider();
        let sim = StateSim { validator: self, state: &evm_state, header: header.header() };
        // One lock for the check and the record of what it admits.
        let mut admitted = self.book.admitted.lock().expect("the lock is never held across a panic");
        let pending = self.book.held(&mut admitted);
        let env = Env {
            head,
            settings: &self.settings,
            chain_id: self.stock.chain_id(),
            max_size: self.max_tx_input_bytes,
            price_bump: self.price_bump,
            policy: self.policy,
            local: origin.is_local(),
            state: &Latest(state.as_ref()),
            sim: &sim,
            pending: &pending,
        };
        match frame_pool::admit(&frame, &env) {
            Ok(admission) => {
                admitted.insert(hash, (Instant::now(), Pending::of(&frame, admission.prefix.payer)));
                transaction.set_payer(admission.prefix.payer);
                // The pool compares a sender's balance with the cost of the sender's transactions, now and at each new head: the balance given is the sender's. A sender
                // that pays for itself costs `max_fee` and the value; a sponsored one costs its sender only the value (the sponsor's `max_fee` was checked above).
                if admission.prefix.payer != frame.sender() {
                    transaction.set_cost(Transaction::value(&frame));
                }
                TransactionValidationOutcome::Valid {
                    balance: admission.sender_balance,
                    state_nonce: admission.sender_nonce,
                    bytecode_hash: admission.sender_code_hash,
                    transaction: ValidTransaction::Valid(transaction),
                    // Ostia has no public mempool: nothing is announced to a peer.
                    propagate: false,
                    authorities: None,
                }
            }
            Err(AdmitError::Refused(refusal)) => TransactionValidationOutcome::Invalid(transaction, InvalidPoolTransactionError::Other(Box::new(FrameRefusal(refusal)))),
            Err(AdmitError::State(e)) => error(e),
            Err(AdmitError::Simulation(text)) => TransactionValidationOutcome::Error(hash, Box::new(std::io::Error::other(text))),
        }
    }

    /// The frame transactions among `txs` (what the pool holds) that no longer satisfy the pool's rules at the latest head, as the hashes to remove. The state is the latest one,
    /// so a block that was just imported is the state of the check.
    pub fn revalidate(&self, txs: &[Arc<ValidPoolTransaction<OstiaPooledTransaction>>]) -> Vec<TxHash> {
        let mut frames: Vec<_> = txs.iter().filter_map(|tx| match tx.transaction.consensus_ref().into_inner() {
            OstiaTx::Frame(frame) => Some((tx.timestamp, *tx.hash(), frame.clone())),
            OstiaTx::Eth(_) => None,
        }).collect();
        if frames.is_empty() {
            return Vec::new();
        }
        // The oldest first: when a payer can no longer cover them all, the later ones go.
        frames.sort_by_key(|(since, ..)| *since);
        let (Ok(state), Ok(Some(header))) = (self.stock.client().latest(), self.stock.client().latest_header()) else { return Vec::new() };
        let head = Head { timestamp: header.timestamp(), base_fee: header.base_fee_per_gas().unwrap_or_default(), gas_limit: header.gas_limit() };
        let evm_state = (&state).into_evm_state_provider();
        let sim = StateSim { validator: self, state: &evm_state, header: header.header() };
        let transactions: Vec<FrameTransaction> = frames.iter().map(|(.., frame)| frame.clone()).collect();
        let env = Env {
            head,
            settings: &self.settings,
            chain_id: self.stock.chain_id(),
            max_size: self.max_tx_input_bytes,
            price_bump: self.price_bump,
            policy: FeePolicy::default(),
            local: false,
            state: &Latest(state.as_ref()),
            sim: &sim,
            pending: &[],
        };
        frame_pool::revalidate(&transactions, &env)
            .into_iter()
            .map(|(index, refusal)| {
                tracing::debug!(target: "txpool", hash = ?frames[index].1, %refusal, "dropping a frame transaction that no longer satisfies the pool's rules");
                frames[index].1
            })
            .collect()
    }
}

impl<Client, Evm> TransactionValidator for OstiaValidator<Client, Evm>
where
    Client: ChainSpecProvider<ChainSpec: EthChainSpec + EthereumHardforks> + StateProviderFactory + BlockReaderIdExt<Header = alloy_consensus::Header>,
    Evm: ConfigureEvm<Primitives = crate::primitives::OstiaPrimitives>,
{
    type Transaction = OstiaPooledTransaction;
    type Block = OstiaBlock;

    async fn validate_transaction(&self, origin: TransactionOrigin, transaction: Self::Transaction) -> TransactionValidationOutcome<Self::Transaction> {
        if transaction.is_frame() {
            self.validate_frame(origin, transaction)
        } else {
            self.stock.validate_transaction(origin, transaction).await
        }
    }

    async fn validate_transactions(
        &self,
        transactions: impl IntoIterator<Item = (TransactionOrigin, Self::Transaction), IntoIter: Send> + Send,
    ) -> Vec<TransactionValidationOutcome<Self::Transaction>> {
        let transactions: Vec<_> = transactions.into_iter().collect();
        if transactions.iter().all(|(_, tx)| !tx.is_frame()) {
            // The stock batch shares one state provider across the transactions.
            return self.stock.validate_transactions(transactions).await;
        }
        let mut outcomes = Vec::with_capacity(transactions.len());
        for (origin, transaction) in transactions {
            outcomes.push(self.validate_transaction(origin, transaction).await);
        }
        outcomes
    }

    fn on_new_head_block(&self, new_tip_block: &SealedBlock<Self::Block>) {
        self.stock.on_new_head_block(new_tip_block);
        // The frame transactions that depend on what this block changed are checked again.
        self.book.head_changed.notify_one();
    }
}
