// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The fold's hash family (`SPEC.md` section 5): it is BLAKE3, ZisK's `Blake3_8::linear_hash`,
//! and that function is the section's definition, computed here apart from ZisK's code.

mod common;

use common::{spec_h, window, PVK};
use sha2::{Digest, Sha256};
use zk_fold::family::{Blake3, FIXED};
use zk_fold::*;

#[test]
fn the_fold_s_family_is_blake3() {
    assert_eq!(FIXED.name(), "blake3");
    assert_eq!(Blake3.name(), FIXED.name());
}

/// Runs of elements of every length that changes BLAKE3's path (one block of 64 bytes, one chunk
/// of 1,024 bytes, more than one chunk), the step's 68 elements among them, with values at the
/// edges of the field.
fn inputs() -> Vec<Vec<u64>> {
    let edge = [0, 1, 0xffff_ffff, 1 << 32, P - 2, P - 1];
    let mut out = Vec::new();
    for n in [1, 4, 8, 9, 16, STEP_INPUT, 127, 128, 129, 300] {
        out.push(
            (0..n as u64)
                .map(|i| 0x9e37_79b9_7f4a_7c15u64.wrapping_mul(i + 1) % P)
                .collect(),
        );
        out.push((0..n).map(|i| edge[i % edge.len()]).collect());
    }
    out
}

#[test]
fn blake3_is_the_spec_s_definition() {
    for input in inputs() {
        let got = FIXED.linear_hash(&input);
        assert_eq!(got, spec_h(&input), "{} elements", input.len());
        assert!(got.iter().all(|&x| x < P));
    }
}

/// ZisK hashes an element's canonical value: BLAKE3 of the raw `u64` would tell `x` from `x + p`.
#[test]
fn an_element_and_its_value_plus_p_hash_alike() {
    for x in [0, 1, 0xffff_fffe] {
        assert_eq!(FIXED.linear_hash(&[x + P]), FIXED.linear_hash(&[x]), "{x}");
    }
}

#[test]
fn the_accumulator_under_blake3_is_the_spec_s() {
    let hs = window(8);
    let mut acc = ACC_0;
    for (i, h) in hs.iter().enumerate() {
        let mut input = acc.to_vec();
        input.extend_from_slice(&leaf_slots(h));
        acc = spec_h(&input);
        assert_eq!(prefixes(FIXED, &hs)[i + 1], acc, "leaf {}", i + 1);
    }
    assert_eq!(accumulator(FIXED, &hs), acc);
}

#[test]
fn the_test_program_key_is_its_text_s_sha256() {
    let d: [u8; 32] = Sha256::digest("ostia-fold-acc-v1 programVK").into();
    assert_eq!(key_words(&d), Some(PVK));
}
