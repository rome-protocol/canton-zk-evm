// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The node's transaction validator: reth's own for the stock types, and the rules of [`super::frame_pool`] for a type `0x06` transaction.
//!
//! reth's validator checks the sender against EIP-3607 and refuses any sender that has code, which is every sender of a frame transaction, so a frame transaction cannot go
//! through it. This wrapper hands each transaction to the validator that knows its type; the stock types are validated exactly as reth validates them.

use super::{
    frame_pool::{self, AccountView, AdmitError, Env, FeePolicy, Head, Sweep, Pending, Prefix, Refusal, Simulator, StateView, Tracked, Tracking},
    pool::OstiaPooledTransaction,
};
use crate::{
    activation::ChainSettings,
    config::block_env_with_blob_params,
    exec::{
        validate::{simulate_prefix, PrefixPlan, PrefixReport, SimError},
        OstiaTypes,
    },
    frame_factory::FrameEvmFactory,
    frame_tx::FrameTransaction,
    primitives::{OstiaBlock, OstiaTx},
};
use alloy_consensus::{transaction::TxHashRef, BlockHeader, Header, Transaction};
use alloy_primitives::{Address, TxHash, B256, KECCAK256_EMPTY, U256};
use lru::LruCache;
use ostia_frames::Rules;
use evm2::evm::Db;
use reth_chainspec::{ChainSpecProvider, EthChainSpec, EthereumHardforks};
use reth_evm::{database::StateProviderDatabase, ConfigureEvm};
use reth_evm_ethereum::{spec_id_by_timestamp_and_block_number, EvmFactory};
use reth_primitives_traits::{SealedBlock, SealedHeader};
use reth_storage_api::{
    errors::provider::ProviderError, BlockReaderIdExt, ChangeSetReader, EvmStateProvider, StateProvider, StateProviderBox, StateProviderFactory, StorageChangeSetReader,
};
use reth_transaction_pool::{
    error::{InvalidPoolTransactionError, PoolTransactionError},
    validate::{ValidPoolTransaction, ValidTransaction},
    EthTransactionValidator, PoolTransaction, TransactionOrigin, TransactionValidationOutcome, TransactionValidator,
};
use std::{
    any::Any,
    collections::{HashMap, HashSet},
    num::NonZeroUsize,
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant},
};

/// Locks `mutex`. When a thread panicked holding it, the content is taken as it is and the recovery is logged once: what the book keeps is a record the next sweep or admission
/// corrects, and no thread is to stop for it.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| {
        tracing::warn!(target: "txpool", "a thread panicked holding a lock of the frame transaction book: its content is taken as it is");
        mutex.clear_poison();
        poisoned.into_inner()
    })
}

/// How long a transaction the validator admitted is counted as pending before the pool holds it. The pool announces what it holds, takes in, includes or removes (see
/// [`FrameBook::release`]), and the validator also hears of an included block at once: this is the backstop for one thing no event reports, a transaction the pool refuses
/// when it inserts it (a full pool, a price rule of its own). Validation and insertion follow each other at once, so it is short.
const PROVISIONAL_TTL: Duration = Duration::from_secs(2);

/// How many times a validation reads the head again, when a sweep of the revalidation ran at a newer one while it read.
const MAX_HEAD_ATTEMPTS: usize = 3;

/// What one lock covers: the admissions are one at a time, so two transactions that name the same payer cannot both be checked on the same view of the pool, and a sweep of the
/// revalidation takes its copy of the tracking, and applies its result, under it.
#[derive(Default)]
struct Core {
    tracking: Tracking,
    /// The head (its number and hash) of the last sweep of the revalidation.
    last_sweep: Option<(u64, B256)>,
}

/// What the payer rules count and what the revalidation keeps: the frame transactions the pool holds, and those the validator has admitted that the pool does not hold yet.
#[derive(Default)]
pub struct FrameBook {
    core: Mutex<Core>,
    /// The transactions admitted and not yet seen in the pool. Taken for short stretches only, so that the pool's own calls into the validator never wait on a validation.
    admitted: Mutex<HashMap<TxHash, (Instant, Pending)>>,
    pool: OnceLock<Box<dyn Fn() -> Vec<Pending> + Send + Sync>>,
    /// Notified at each new head: the revalidation task runs then.
    pub head_changed: tokio::sync::Notify,
}

/// The book, locked for one admission or one sweep.
pub struct BookGuard<'a> {
    book: &'a FrameBook,
    core: MutexGuard<'a, Core>,
}

