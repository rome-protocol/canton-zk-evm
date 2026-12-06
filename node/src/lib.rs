// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The Ostia node: reth v2.11.0 with the ML-DSA precompiles added from a block time.
mod evm;

pub use evm::{OstiaEvmFactory, OstiaExecutorBuilder};
