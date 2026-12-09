// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The decisions of the frame transaction rules that the Lean work covers (`formal/README.md` says which are proved on this Rust and
//! which on a model): approval, the frame loop, the nonce start check, the gas anchors and the fee settlement, the signature hash's
//! preimage, and the check of the two ML-DSA protocol verifiers. This crate holds only those files and has no dependency and no feature: what the proof reads is the crate as it is built.
//! `ostia-frames` re-exports it and adds the codec, the other rules and the settings.
//!
//! No reth, revm or alloy types, no `dyn`, no `String`, no unsafe code, no allocation. Array lengths are integer literals, and there
//! is no `macro_rules`.
#![no_std]
#![forbid(unsafe_code)]

pub mod anchors;
pub mod approve;
pub mod consts;
pub mod error;
pub mod fees;
pub mod frameloop;
pub mod preimage;
pub mod types;
pub mod u256;
pub mod verifier;
