// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The constants of the rules. Array lengths in this crate are written as integer literals; `MAX_FRAMES` is the 64 of them.

pub const FRAME_TX_TYPE: u8 = 0x06;
pub const FRAME_TX_INTRINSIC_COST: u64 = 12_000;
pub const FRAME_TX_PER_FRAME_COST: u64 = 475;
pub const MAX_FRAMES: usize = 64;
pub const TX_MAX_GAS_LIMIT: u64 = 16_777_216;
pub const TX_VALUE_COST: u64 = 6_000;
pub const STANDARD_TOKEN_COST: u64 = 4;
/// Osaka's floor rate, not the EIP's 16.
pub const FLOOR_TOKEN_COST: u64 = 10;
pub const MAX_REFUND_QUOTIENT: u64 = 5;
/// The new-account charge, in execution gas.
pub const NEW_ACCOUNT_GAS: u64 = 25_000;
/// A proof frame's entry access to a protocol verifier.
pub const WARM_ACCESS_GAS: u64 = 100;
pub const APPROVE_PAYMENT: u8 = 0x1;
pub const APPROVE_EXECUTION: u8 = 0x2;
pub const APPROVE_SCOPE_MASK: u8 = 0x3;
pub const ATOMIC_BATCH_FLAG: u8 = 0x4;
/// The rule set's proof lengths: key and signature (-65: 1,952 + 3,309; -87: 2,592 + 4,627).
pub const PROOF_LEN_65: usize = 5_261;
pub const PROOF_LEN_87: usize = 7_219;
