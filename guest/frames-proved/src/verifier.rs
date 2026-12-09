// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The check of the two ML-DSA protocol verifiers.

use crate::consts::{PROOF_LEN_65, PROOF_LEN_87};
use crate::u256::Word;

/// What an engine passes in to check a claim: keccak-256, and the ML-DSA check of each level.
pub trait Crypto {
    /// Keccak-256 of `d`.
    fn keccak(&self, d: &[u8]) -> Word;
    /// Whether ML-DSA.Verify of the level accepts `msg` under `pk` and `sig`, with the empty context.
    fn mldsa(&self, v: Verifier, pk: &[u8], sig: &[u8], msg: &Word) -> bool;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verifier {
    MlDsa65,
    MlDsa87,
}

/// The length of the public key in a proof: 1,952 for ML-DSA-65, 2,592 for ML-DSA-87.
pub fn key_len(v: Verifier) -> usize {
    match v {
        Verifier::MlDsa65 => 1952,
        Verifier::MlDsa87 => 2592,
    }
}

/// The length of a proof, the public key and then the signature: 5,261 and 7,219.
pub fn proof_len(v: Verifier) -> usize {
    match v {
        Verifier::MlDsa65 => PROOF_LEN_65,
        Verifier::MlDsa87 => PROOF_LEN_87,
    }
}

/// The 32 bytes of `data` from `at`, with zeros after its end.
pub fn word_at(data: &[u8], at: usize) -> Word {
    let mut w = [0u8; 32];
    let mut j = 0;
    while j < 32 && at <= data.len() && j < data.len() - at {
        w[j] = data[at + j];
        j += 1;
    }
    w
}

/// The claim holds: the proof has exactly the level's length, the frame's gas after its entry access covers the configured gas, the keccak of
/// the proof's first `key_len` bytes is `key`, and the ML-DSA check of the level accepts `msg` under that key and the rest of the proof.
pub fn check<E: Crypto>(
    e: &E,
    v: Verifier,
    key: &Word,
    msg: &Word,
    proof: &[u8],
    gas_after_access: u64,
    gas: u64,
) -> bool {
    if proof.len() != proof_len(v) || gas_after_access < gas {
        return false;
    }
    let (pk, sig) = proof.split_at(key_len(v));
    if e.keccak(pk) != *key {
        return false;
    }
    e.mldsa(v, pk, sig, msg)
}

/// The check on the input `key || msg || proof`.
pub fn verify_claim<E: Crypto>(
    e: &E,
    v: Verifier,
    input: &[u8],
    gas_after_access: u64,
    gas: u64,
) -> bool {
    if input.len() < 64 {
        return false;
    }
    let key = word_at(input, 0);
    let msg = word_at(input, 32);
    let (_, proof) = input.split_at(64);
    check(e, v, &key, &msg, proof, gas_after_access, gas)
}
