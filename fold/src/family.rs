// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The fold's hash family (`SPEC.md` section 5): BLAKE3, as ZisK's STARKs hash a Merkle leaf.
//!
//! The fold circuit must hash in the family of the proving key it runs under, so the family is
//! the leaves' and the fold's together, and it is [`FIXED`]: [`Blake3`]. Everything in this crate
//! that hashes still takes a `&dyn Family`, so that the tests can run every structural check over
//! a stand-in as well, and a model of the fold can take the hash as a parameter.

use proofman_fields::{Blake3_8, Goldilocks, Hash, PrimeField64};

use crate::Words;

/// A hash family of ZisK's STARKs, as the fold uses it: the leaf hash of a Merkle tree (ZisK's
/// "linear hash"), over Goldilocks elements, giving four.
pub trait Family {
    /// The family's name as ZisK's verifier writes it (`vadcop_vk`, a proof's `hash`).
    fn name(&self) -> &'static str;

    /// The linear hash of `input`, every element canonical: four canonical elements.
    fn linear_hash(&self, input: &[u64]) -> Words;
}

/// ZisK's BLAKE3 family: `Blake3_8::linear_hash` of its fields crate, unmodified. Each element's
/// canonical value as 8 little-endian bytes, BLAKE3-256 of those bytes, the digest as four
/// little-endian `u64` words, each reduced below p by one subtraction (`SPEC.md` section 5).
#[derive(Clone, Copy, Debug, Default)]
pub struct Blake3;

impl Family for Blake3 {
    fn name(&self) -> &'static str {
        "blake3"
    }

    fn linear_hash(&self, input: &[u64]) -> Words {
        let elements: Vec<Goldilocks> = input.iter().map(|&x| Goldilocks::from_u64(x)).collect();
        <Blake3_8 as Hash<Goldilocks>>::linear_hash(&elements).map(|x| x.as_canonical_u64())
    }
}

/// The fold's family.
pub const FIXED: &dyn Family = &Blake3;
