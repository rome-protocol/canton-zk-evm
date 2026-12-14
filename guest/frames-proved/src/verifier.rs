// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The check of a protocol verifier.

use crate::u256::Word;

/// What an engine passes in to check a claim: keccak-256, and the check of each signature scheme.
pub trait Crypto {
    /// Keccak-256 of `d`.
    fn keccak(&self, d: &[u8]) -> Word;
    /// Whether the precompile `precompile` accepts `msg` under `pk` and `sig`.
    fn verify(&self, precompile: u8, pk: &[u8], sig: &[u8], msg: &Word) -> bool;
}

/// A signature scheme: its precompile and the lengths of its public key and signature, which make a proof.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Scheme {
    pub precompile: u8,
    pub key_len: usize,
    pub sig_len: usize,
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

/// The claim holds: the proof has exactly the scheme's length, the frame's gas after its entry access covers the configured gas, the keccak of
/// the proof's first `key_len` bytes is `key`, and the scheme's precompile accepts `msg` under that key and the rest of the proof.
pub fn check<E: Crypto>(
    e: &E,
    s: Scheme,
    key: &Word,
    msg: &Word,
    proof: &[u8],
    gas_after_access: u64,
    gas: u64,
) -> bool {
    if proof.len() < s.key_len || proof.len() - s.key_len != s.sig_len || gas_after_access < gas {
        return false;
    }
    let (pk, sig) = proof.split_at(s.key_len);
    if e.keccak(pk) != *key {
        return false;
    }
    e.verify(s.precompile, pk, sig, msg)
}

/// The check on the input `key || msg || proof`.
pub fn verify_claim<E: Crypto>(
    e: &E,
    s: Scheme,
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
    check(e, s, &key, &msg, proof, gas_after_access, gas)
}
