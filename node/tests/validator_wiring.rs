// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The node's validator over a mock provider, inside reth's own pool: what it admits and refuses, what a sweep of the revalidation removes, what happens when the head goes back
//! to an older block, and what the pool announces about the transactions it takes in (the order the validator's book of admitted transactions relies on).

mod common;

use alloy_consensus::{transaction::Recovered, BlockBody, BlockHeader, Header};
use alloy_primitives::{Address, Bytes, TxHash, B256, U256};
use common::*;
use futures_util::{FutureExt, StreamExt};
use ostia_node::{
    node::{
        frame_pool::{FeePolicy, Refusal},
        pool::{OstiaPooledTransaction, OstiaPooledVariant},
        validator::{FrameBook, FrameRefusal, OstiaValidator},
    },
    ChainSettings, FrameTransaction, OstiaBlock, OstiaEvmConfig, OstiaPrimitives, OstiaTx,
};
use reth_chainspec::{Chain, ChainSpec, ChainSpecBuilder};
use reth_primitives_traits::SealedBlock;
use reth_provider::test_utils::{ExtendedAccount, MockEthProvider};
use reth_storage_api::BlockReaderIdExt;
use reth_transaction_pool::{
    blobstore::InMemoryBlobStore,
    error::InvalidPoolTransactionError,
    validate::{EthTransactionValidatorBuilder, TransactionValidationOutcome},
    CanonicalStateUpdate, CoinbaseTipOrdering, FullTransactionEvent, Pool, PoolConfig, PoolTransaction, PoolUpdateKind, TransactionOrigin, TransactionPool, TransactionPoolExt, TransactionValidator,
};
use std::{collections::HashSet, sync::Arc};

/// The block time of the first block of the chain of the tests: after the frame rule set's.
const BLOCK_TIME: u64 = 1_800_000_000;
/// The number of the head the chain of a test starts with.
const HEAD: u64 = 3;
const BALANCE: u64 = 1_000_000_000_000_000_000;
const PRICE: u64 = 100_000_000_000;
const PRICE_BUMP: u128 = 10;
/// `APPROVE(0, 0, 3)`: the code of every sender, which approves its own transaction unconditionally.
const APPROVE: [u8; 7] = [0x60, 0x03, 0x60, 0x00, 0x60, 0x00, 0xaa];

type Provider = MockEthProvider<OstiaPrimitives, ChainSpec>;
type Validator = OstiaValidator<Provider, OstiaEvmConfig>;
type TestPool = Pool<Validator, CoinbaseTipOrdering<OstiaPooledTransaction>, InMemoryBlobStore>;

fn block_on<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(future)
}

/// The sender `i`: a contract account that approves its own transactions.
fn sender(i: u8) -> Address {
    Address::new([0x20 + i; 20])
}

fn account(nonce: u64) -> ExtendedAccount {
    ExtendedAccount::new(nonce, U256::from(BALANCE)).with_bytecode(Bytes::from_static(&APPROVE))
}

fn header(number: u64, parent: B256) -> Header {
    Header {
        number,
        parent_hash: parent,
        timestamp: BLOCK_TIME + number,
        gas_limit: 30_000_000,
        base_fee_per_gas: Some(BASE_FEE),
        beneficiary: COINBASE,
        parent_beacon_block_root: Some(B256::ZERO),
        excess_blob_gas: Some(0),
        blob_gas_used: Some(0),
        ..Default::default()
    }
}

/// A self-verify send from sender `i` at `nonce`, at the price `max_fee` and `priority`, as the pool holds it.
fn send(i: u8, nonce: u64, max_fee: u64, priority: u64) -> OstiaPooledTransaction {
    let raw = encode_priced(sender(i), &[verify(), call(APP, 100_000)], nonce, max_fee, priority);
    let tx = FrameTransaction::from_envelope_bytes(Bytes::from(raw)).unwrap();
    OstiaPooledTransaction::from_pooled(Recovered::new_unchecked(OstiaPooledVariant::Frame(tx), sender(i)))
}

/// The chain of a test: the provider, the pool over the node's validator, and the validator's book.
struct Node {
    provider: Provider,
    pool: TestPool,
    book: Arc<FrameBook>,
}