impl FrameBook {
    /// Gives the book the view of the pool's frame transactions (set once, when the pool is built).
    pub fn set_pool(&self, view: impl Fn() -> Vec<Pending> + Send + Sync + 'static) {
        let _ = self.pool.set(Box::new(view));
    }

    /// Locks the book for one admission or one sweep.
    pub fn lock(&self) -> BookGuard<'_> {
        BookGuard { book: self, core: locked(&self.core) }
    }

    /// The transaction is no longer counted as admitted and not yet held: the pool holds it now (its own view counts it), it was included, replaced or dropped, or the pool
    /// refused it.
    pub fn release(&self, hash: &TxHash) {
        locked(&self.admitted).remove(hash);
    }
}

impl BookGuard<'_> {
    /// The frame transactions the pool holds, and the ones admitted that it does not hold yet.
    pub fn held(&mut self) -> Vec<Pending> {
        let in_pool = self.book.pool.get().map(|view| view()).unwrap_or_default();
        let hashes: HashSet<TxHash> = in_pool.iter().map(|p| p.hash).collect();
        let mut admitted = locked(&self.book.admitted);
        admitted.retain(|hash, (since, _)| !hashes.contains(hash) && since.elapsed() < PROVISIONAL_TTL);
        in_pool.into_iter().chain(admitted.values().map(|(_, pending)| *pending)).collect()
    }

    /// Records what an admission took: the transaction counts as pending from now, and the revalidation keeps what it read.
    pub fn record(&mut self, pending: Pending, tracked: Tracked) {
        locked(&self.book.admitted).insert(pending.hash, (Instant::now(), pending));
        self.core.tracking.insert(pending.hash, tracked);
    }

    /// What the book keeps for the revalidation.
    pub fn tracking(&mut self) -> &mut Tracking {
        &mut self.core.tracking
    }

    /// Whether a sweep of the revalidation ran at a newer head than `number`: an admission that read an older head must read again.
    pub fn newer_sweep_than(&self, number: u64) -> bool {
        self.core.last_sweep.is_some_and(|(last, _)| last > number)
    }

    /// What the sweep at `head` looks at: everything when it is not the child of the head of the last sweep (or the same head), or when there was none.
    pub fn sweep_at(&self, head: &SealedHeader) -> Sweep {
        match self.core.last_sweep {
            None => Sweep { full: true, previous: None },
            Some((number, hash)) => Sweep { full: !(head.hash() == hash || (head.number() == number + 1 && head.parent_hash() == hash)), previous: Some(number) },
        }
    }

    /// The sweep at `head`, which ran on `swept` (a copy of the tracking taken before it) and looked at `looked_at`, is applied if `latest`, the hash of the chain's head now, is
    /// `head`'s: what it kept or dropped of the transactions it looked at is written back, and `finish_sweep` runs over the transactions held now. Otherwise nothing changes and
    /// the result is `false`. A transaction an admission recorded while the sweep ran is not one it looked at, so its record stays.
    pub fn apply_sweep(&mut self, head: &SealedHeader, latest: B256, swept: Tracking, looked_at: &[TxHash]) -> bool {
        if latest != head.hash() {
            return false;
        }
        for hash in looked_at {
            match swept.get(hash) {
                Some(tracked) => self.core.tracking.insert(*hash, tracked.clone()),
                None => self.core.tracking.remove(hash),
            }
        }
        let held: HashSet<TxHash> = self.held().iter().map(|pending| pending.hash).collect();
        self.finish_sweep(head, &held);
        true
    }

    /// The sweep at `head` is done: transactions the pool no longer holds (and that are not admitted and on their way in) are forgotten.
    pub fn finish_sweep(&mut self, head: &SealedHeader, in_pool: &HashSet<TxHash>) {
        self.core.last_sweep = Some((head.number(), head.hash()));
        let admitted = locked(&self.book.admitted);
        self.core.tracking.retain(|hash| in_pool.contains(hash) || admitted.contains_key(hash));
    }
}

/// What the pool found when it verified the claims of a transaction, kept for one rule set: a transaction sent again is answered without a second verification. The table is
/// bounded (the least recently used verdict goes first) and holds the verdicts of one rule set, so a change of the rule set empties it and it never answers for another.
pub struct Verdicts(Mutex<Table>);

struct Table {
    rev: Option<u32>,
    kept: LruCache<TxHash, Result<(), Refusal>>,
}

impl Verdicts {
    /// A table of `capacity` verdicts (at least one).
    pub fn new(capacity: usize) -> Self {
        Self(Mutex::new(Table { rev: None, kept: LruCache::new(NonZeroUsize::new(capacity.max(1)).expect("the capacity is at least one")) }))
    }

