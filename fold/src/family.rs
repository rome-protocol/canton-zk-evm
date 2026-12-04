// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The seam for the fold's hash family (`SPEC.md` section 5).
//!
//! The fold circuit must hash in the family of the proving key it runs under, so the family is
//! the leaves' and the fold's together. It is not fixed yet: [`FIXED`] is `None`, and everything
//! in this crate that hashes takes a `&dyn Family`. Fixing it is one entry here, the family's
//! adapter, and its values in `vectors/acc-v1.json`.

use crate::Words;

/// A hash family of ZisK's STARKs, as the fold uses it: the leaf hash of a Merkle tree (ZisK's
/// "linear hash"), over Goldilocks elements, giving four.
pub trait Family {
    /// The family's name as ZisK's verifier writes it (`vadcop_vk`, a proof's `hash`).
    fn name(&self) -> &'static str;

    /// The linear hash of `input`, every element canonical: four canonical elements.
    fn linear_hash(&self, input: &[u64]) -> Words;
}

/// The fold's family, once it is fixed. Held: `SPEC.md` section 5 names the candidates.
pub const FIXED: Option<&'static dyn Family> = None;

/// The reason given where a value needs the family and none is fixed.
pub const HELD: &str = "the fold's hash family is not fixed yet (fold/SPEC.md section 5)";