impl Node {
    /// A chain of blocks `1..=HEAD` (each the child of the one before), and the senders `1..=4` at nonce 1.
    fn new() -> Self {
        let spec = ChainSpecBuilder::mainnet().chain(Chain::from_id(CHAIN_ID)).osaka_activated().build();
        let provider = MockEthProvider::<OstiaPrimitives>::new().with_chain_spec(spec.clone());
        for i in 1..=4 {
            provider.add_account(sender(i), account(nz(1)));
        }
        let mut parent = B256::ZERO;
        for number in 1..=HEAD {
            parent = add_block(&provider, number, parent, Vec::new()).hash();
        }
        let stock = EthTransactionValidatorBuilder::new(provider.clone(), OstiaEvmConfig::new(Arc::new(spec), factory())).build(InMemoryBlobStore::default());
        let settings = ChainSettings { mldsa: Some(ostia_frames::MlDsaSchedule::single(mldsa_settings())), frames: Some(frame_settings()) };
        let validator = OstiaValidator::new(stock, settings, 128 * 1024, FeePolicy::default(), PRICE_BUMP);
        let book = validator.book().clone();
        let pool = Pool::new(validator, CoinbaseTipOrdering::default(), InMemoryBlobStore::default(), PoolConfig::default());
        // The payer rules count the frame transactions the pool holds.
        let view = pool.clone();
        book.set_pool(move || {
            let all = view.all_transactions();
            all.pending.iter().chain(all.queued.iter()).filter_map(|tx| tx.transaction.frame_pending()).collect()
        });
        Self { provider, pool, book }
    }

    fn validate(&self, tx: OstiaPooledTransaction) -> TransactionValidationOutcome<OstiaPooledTransaction> {
        block_on(self.pool.validator().validate_transaction(TransactionOrigin::Local, tx))
    }

    /// One sweep of the revalidation over what the pool holds, as the node's task does it.
    fn sweep(&self) -> Vec<TxHash> {
        let all = self.pool.all_transactions();
        let txs: Vec<_> = all.pending.into_iter().chain(all.queued).collect();
        self.pool.validator().revalidate(&txs)
    }

    /// A new head, the child of the latest block.
    fn new_head(&self) -> SealedBlock<OstiaBlock> {
        let latest = self.provider.latest_header().unwrap().unwrap();
        add_block(&self.provider, latest.number() + 1, latest.hash(), Vec::new())
    }

    fn checked(&self, hash: &TxHash) -> Option<u64> {
        self.book.lock().tracking().get(hash).map(|tracked| tracked.checked)
    }

    fn counts(&self, hash: &TxHash) -> bool {
        self.book.lock().held().iter().any(|pending| pending.hash == *hash)
    }
}

fn add_block(provider: &Provider, number: u64, parent: B256, transactions: Vec<OstiaTx>) -> SealedBlock<OstiaBlock> {
    let block = OstiaBlock::new(header(number, parent), BlockBody { transactions, ..Default::default() });
    let sealed = SealedBlock::seal_slow(block);
    provider.add_block(sealed.hash(), sealed.clone().into_block());
    sealed
}

/// The refusal a validation gave, with whether the pool counts the sender as having sent a bad transaction.
fn refusal(outcome: TransactionValidationOutcome<OstiaPooledTransaction>) -> (Refusal, bool) {
    let TransactionValidationOutcome::Invalid(_, InvalidPoolTransactionError::Other(error)) = outcome else { panic!("expected a refusal of the pool's rules, got {outcome:?}") };
    let bad = error.is_bad_transaction();
    (error.as_any().downcast_ref::<FrameRefusal>().expect("the node's refusal").0.clone(), bad)
}

// ---- T1: the validator over a mock provider ----

#[test]
fn a_valid_send_is_admitted_once_and_checked_at_the_head() {
    let node = Node::new();
    let tx = send(1, nz(1), PRICE, 10);
    let hash = *tx.hash();
    assert!(matches!(node.validate(tx), TransactionValidationOutcome::Valid { .. }));
    assert_eq!(node.book.lock().held().iter().filter(|pending| pending.hash == hash).count(), 1, "counted once");
    assert_eq!(node.checked(&hash), Some(HEAD));
}

