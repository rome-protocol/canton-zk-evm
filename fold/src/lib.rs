// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The fold of a window of block proofs, layout `acc-v1` (`SPEC.md`): the accumulator, the
//! fold's public values, the checks a fold makes and the checks a verifier makes of it, and the
//! order of the folds with their free inputs.
//!
//! Every value is a Goldilocks element held as its canonical `u64`. The hash the accumulator uses
//! is a parameter, [`Family`]; the fold's family is [`family::FIXED`], ZisK's BLAKE3. The leaf's
//! slots, the accumulator, the fold's public values and the checks are the crate `zk-fold-acc`,
//! which `formal/` proves; this crate re-exports it.

#![forbid(unsafe_code)]

mod acc;
pub mod cli;
pub mod family;
mod plan;

pub use acc::*;
pub use family::Family;
pub use plan::*;
pub use zk_fold_acc::*;
