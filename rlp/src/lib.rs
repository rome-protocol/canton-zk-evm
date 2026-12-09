// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! RLP, the check of a block's header against the hash a proof commits to, and the root of a block's
//! transactions, as a crate of their own: `formal/` translates these files to Lean with Charon and
//! Aeneas and proves what the sidecar relies on (`formal/README.md`).
//!
//! The crate holds the proved files and nothing else: no feature, no build script, no dependency, no
//! macro, array lengths and const generic arguments only as literals, and the code in plain loops and
//! recursion (no iterator adapter, no closure, no string). A change to a file here fails
//! `tests/static.sh` until the proof is redone. Keccak-256 is not here: the caller gives it, as the
//! one function of [`Keccak`], and the proofs hold for any function that returns.
#![no_std]
#![forbid(unsafe_code)]
// The code is in the plain forms Aeneas translates (a vector filled by `push`, a `&Vec` where a slice would do), so these lints are not followed.
#![allow(clippy::vec_init_then_push, clippy::ptr_arg, clippy::manual_ok_err)]

extern crate alloc;

pub mod header;
pub mod rlp;
pub mod trie;

/// Keccak-256, as the caller computes it.
pub trait Keccak {
    /// The 32-byte hash of `data`.
    fn keccak(data: &[u8]) -> [u8; 32];
}