#[test]
fn a_send_at_the_wrong_nonce_is_refused_as_a_state_matter_and_leaves_no_record() {
    let node = Node::new();
    let tx = send(1, nz(5), PRICE, 10);
    let hash = *tx.hash();
    let (refusal, bad) = refusal(node.validate(tx));
    assert_eq!(refusal, Refusal::Nonce { have: 5, want: 1 });
    assert!(!bad, "a nonce depends on the chain's state: not a bad transaction");
    assert_eq!(node.checked(&hash), None);
    assert!(!node.counts(&hash));
}

#[test]
fn a_sweep_removes_nothing_when_nothing_changed_and_a_send_whose_senders_nonce_moved() {
    let node = Node::new();
    let tx = send(1, nz(1), PRICE, 10);
    let hash = *tx.hash();
    block_on(node.pool.add_transaction(TransactionOrigin::Local, tx)).expect("the send");
    assert_eq!(node.sweep(), Vec::<TxHash>::new(), "the first sweep, at the head the send was checked at");
    // A child head that changed nothing.
    node.new_head();
    assert_eq!(node.sweep(), Vec::<TxHash>::new());
    assert_eq!(node.checked(&hash), Some(HEAD + 1), "it was found unchanged at the new head");
    // A child head at which the sender's nonce has moved.
    node.provider.add_account(sender(1), account(nz(2)));
    node.new_head();
    assert_eq!(node.sweep(), vec![hash]);
    assert_eq!(node.checked(&hash), None);
}

#[test]
fn a_send_checked_while_the_head_is_behind_the_last_sweep_is_never_refused_as_bad_and_is_held_to_the_head_it_read() {
    let node = Node::new();
    let held = send(1, nz(1), PRICE, 10);
    block_on(node.pool.add_transaction(TransactionOrigin::Local, held)).expect("the first send");
    // The sweep at the head HEAD, then the chain goes back to the block before it.
    assert!(node.sweep().is_empty());
    let top = node.provider.latest_header().unwrap().unwrap();
    assert_eq!(top.number(), HEAD);
    node.provider.blocks.lock().remove(&top.hash());
    node.provider.headers.lock().remove(&top.hash());
    let latest = node.provider.latest_header().unwrap().unwrap();
    assert_eq!(latest.number(), HEAD - 1);
    let tx = send(2, nz(1), PRICE, 10);
    let hash = *tx.hash();
    match node.validate(tx) {
        TransactionValidationOutcome::Invalid(..) => panic!("a send is not refused because the head went back"),
        TransactionValidationOutcome::Valid { .. } => {
            // Recorded: against the head it read, and the next sweep, at that head, looks at everything.
            assert_eq!(node.checked(&hash), Some(HEAD - 1));
            assert!(node.book.lock().sweep_at(&latest).full);
        }
        _ => {
            assert_eq!(node.checked(&hash), None, "not admitted: no record");
            assert!(!node.counts(&hash));
        }
    }
}

#[test]
fn a_block_that_holds_a_send_ends_its_count_as_admitted() {
    let node = Node::new();
    let tx = send(1, nz(1), PRICE, 10);
    let hash = *tx.hash();
    let OstiaTx::Frame(frame) = tx.clone_into_consensus().into_inner() else { unreachable!("a frame transaction") };
    // Admitted, and not (yet) in the pool: the book counts it.
    assert!(matches!(node.validate(tx), TransactionValidationOutcome::Valid { .. }));
    assert!(node.counts(&hash));
    let tip = add_block(&node.provider, HEAD + 1, node.provider.latest_header().unwrap().unwrap().hash(), vec![OstiaTx::Frame(frame)]);
    node.pool.on_canonical_state_change(CanonicalStateUpdate {
        new_tip: &tip,
        pending_block_base_fee: BASE_FEE,
        pending_block_blob_fee: None,
        changed_accounts: Vec::new(),
        mined_transactions: vec![hash],
        update_kind: PoolUpdateKind::Commit,
    });
    assert!(!node.counts(&hash), "it was included: it counts no more");
}

// ---- T2: what the pool announces, in the order the book relies on ----

