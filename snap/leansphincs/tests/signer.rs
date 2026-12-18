// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The module's exported functions, called as the JavaScript loader calls them, against leanVM's known answer and against
//! `lean_sphincs` itself. Seeds and messages are derived, never literal: `S[i] = 37 i + 11` and `m_j[i] = (7 i + 3 + j) mod 256`,
//! so `m_0` is the known-answer message.

use lean_sphincs::{
    LeanSphincsPublicKey, LeanSphincsSignature, Message, SecretKey, MESSAGE_LEN, PUB_KEY_SIZE,
    SIGNATURE_LIMIT, SIG_SIZE,
};
use ostia_leansphincs_signer::{free_key, keygen, sign, signature_limit, verify};

const KNOWN_ANSWER: &str = include_str!("data/known_answer.hex");

fn seed() -> SecretKey {
    std::array::from_fn(|i| (37 * i + 11) as u8)
}

fn message(j: usize) -> Message {
    std::array::from_fn(|i| ((7 * i + 3 + j) % 256) as u8)
}

/// Line `n` (0 or 1) of the known-answer file: the public key, then the signature of `m_0`.
fn known(n: usize) -> Vec<u8> {
    let line = KNOWN_ANSWER.lines().nth(n).unwrap().trim();
    (0..line.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&line[i..i + 2], 16).unwrap())
        .collect()
}

struct Key {
    handle: *mut lean_sphincs::LeanSphincsExpandedSecretKey,
    public_key: [u8; PUB_KEY_SIZE],
}

fn new_key() -> Key {
    let mut public_key = [0u8; PUB_KEY_SIZE];
    let handle = unsafe { keygen(seed().as_ptr(), public_key.as_mut_ptr()) };
    Key { handle, public_key }
}

fn signed(key: &Key, m: &Message) -> [u8; SIG_SIZE] {
    let mut out = [0u8; SIG_SIZE];
    unsafe { sign(key.handle, m.as_ptr(), out.as_mut_ptr()) };
    out
}

fn checked(pk: &[u8; PUB_KEY_SIZE], m: &Message, sig: &[u8; SIG_SIZE]) -> u32 {
    unsafe { verify(pk.as_ptr(), m.as_ptr(), sig.as_ptr()) }
}

#[test]
fn n1_the_known_answer_key_and_signature() {
    let key = new_key();
    assert_eq!(key.public_key[..], known(0)[..]);
    let m0 = message(0);
    let sig = signed(&key, &m0);
    assert_eq!(sig[..], known(1)[..]);
    assert!(lean_sphincs::verify(
        &LeanSphincsPublicKey::from_bytes(&key.public_key),
        &m0,
        &LeanSphincsSignature::from_bytes(&sig),
    ));
    assert_eq!(checked(&key.public_key, &m0, &sig), 1);
    unsafe { free_key(key.handle) };
}

#[test]
fn n2_a_flipped_bit_fails() {
    let key = new_key();
    let m0 = message(0);
    let sig = signed(&key, &m0);
    assert_eq!(checked(&key.public_key, &m0, &sig), 1);
    for at in [0, MESSAGE_LEN / 2, MESSAGE_LEN - 1] {
        let mut bad = m0;
        bad[at] ^= 1;
        assert_eq!(checked(&key.public_key, &bad, &sig), 0, "message byte {at}");
    }
    for at in [0, SIG_SIZE / 2, SIG_SIZE - 1] {
        let mut bad = sig;
        bad[at] ^= 1;
        assert_eq!(
            checked(&key.public_key, &m0, &bad),
            0,
            "signature byte {at}"
        );
    }
    unsafe { free_key(key.handle) };
}

#[test]
fn n3_one_key_signs_again_and_again_like_the_scheme() {
    let key = new_key();
    for j in 1..=10 {
        let m = message(j);
        let sig = signed(&key, &m);
        assert_eq!(
            sig[..],
            lean_sphincs::sign(&seed(), &m).to_bytes()[..],
            "m_{j}"
        );
        assert_eq!(checked(&key.public_key, &m, &sig), 1, "m_{j}");
    }
    assert_eq!(signed(&key, &message(0))[..], known(1)[..]);
    unsafe { free_key(key.handle) };
}

#[test]
fn n4_the_limit_is_the_schemes() {
    assert_eq!(signature_limit(), 130_687);
    assert_eq!(signature_limit(), SIGNATURE_LIMIT);
}
