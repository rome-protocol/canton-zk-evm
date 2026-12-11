// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The count of failed builds of a frame transaction: after `MAX_FAILED_BUILDS` the pool drops it, a transaction that was included starts again, and a large number of failing
//! transactions does not reset the counts of the ones the pool still holds.

use alloy_primitives::B256;
use ostia_node::node::payload::{FailedBuilds, MAX_FAILED_BUILDS};

fn hash(n: u32) -> B256 {
    let mut b = [0u8; 32];
    b[28..].copy_from_slice(&n.to_be_bytes());
    B256::from(b)
}

fn held(_: &B256) -> bool {
    true
}

#[test]
fn a_transaction_is_dropped_after_the_bounded_number_of_failed_builds() {
    assert_eq!(MAX_FAILED_BUILDS, 3);
    let failed = FailedBuilds::default();
    let (a, b) = (hash(1), hash(2));
    assert!(!failed.record(a, held));
    assert!(!failed.record(b, held), "each transaction has its own count");
    assert!(!failed.record(a, held));
    assert!(failed.record(a, held), "the third failed build of a is the one that drops it");
    assert!(!failed.record(a, held), "and its count starts again");
}

#[test]
fn an_included_transaction_is_forgotten() {
    let failed = FailedBuilds::default();
    let a = hash(1);
    assert!(!failed.record(a, held));
    assert!(!failed.record(a, held));
    failed.forget(&a);
    assert!(!failed.record(a, held));
    assert!(!failed.record(a, held));
    assert!(failed.record(a, held));
}

#[test]
fn the_count_is_shared_by_the_clones_of_the_builder() {
    let failed = FailedBuilds::default();
    let clone = failed.clone();
    let a = hash(1);
    assert!(!failed.record(a, held));
    assert!(!clone.record(a, held));
    assert!(failed.record(a, held));
}

#[test]
fn many_failing_transactions_does_not_reset_the_counts_of_the_ones_the_pool_holds() {
    let failed = FailedBuilds::default();
    let first = hash(0);
    assert!(!failed.record(first, held));
    assert!(!failed.record(first, held));
    // More than the table's size of other transactions fail one build each, all of them still in the pool.
    for n in 1..=6_000u32 {
        assert!(!failed.record(hash(n), held));
    }
    // The pool holds them all, so all are counted: each keeps its count (its next two failed builds give false, then true).
    for n in 1..=6_000u32 {
        assert!(!failed.record(hash(n), held), "{n}");
        assert!(failed.record(hash(n), held), "{n}");
    }
    assert!(failed.record(first, held), "the first one's third failed build still drops it");
}

#[test]
fn the_counts_of_transactions_the_pool_no_longer_holds_are_forgotten_when_the_table_is_full() {
    let failed = FailedBuilds::default();
    for n in 1..=4_096u32 {
        assert!(!failed.record(hash(n), held));
    }
    // The pool holds none of them any more: the next record makes room.
    assert!(!failed.record(hash(9_999), |_| false));
    // Each one is forgotten (three fresh records give false, false, true), and only the new one is counted.
    for n in 1..=4_096u32 {
        assert!(!failed.record(hash(n), held), "{n}");
        assert!(!failed.record(hash(n), held), "{n}");
        assert!(failed.record(hash(n), held), "{n}");
    }
    assert!(!failed.record(hash(9_999), held));
    assert!(failed.record(hash(9_999), held));
}