/// The events the pool has announced so far.
fn drain(events: &mut reth_transaction_pool::AllTransactionsEvents<OstiaPooledTransaction>) -> Vec<FullTransactionEvent<OstiaPooledTransaction>> {
    let mut all = Vec::new();
    while let Some(Some(event)) = events.next().now_or_never() {
        all.push(event);
    }
    all
}

#[test]
fn every_transaction_the_pool_includes_replaces_or_drops_was_first_announced_as_pending_or_queued() {
    let node = Node::new();
    let mut events = node.pool.all_transactions_event_listener();
    let mut all = Vec::new();
    // Taken in, then replaced at both fees 10 percent higher.
    let first = send(1, nz(1), PRICE, 10);
    let first_hash = *first.hash();
    block_on(node.pool.add_transaction(TransactionOrigin::Local, first)).expect("the first send");
    let replacement = send(1, nz(1), PRICE + PRICE / 10, 11);
    let replacement_hash = *replacement.hash();
    block_on(node.pool.add_transaction(TransactionOrigin::Local, replacement)).expect("the replacement");
    assert!(!node.pool.contains(&first_hash) && node.pool.contains(&replacement_hash));
    // Refused by the validator.
    let refused = send(2, nz(7), PRICE, 10);
    let refused_hash = *refused.hash();
    block_on(node.pool.add_transaction(TransactionOrigin::Local, refused)).expect_err("the wrong nonce");
    // Taken in, then removed.
    let removed = send(3, nz(1), PRICE, 10);
    let removed_hash = *removed.hash();
    block_on(node.pool.add_transaction(TransactionOrigin::Local, removed)).expect("a send to remove");
    node.pool.remove_transactions(vec![removed_hash]);
    // Taken in, then included.
    let mined = send(4, nz(1), PRICE, 10);
    let mined_hash = *mined.hash();
    let OstiaTx::Frame(frame) = mined.clone_into_consensus().into_inner() else { unreachable!("a frame transaction") };
    block_on(node.pool.add_transaction(TransactionOrigin::Local, mined)).expect("a send to include");
    let tip = add_block(&node.provider, HEAD + 1, node.provider.latest_header().unwrap().unwrap().hash(), vec![OstiaTx::Frame(frame)]);
    node.pool.on_canonical_state_change(CanonicalStateUpdate {
        new_tip: &tip,
        pending_block_base_fee: BASE_FEE,
        pending_block_blob_fee: None,
        changed_accounts: Vec::new(),
        mined_transactions: vec![mined_hash],
        update_kind: PoolUpdateKind::Commit,
    });
    all.extend(drain(&mut events));

    let mut announced = HashSet::new();
    let mut seen = HashSet::new();
    for event in &all {
        match event {
            FullTransactionEvent::Pending(hash) | FullTransactionEvent::Queued(hash, _) => {
                announced.insert(*hash);
            }
            FullTransactionEvent::Mined { tx_hash, .. } => {
                assert!(announced.contains(tx_hash), "included before it was announced");
                seen.insert(*tx_hash);
            }
            FullTransactionEvent::Discarded(hash) => {
                assert!(announced.contains(hash), "dropped before it was announced");
                seen.insert(*hash);
            }
            FullTransactionEvent::Replaced { transaction, .. } => {
                assert!(announced.contains(transaction.hash()), "replaced before it was announced");
                seen.insert(*transaction.hash());
            }
            FullTransactionEvent::Invalid(hash) => {
                assert!(node.checked(hash).is_none() && !node.counts(hash), "the validator never recorded a transaction the pool calls invalid");
                seen.insert(*hash);
            }
            FullTransactionEvent::Propagated(_) => {}
        }
    }
    // The run did reach each kind of event, so the assertions above were about something.
    for (hash, what) in [(first_hash, "replaced"), (removed_hash, "dropped"), (mined_hash, "included")] {
        assert!(seen.contains(&hash), "no event for the transaction that was {what}");
    }
    assert!(announced.contains(&replacement_hash));
    assert!(!announced.contains(&refused_hash), "a refused transaction is never announced");
    assert!(all.iter().any(|event| matches!(event, FullTransactionEvent::Invalid(hash) if *hash == refused_hash)), "the refusal is announced as invalid");
}
