// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The leanSPHINCS verifier (the 160-bit set: n = 20, a 40-byte key, a 40-byte message, a 6,772-byte signature, 920 Keccak-f permutations a check), which wraps
//! `lean_sphincs` of leanVM at the rev in `Cargo.toml`. [`verify`] is the one check; [`claim::verify_claim`] is the one place that knows the claim form of EIP-8141's address 0x81a3.
//! Verification allocates nothing, and the crate has no `alloc`.
#![no_std]
#![forbid(unsafe_code)]

use lean_sphincs::{LeanSphincsPublicKey, LeanSphincsSignature};

pub mod claim;
#[cfg(kani)]
#[path = "kani.rs"]
mod proofs;

pub use lean_sphincs::{MESSAGE_LEN, PUB_KEY_SIZE, SIG_SIZE};

/// Whether `signature` signs `message` under `key`. False unless the three have exactly [`PUB_KEY_SIZE`], [`MESSAGE_LEN`] and [`SIG_SIZE`] bytes; the message is passed to the scheme as it is.
pub fn verify(key: &[u8], message: &[u8], signature: &[u8]) -> bool {
    let (Ok(key), Ok(message), Ok(signature)) =
        (key.try_into(), message.try_into(), signature.try_into())
    else {
        return false;
    };
    scheme(key, message, signature)
}

/// The one call into leanVM's verify, with the three fields at their sizes.
fn scheme(
    key: &[u8; PUB_KEY_SIZE],
    message: &[u8; MESSAGE_LEN],
    signature: &[u8; SIG_SIZE],
) -> bool {
    lean_sphincs::verify(
        &LeanSphincsPublicKey::from_bytes(key),
        message,
        &LeanSphincsSignature::from_bytes(signature),
    )
}
