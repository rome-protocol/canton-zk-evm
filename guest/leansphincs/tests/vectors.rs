// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// The upstream vectors at the pinned rev (tests/data, README), through `verify` and through `verify_claim`.
mod common;
use common::*;
use ostia_leansphincs::{claim::verify_claim, verify};

#[test]
fn the_known_answer_is_accepted() {
    let v = kat();
    assert!(verify(&v.key, &v.message, &v.signature));
    assert!(verify_claim(&v.claim()));
}

#[test]
fn all_21_rejects_are_refused() {
    let rejects = rejects();
    assert_eq!(rejects.len(), 21);
    for v in rejects {
        assert!(!verify(&v.key, &v.message, &v.signature), "{}", v.name);
        assert!(!verify_claim(&v.claim()), "{}", v.name);
    }
}

#[test]
fn the_37_reference_cases_have_their_verdict() {
    let reference = reference();
    assert_eq!(reference.len(), 37);
    assert_eq!(reference.iter().filter(|v| v.valid).count(), 10);
    for v in reference {
        assert_eq!(
            verify(&v.key, &v.message, &v.signature),
            v.valid,
            "{}",
            v.name
        );
        assert_eq!(verify_claim(&v.claim()), v.valid, "{}", v.name);
    }
}

#[test]
fn the_59_vectors_are_11_valid_and_48_invalid() {
    let all = all();
    assert_eq!(
        (all.len(), all.iter().filter(|v| v.valid).count()),
        (59, 11)
    );
}
