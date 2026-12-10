// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The replacement of a pending frame transaction, through reth's own pool over the node's pooled transaction (EIP-8141, "Replacement and Eviction"): a transaction at the same
//! sender and nonce takes the place of the pending one only if it raises both `max_fee` and `max_priority_fee_per_gas` by the price bump. reth's own comparison is of
//! `max_fee_per_gas`, which for a frame transaction is `max_fee` over its reservation; the node compares the totals.

mod common;

use alloy_consensus::transaction::Recovered;
use alloy_primitives::{Address, Bytes, B256, U256};
use common::*;
use ostia_node::{
    node::{
        pool::{OstiaPooledTransaction, OstiaPooledVariant},
    },
    FrameTransaction, OstiaBlock,
};
use reth_transaction_pool::{
    blobstore::InMemoryBlobStore,
    error::PoolErrorKind,
    validate::{TransactionValidationOutcome, ValidTransaction},
    CoinbaseTipOrdering, Pool, PoolConfig, PoolTransaction, TransactionOrigin, TransactionPool, TransactionValidator,
};

/// A validator that takes every transaction: the sender has code and a large balance, and its nonce is the transaction's.
#[derive(Debug, Clone)]
struct TakesAll;

impl TransactionValidator for TakesAll {
    type Transaction = OstiaPooledTransaction;
    type Block = OstiaBlock;

    async fn validate_transaction(&self, _origin: TransactionOrigin, transaction: Self::Transaction) -> TransactionValidationOutcome<Self::Transaction> {
        TransactionValidationOutcome::Valid {
            balance: U256::MAX,
            state_nonce: alloy_consensus::Transaction::nonce(&transaction),
            bytecode_hash: Some(B256::repeat_byte(9)),
            transaction: ValidTransaction::Valid(transaction),
            propagate: false,
            authorities: None,
        }
    }
}

fn pooled(sender: Address, frames: &[F], max_fee: u64, priority: u64) -> OstiaPooledTransaction {
    let tx = FrameTransaction::from_envelope_bytes(Bytes::from(encode_priced(sender, frames, nz(1), max_fee, priority))).unwrap();
    OstiaPooledTransaction::from_pooled(Recovered::new_unchecked(OstiaPooledVariant::Frame(tx), sender))
}

fn pool() -> Pool<TakesAll, CoinbaseTipOrdering<OstiaPooledTransaction>, InMemoryBlobStore> {
    Pool::new(TakesAll, CoinbaseTipOrdering::default(), InMemoryBlobStore::default(), PoolConfig::default())
}

fn run<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(future)
}

const FEE: u64 = 100_000_000_000;

fn frames(app_limit: u64) -> Vec<F> {
    vec![verify(), call(APP, app_limit)]
}

#[test]
fn ar36_replace_10_percent_in_the_pool_takes_the_place_of_the_pending_transaction() {
    run(async {
        let pool = pool();
        let old = pooled(SENDER, &frames(100_000), FEE, 10);
        let old_hash = *old.hash();
        pool.add_transaction(TransactionOrigin::Local, old).await.expect("the first send");
        let new = pooled(SENDER, &frames(100_000), FEE + FEE / 10, 11);
        let new_hash = *new.hash();
        pool.add_transaction(TransactionOrigin::Local, new).await.expect("10 percent higher in both fields replaces it");
        assert!(!pool.contains(&old_hash) && pool.contains(&new_hash), "the replacement is the one pending");
        assert_eq!(pool.pool_size().pending, 1);
    });
}

#[test]
fn ar36_replace_9_percent_refused_in_the_pool() {
    run(async {
        let pool = pool();
        pool.add_transaction(TransactionOrigin::Local, pooled(SENDER, &frames(100_000), FEE, 10)).await.expect("the first send");
        // (the third has other frames: a transaction identical to the pending one is the pending one, which the pool knows already)
        for (app_limit, max_fee, priority, why) in
            [(100_000, FEE + FEE * 9 / 100, 11, "9 percent on max_fee"), (100_000, FEE + FEE / 10, 10, "the priority fee not raised"), (100_001, FEE, 10, "the same price")]
        {
            let err = pool.add_transaction(TransactionOrigin::Local, pooled(SENDER, &frames(app_limit), max_fee, priority)).await.expect_err(why);
            assert!(matches!(err.kind, PoolErrorKind::ReplacementUnderpriced), "{why}: {err:?}");
        }
        assert_eq!(pool.pool_size().pending, 1);
    });
}

#[test]
fn a_lower_max_fee_with_a_smaller_reservation_does_not_replace_the_pending_transaction() {
    run(async {
        let pool = pool();
        let old = pooled(SENDER, &frames(100_000), FEE, 10);
        let smaller = pooled(SENDER, &frames(10_000), FEE - 1, 11);
        // The smaller transaction is dearer per gas (reth's own figure), cheaper in total.
        assert!(alloy_consensus::Transaction::max_fee_per_gas(&smaller) > alloy_consensus::Transaction::max_fee_per_gas(&old));
        let old_hash = *old.hash();
        pool.add_transaction(TransactionOrigin::Local, old).await.expect("the first send");
        let err = pool.add_transaction(TransactionOrigin::Local, smaller).await.expect_err("a lower total");
        assert!(matches!(err.kind, PoolErrorKind::ReplacementUnderpriced), "{err:?}");
        assert!(pool.contains(&old_hash));
    });
}

#[test]
fn a_replacement_with_a_larger_reservation_and_a_total_10_percent_higher_is_taken() {
    // Per gas this is lower than reth's own rule would take (the reservation grew faster than the total); the EIP's rule is on the totals.
    run(async {
        let pool = pool();
        let old = pooled(SENDER, &frames(100_000), FEE, 10);
        let bigger = pooled(SENDER, &frames(300_000), FEE + FEE / 10, 11);
        assert!(alloy_consensus::Transaction::max_fee_per_gas(&bigger) < alloy_consensus::Transaction::max_fee_per_gas(&old));
        let bigger_hash = *bigger.hash();
        pool.add_transaction(TransactionOrigin::Local, old).await.expect("the first send");
        pool.add_transaction(TransactionOrigin::Local, bigger).await.expect("the totals are 10 percent higher");
        assert!(pool.contains(&bigger_hash));
    });
}