    /// Keeps `verdict` (the transaction's claims hold, or the refusal they earn) for the rule set `rev`; the verdicts of another rule set are forgotten.
    pub fn put(&self, hash: TxHash, rev: u32, verdict: Result<(), Refusal>) {
        let mut table = locked(&self.0);
        if table.rev != Some(rev) {
            table.kept.clear();
            table.rev = Some(rev);
        }
        table.kept.put(hash, verdict);
    }

    /// The claims of `tx` under `rules`, as [`frame_pool::check_claims`] answers: from the table when it holds the verdict for this rule set (nothing is verified, so the
    /// count is 0), else verified here, outside the lock, and kept (which empties the table of another rule set's verdicts).
    pub fn check(&self, tx: &FrameTransaction, rules: &Rules) -> Result<usize, Refusal> {
        let (hash, rev) = (tx.tx_hash(), rules.entry.rev);
        let kept = {
            let mut table = locked(&self.0);
            if table.rev == Some(rev) { table.kept.get(&hash).cloned() } else { None }
        };
        if let Some(verdict) = kept {
            return verdict.map(|()| 0);
        }
        let verdict = frame_pool::check_claims(tx, rules);
        self.put(hash, rev, verdict.clone().map(|_| ()));
        verdict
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

/// The state of the head the validation pinned, as the pool's rules read it.
struct Pinned<'a>(&'a dyn StateProvider);

impl StateView for Pinned<'_> {
    type Error = ProviderError;

    fn account(&self, address: Address) -> Result<AccountView, ProviderError> {
        Ok(self.0.basic_account(&address)?.map_or_else(AccountView::default, |account| AccountView {
            nonce: account.nonce,
            balance: account.balance,
            has_code: account.bytecode_hash.is_some_and(|hash| hash != KECCAK256_EMPTY),
            code_hash: account.bytecode_hash,
        }))
    }

    fn storage(&self, address: Address, slot: U256) -> Result<U256, ProviderError> {
        Ok(self.0.storage(address, B256::from(slot.to_be_bytes::<32>()))?.unwrap_or_default())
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
    verdicts: Verdicts,
}

impl<Client, Evm> std::fmt::Debug for OstiaValidator<Client, Evm> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OstiaValidator").field("settings", &self.settings).field("max_tx_input_bytes", &self.max_tx_input_bytes).finish_non_exhaustive()
    }
}

