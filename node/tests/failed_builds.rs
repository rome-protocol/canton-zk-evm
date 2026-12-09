// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The count of failed builds of a frame transaction: after `MAX_FAILED_BUILDS` the pool drops it, and a transaction that was included starts again.

use alloy_primitives::B256;
use ostia_node::node::payload::{FailedBuilds, MAX_FAILED_BUILDS};

#[test]
fn a_transaction_is_dropped_after_the_bounded_number_of_failed_builds() {
    assert_eq!(MAX_FAILED_BUILDS, 3);
    let failed = FailedBuilds::default();
    let (a, b) = (B256::repeat_byte(1), B256::repeat_byte(2));
    assert!(!failed.record(a));
    assert!(!failed.record(b), "each transaction has its own count");
    assert!(!failed.record(a));
    assert!(failed.record(a), "the third failed build of a is the one that drops it");
    assert!(!failed.record(a), "and its count starts again");
}

#[test]
fn an_included_transaction_is_forgotten() {
    let failed = FailedBuilds::default();
    let a = B256::repeat_byte(1);
    assert!(!failed.record(a));
    assert!(!failed.record(a));
    failed.forget(&a);
    assert!(!failed.record(a));
    assert!(!failed.record(a));
    assert!(failed.record(a));
}

#[test]
fn the_count_is_shared_by_the_clones_of_the_builder() {
    let failed = FailedBuilds::default();
    let clone = failed.clone();
    let a = B256::repeat_byte(1);
    assert!(!failed.record(a));
    assert!(!clone.record(a));
    assert!(failed.record(a));
}
