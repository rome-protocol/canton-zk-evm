// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// What `verify` refuses on the known answer: one flipped bit in each field, and each field at every length but its size.
mod common;
use common::kat;
use ostia_leansphincs::{verify, MESSAGE_LEN, PUB_KEY_SIZE, SIG_SIZE};

fn flipped(field: &[u8], at: usize) -> Vec<u8> {
    let mut f = field.to_vec();
    f[at] ^= 1;
    f
}

#[test]
fn one_flipped_bit_in_the_key_the_message_or_the_signature_is_refused() {
    let v = kat();
    assert!(verify(&v.key, &v.message, &v.signature));
    for at in [0, PUB_KEY_SIZE / 2, PUB_KEY_SIZE - 1] {
        assert!(
            !verify(&flipped(&v.key, at), &v.message, &v.signature),
            "key byte {at}"
        );
    }
    for at in [0, MESSAGE_LEN / 2, MESSAGE_LEN - 1] {
        assert!(
            !verify(&v.key, &flipped(&v.message, at), &v.signature),
            "message byte {at}"
        );
    }
    for at in [0, SIG_SIZE / 2, SIG_SIZE - 1] {
        assert!(
            !verify(&v.key, &v.message, &flipped(&v.signature, at)),
            "signature byte {at}"
        );
    }
}

/// `field` cut to `len` bytes, or (past its size) padded with zeros.
fn at_length(field: &[u8], len: usize) -> Vec<u8> {
    let mut f = field.to_vec();
    f.resize(len, 0);
    f
}

#[test]
fn every_wrong_length_of_each_field_is_refused() {
    let v = kat();
    for len in (0..=PUB_KEY_SIZE + 1).filter(|&l| l != PUB_KEY_SIZE) {
        assert!(
            !verify(&at_length(&v.key, len), &v.message, &v.signature),
            "key of {len} bytes"
        );
    }
    for len in (0..=MESSAGE_LEN + 1).filter(|&l| l != MESSAGE_LEN) {
        assert!(
            !verify(&v.key, &at_length(&v.message, len), &v.signature),
            "message of {len} bytes"
        );
    }
    for len in (0..=SIG_SIZE + 1).filter(|&l| l != SIG_SIZE) {
        assert!(
            !verify(&v.key, &v.message, &at_length(&v.signature, len)),
            "signature of {len} bytes"
        );
    }
}

#[test]
fn the_sizes_are_those_of_the_160_bit_set() {
    assert_eq!((PUB_KEY_SIZE, MESSAGE_LEN, SIG_SIZE), (40, 40, 6772));
}
