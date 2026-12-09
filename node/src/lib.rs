// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The Ostia node: reth v2.11.0 with the ML-DSA precompiles added from a block time, and EIP-8141 frame transactions (type `0x06`) from another.
extern crate alloc;

pub mod activation;
pub mod config;
pub mod exec;
pub mod frame_tx;
pub mod node;
pub mod primitives;
pub mod receipt;

mod evm;
pub mod frame_factory;

pub use activation::{chain_settings, chain_spec_settings, ChainSettings};
pub use evm::{OstiaEvmFactory, OstiaExecutorBuilder};
pub use frame_factory::FrameEvmFactory;
pub use config::{OstiaEvmConfig, OstiaReceiptBuilder};
pub use frame_tx::{keccak_parts, FrameTransaction, FrameTxError};
pub use primitives::{OstiaBlock, OstiaPrimitives, OstiaTx, OstiaTxType};
pub use receipt::{FrameGasUsed, FramePayload, FrameReceipt, FrameReceiptItem, OstiaReceipt};
pub use node::OstiaNode;
