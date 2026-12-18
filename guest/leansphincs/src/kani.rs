// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// Kani proofs of the crate's own rules, with the one call into leanVM stubbed (`scheme`): K1, `verify` calls the scheme if and only if the three lengths are exactly 40, 40 and 6,772, with
// exactly those bytes (the fields are compared by address), and answers false otherwise; K2, `verify_claim` calls it if and only if the input has 6,854 bytes and starts with 40, 40, with the first and last byte of each field at its
// offset (2..42, 42..82, 82..; the fields' lengths are their types'); neither panics. leanVM's own verify is not proved here: its evidence is the vectors and the fuzz target.
// Run with `cargo kani --lib -Z stubbing --harness <name>` (README, "Proofs").
use crate::*;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

const CLAIM: usize = 2 + PUB_KEY_SIZE + MESSAGE_LEN + SIG_SIZE;
/// One byte over the claim's length, so that a harness can give a length that is too long.
const MAX: usize = CLAIM + 1;

const fn pattern<const N: usize>(a: u8, b: u8) -> [u8; N] {
    let mut p = [0; N];
    let mut i = 0;
    while i < N {
        p[i] = (i as u8).wrapping_mul(a).wrapping_add(b);
        i += 1;
    }
    p
}

// Different in each field and at each offset, so that a swapped or shifted field is a different byte string.
static KEY: [u8; PUB_KEY_SIZE + 1] = pattern(3, 1);
static MESSAGE: [u8; MESSAGE_LEN + 1] = pattern(5, 2);
static SIGNATURE: [u8; SIG_SIZE + 1] = pattern(7, 4);

static CALLED: AtomicBool = AtomicBool::new(false);

/// Stands for leanVM's verify on the fields of `verify`'s harness: records the call and fails the proof if a field is not the harness's own bytes (the fields are arrays of their sizes, so the address fixes the bytes).
fn scheme_of_fields(
    key: &[u8; PUB_KEY_SIZE],
    message: &[u8; MESSAGE_LEN],
    signature: &[u8; SIG_SIZE],
) -> bool {
    CALLED.store(true, Ordering::SeqCst);
    assert!(
        key.as_ptr() == KEY.as_ptr()
            && message.as_ptr() == MESSAGE.as_ptr()
            && signature.as_ptr() == SIGNATURE.as_ptr()
    );
    kani::any()
}

/// The first and last byte of each field of the claim, as the harness of `verify_claim` set them (symbolic, so that a field that is shifted by one byte is a different value): at 2, 41, 42, 81, 82 and the end.
static EDGES: [AtomicU8; 6] = [const { AtomicU8::new(0) }; 6];

/// The same for `verify_claim`'s harness: the fields' edge bytes are the input's bytes at 2, 41, 42, 81, 82 and 6,853 (the fields have their sizes by their types).
fn scheme_of_claim(
    key: &[u8; PUB_KEY_SIZE],
    message: &[u8; MESSAGE_LEN],
    signature: &[u8; SIG_SIZE],
) -> bool {
    CALLED.store(true, Ordering::SeqCst);
    let edge = |i: usize| EDGES[i].load(Ordering::SeqCst);
    assert!(key[0] == edge(0) && key[PUB_KEY_SIZE - 1] == edge(1));
    assert!(message[0] == edge(2) && message[MESSAGE_LEN - 1] == edge(3));
    assert!(signature[0] == edge(4) && signature[SIG_SIZE - 1] == edge(5));
    kani::any()
}

#[kani::proof]
#[kani::stub(crate::scheme, scheme_of_fields)]
fn k1_verify_calls_the_scheme_exactly_at_the_sizes() {
    CALLED.store(false, Ordering::SeqCst);
    let (k, m, s): (usize, usize, usize) = (kani::any(), kani::any(), kani::any());
    kani::assume(k <= PUB_KEY_SIZE + 1 && m <= MESSAGE_LEN + 1 && s <= SIG_SIZE + 1);
    let answer = verify(&KEY[..k], &MESSAGE[..m], &SIGNATURE[..s]);
    let sizes = k == PUB_KEY_SIZE && m == MESSAGE_LEN && s == SIG_SIZE;
    assert_eq!(CALLED.load(Ordering::SeqCst), sizes);
    kani::cover!(sizes);
    kani::cover!(!sizes);
    if !sizes {
        assert!(!answer);
    }
}

#[kani::proof]
#[kani::stub(crate::scheme, scheme_of_claim)]
fn k2_verify_claim_calls_the_scheme_exactly_at_the_form() {
    CALLED.store(false, Ordering::SeqCst);
    let len: usize = kani::any();
    kani::assume(len <= MAX);
    let mut input = [0u8; MAX];
    let prefix: [u8; 2] = kani::any();
    input[..2].copy_from_slice(&prefix);
    for (i, at) in [2, 41, 42, 81, 82, CLAIM - 1].into_iter().enumerate() {
        input[at] = kani::any();
        EDGES[i].store(input[at], Ordering::SeqCst);
    }
    let answer = claim::verify_claim(&input[..len]);
    let form = len == CLAIM && prefix == [40, 40];
    assert_eq!(CALLED.load(Ordering::SeqCst), form);
    kani::cover!(form);
    kani::cover!(!form);
    if !form {
        assert!(!answer);
    }
}