impl<Client, Evm> OstiaValidator<Client, Evm> {
    /// `policy` is the node's `--txpool.minimum-priority-fee` and `--rpc.txfeecap`, `price_bump` the pool's replacement bump in percent, and `verdicts` how many verdicts on
    /// claims are kept (the pool's `--txpool.pending-max-count`).
    pub fn new(
        stock: EthTransactionValidator<Client, OstiaPooledTransaction, Evm>,
        settings: ChainSettings,
        max_tx_input_bytes: usize,
        policy: FeePolicy,
        price_bump: u128,
        verdicts: usize,
    ) -> Self {
        let factory = FrameEvmFactory::from_schedule(settings.mldsa, settings.slhdsa).with_frames(settings.frames);
        Self { stock, settings, max_tx_input_bytes, policy, price_bump, factory, book: Arc::default(), verdicts: Verdicts::new(verdicts) }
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
    fn simulate(&self, tx: &FrameTransaction, prefix: &Prefix) -> Result<PrefixReport, SimError> {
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
        // The pool checks the claims before it simulates, once for the transaction.
        let plan = PrefixPlan { sender: tx.sender(), payer: prefix.payer, deploy: prefix.deploy_frame, expiry: prefix.expiry_frame, len: prefix.len, claims_verified: true };
        simulate_prefix(&mut evm, tx, plan)
    }
}

impl<Client, Evm> OstiaValidator<Client, Evm>
where
    Client: ChainSpecProvider<ChainSpec: EthChainSpec + EthereumHardforks> + StateProviderFactory + BlockReaderIdExt<Header = alloy_consensus::Header> + ChangeSetReader + StorageChangeSetReader,
    Evm: ConfigureEvm,
{
    /// The sealed header of the latest block and the state at that header's hash: one head for everything a check reads.
    fn pinned(&self) -> Result<(SealedHeader, StateProviderBox), ProviderError> {
        let client = self.stock.client();
        let header = client.latest_header()?.ok_or(ProviderError::HeaderNotFound(alloy_eips::BlockHashOrNumber::Number(0)))?;
        let state = client.state_by_block_hash(header.hash())?;
        Ok((header, state))
    }

    /// The accounts whose state the block `head` changed (an account, or a slot of its storage), when they can be read and the block is still the chain's block of that number.
    fn changed_by(&self, head: &SealedHeader) -> Option<HashSet<Address>> {
        let client = self.stock.client();
        let number = head.number();
        let mut changed: HashSet<Address> = client.account_block_changeset(number).ok()?.into_iter().map(|account| account.address).collect();
        changed.extend(client.storage_changeset(number).ok()?.into_iter().map(|(key, _)| key.address()));
        (client.block_hash(number).ok()? == Some(head.hash())).then_some(changed)
    }

    /// The pool's answer to a transaction its rules refused, or whose check could not run.
    fn failed(transaction: OstiaPooledTransaction, refusal: AdmitError<ProviderError>) -> TransactionValidationOutcome<OstiaPooledTransaction> {
        let hash = *transaction.hash();
        match refusal {
            AdmitError::Refused(refusal) => TransactionValidationOutcome::Invalid(transaction, InvalidPoolTransactionError::Other(Box::new(FrameRefusal(refusal)))),
            AdmitError::State(e) => TransactionValidationOutcome::Error(hash, Box::new(e)),
            AdmitError::Simulation(text) => TransactionValidationOutcome::Error(hash, Box::new(std::io::Error::other(text))),
        }
    }

    /// A type `0x06` transaction through the frame rules, over the latest block and its state: the checks up to the sender's nonce first, with no lock, and then the whole
    /// admission under the book's lock, which takes the verdicts on the claims from the table the first part filled.
    fn validate_frame(&self, origin: TransactionOrigin, mut transaction: OstiaPooledTransaction) -> TransactionValidationOutcome<OstiaPooledTransaction> {
        let hash = *transaction.hash();
        let error = |e: ProviderError| TransactionValidationOutcome::Error(hash, Box::new(e));
        let OstiaTx::Frame(frame) = transaction.consensus_ref().into_inner().clone() else {
            unreachable!("only a type 0x06 transaction is validated here")
        };
        // The cheap checks first, on the head as it is now and with no view of the pool: a transaction that fails one never waits for the lock.
        {
            let (header, state) = match self.pinned() {
                Ok(pinned) => pinned,
                Err(e) => return error(e),
            };
            let evm_state = (&state).into_evm_state_provider();
            let sim = StateSim { validator: self, state: &evm_state, header: header.header() };
            let early = Env {
                head: Head { number: header.number(), timestamp: header.timestamp(), base_fee: header.base_fee_per_gas().unwrap_or_default(), gas_limit: header.gas_limit() },
                settings: &self.settings,
                chain_id: self.stock.chain_id(),
                max_size: self.max_tx_input_bytes,
                price_bump: self.price_bump,
                policy: self.policy,
                local: origin.is_local(),
                state: &Pinned(state.as_ref()),
                sim: &sim,
                pending: &[],
                changed: None,
                verdicts: Some(&self.verdicts),
            };
            if let Err(refusal) = frame_pool::precheck(&frame, &early) {
                return Self::failed(transaction, refusal);
            }
        }
        // One lock for the check and the record of what it admits.
        let mut book = self.book.lock();
        for _ in 0..MAX_HEAD_ATTEMPTS {
            let (header, state) = match self.pinned() {
                Ok(pinned) => pinned,
                Err(e) => return error(e),
            };
            // A sweep that ran at a newer head than this one has not seen this transaction: read the head again.
            if book.newer_sweep_than(header.number()) {
                continue;
            }
            let head = Head { number: header.number(), timestamp: header.timestamp(), base_fee: header.base_fee_per_gas().unwrap_or_default(), gas_limit: header.gas_limit() };
            let evm_state = (&state).into_evm_state_provider();
            let sim = StateSim { validator: self, state: &evm_state, header: header.header() };
            let pending = book.held();
            let env = Env {
                head,
                settings: &self.settings,
                chain_id: self.stock.chain_id(),
                max_size: self.max_tx_input_bytes,
                price_bump: self.price_bump,
                policy: self.policy,
                local: origin.is_local(),
                state: &Pinned(state.as_ref()),
                sim: &sim,
                pending: &pending,
                changed: None,
                verdicts: Some(&self.verdicts),
            };
            return match frame_pool::admit(&frame, &env) {
                Ok(admission) => {
                    book.record(Pending::of(&frame, admission.prefix.payer), Tracked::of(&admission, head.number));
                    transaction.set_payer(admission.prefix.payer);
                    // The pool compares a sender's balance with the cost of the sender's transactions, now and at each new head: the balance given is the sender's. A sender
                    // that pays for itself costs `max_fee` and the value; a sponsored one costs its sender only the value (the sponsor's `max_fee` was checked above).
                    if admission.prefix.payer != frame.sender() {
                        transaction.set_cost(Transaction::value(&frame));
                    }
                    TransactionValidationOutcome::Valid {
                        balance: admission.deps.sender.balance,
                        state_nonce: admission.deps.sender.nonce,
                        bytecode_hash: admission.deps.sender.code_hash,
                        transaction: ValidTransaction::Valid(transaction),
                        // Ostia has no public mempool: nothing is announced to a peer.
                        propagate: false,
                        authorities: None,
                    }
                }
                Err(refusal) => Self::failed(transaction, refusal),
            };
        }
        TransactionValidationOutcome::Error(hash, Box::new(std::io::Error::other("the head moved while the transaction was checked: send it again")))
    }

    /// The frame transactions among `txs` (what the pool holds) that no longer satisfy the pool's rules at the latest head, as the hashes to remove. See
    /// [`frame_pool::revalidate`]: a transaction the head did not touch is not simulated again, and none has its claims verified again under the rule set they held under.
    ///
    /// The book is locked to pin the head and copy what it keeps, and again to apply the result: the reads and the simulations run on the copy, so an admission does not wait for
    /// them. The result is applied only if the head is still the one the sweep ran at ([`BookGuard::apply_sweep`]); otherwise nothing changes and the next sweep runs.
    pub fn revalidate(&self, txs: &[Arc<ValidPoolTransaction<OstiaPooledTransaction>>]) -> Vec<TxHash> {
        let (header, state, sweep, mut tracking) = {
            let mut book = self.book.lock();
            // A state that cannot be read leaves the pool as it is.
            let Ok((header, state)) = self.pinned().inspect_err(|e| tracing::warn!(target: "txpool", %e, "the head or its state could not be read: the frame transactions are not checked")) else {
                return Vec::new();
            };
            let sweep = book.sweep_at(&header);
            (header, state, sweep, book.tracking().clone())
        };
        let mut frames: Vec<_> = txs.iter().filter_map(|tx| match tx.transaction.consensus_ref().into_inner() {
            OstiaTx::Frame(frame) => Some((tx.timestamp, *tx.hash(), frame.clone())),
            OstiaTx::Eth(_) => None,
        }).collect();
        let changed = if sweep.full { None } else { self.changed_by(&header) };
        // The oldest first: when a payer can no longer cover them all, the later ones go.
        frames.sort_by_key(|(since, ..)| *since);
        let head = Head { number: header.number(), timestamp: header.timestamp(), base_fee: header.base_fee_per_gas().unwrap_or_default(), gas_limit: header.gas_limit() };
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
            state: &Pinned(state.as_ref()),
            sim: &sim,
            pending: &[],
            changed: changed.as_ref(),
            verdicts: Some(&self.verdicts),
        };
        let outcome = frame_pool::revalidate(&transactions, &mut tracking, sweep, &env);
        let looked_at: Vec<TxHash> = frames.iter().map(|(_, hash, _)| *hash).collect();
        let applied = {
            let mut book = self.book.lock();
            let Some(latest) = self.stock.client().latest_header().inspect_err(|e| tracing::warn!(target: "txpool", %e, "the head could not be read: the sweep is not applied")).ok().flatten() else {
                return Vec::new();
            };
            book.apply_sweep(&header, latest.hash(), tracking, &looked_at)
        };
        if !applied {
            tracing::debug!(target: "txpool", number = header.number(), "the head moved while the frame transactions were checked: the result is dropped");
            return Vec::new();
        }
        outcome
            .removed
            .into_iter()
            .map(|(index, refusal)| {
                tracing::debug!(target: "txpool", hash = ?frames[index].1, %refusal, "dropping a frame transaction that no longer satisfies the pool's rules");
                self.book.release(&frames[index].1);
                frames[index].1
            })
            .collect()
    }
}

impl<Client, Evm> TransactionValidator for OstiaValidator<Client, Evm>
where
    Client: ChainSpecProvider<ChainSpec: EthChainSpec + EthereumHardforks> + StateProviderFactory + BlockReaderIdExt<Header = alloy_consensus::Header> + ChangeSetReader + StorageChangeSetReader,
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
        // A transaction of this block is no longer one that is admitted and waiting: whether the revalidation ran in between or not, it must not count again.
        for tx in new_tip_block.body().transactions() {
            self.book.release(tx.tx_hash());
        }
        // The frame transactions that depend on what this block changed are checked again.
        self.book.head_changed.notify_one();
    }
}
