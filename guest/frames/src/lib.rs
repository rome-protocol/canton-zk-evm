// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The frame transaction rules (EIP-8141 at the pinned revision, with Ostia's profile) that the
//! node and the guest must agree on: the types and their RLP codec, the static rules, both
//! hashes, the gas and fee arithmetic, the approval and frame-loop decisions, the claim set, the
//! values of the six opcodes, the receipt payload, the settings and both ML-DSA protocol
//! verifiers. Keccak is the only function the engines pass in.
//!
//! No reth, revm or alloy types, no `dyn`, no `String`, no unsafe, no allocation: fixed arrays
//! and plain integers.
#![no_std]
#![forbid(unsafe_code)]

mod approve;
mod checks;
mod claims;
#[cfg(feature = "config")]
mod config;
mod error;
mod fees;
mod frameloop;
mod hash;
mod ops;
mod receipt;
mod rlp;
mod rules;
mod tx;
mod u256;

pub use approve::{
    approve, default_code, Approval, ApproveInput, ApproveOutcome, DefaultCode, DEFAULT_CODE_KEY,
};
pub use checks::{anchors, check_start, static_checks, Anchors};
pub use claims::{
    claim_set, eval_proof_frame, protocol_verifier, resolve_claim, verifier_gas, verify_claim,
    Claim, ClaimSet, ProofEval, Verifier,
};
#[cfg(feature = "config")]
pub use config::{settings_from_config, settings_from_genesis, ConfigError};
pub use error::{Error, RlpError};
pub use fees::{block_gas_used, fees, fits_block, is_dead, settle, value_charge, Fees, Settlement};
pub use frameloop::{Begin, End, FrameLoop, FrameResult, FrameUsed, Status};
pub use hash::{sig_hash, tx_hash, tx_hash_from_digests};
pub use ops::{framedata, frameparam, txparam, Halt, OpInfo, OPS};
pub use receipt::{encode_receipt, receipt_len, unroll_receipts, FrameReceipt};
pub use rules::{min_verifier_gas, rules_at, RuleEntry, Rules, Settings};
pub use tx::{decode, encode, encoded_len, Address, Frame, FrameTx, Mode};
pub use u256::{Word, U256};

/// Keccak-256 of the concatenation of the parts, in order: the one function an engine passes in.
/// Parts, not one slice, so the core never builds a preimage in a buffer. At most `MAX_PARTS`
/// parts per call, and possibly none.
pub type Keccak = fn(parts: &[&[u8]]) -> Word;
pub const MAX_PARTS: usize = 4 * MAX_FRAMES + 8;

const fn addr(last: u8) -> Address {
    let mut a = [0u8; 20];
    a[19] = last;
    a
}

const fn addr16(v: u16) -> Address {
    let mut a = [0u8; 20];
    a[18] = (v >> 8) as u8;
    a[19] = v as u8;
    a
}

pub const FRAME_TX_TYPE: u8 = 0x06;
pub const FRAME_TX_INTRINSIC_COST: u64 = 12_000;
pub const FRAME_TX_PER_FRAME_COST: u64 = 475;
pub const MAX_FRAMES: usize = 64;
pub const ENTRY_POINT: Address = addr(0xaa);
pub const EXPIRY_VERIFIER: Address = [
    0x81, 0x41, 0x3f, 0x0c, 0xf1, 0x2e, 0x9b, 0x6a, 0x49, 0xb1, 0xd0, 0x43, 0x9e, 0x08, 0x1c, 0x57,
    0x7d, 0x57, 0xff, 0xff,
];
pub const EXPIRY_DATA_LENGTH: usize = 8;
pub const MLDSA65_VERIFIER: Address = addr16(0x7713);
pub const MLDSA87_VERIFIER: Address = addr16(0x7714);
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
pub const OP_APPROVE: u8 = 0xaa;
pub const OP_TXPARAM: u8 = 0xb0;
pub const OP_FRAMEDATALOAD: u8 = 0xb1;
pub const OP_FRAMEDATACOPY: u8 = 0xb2;
pub const OP_FRAMEPARAM: u8 = 0xb3;
pub const OP_HASCLAIM: u8 = 0xb4;
pub const APPROVE_PAYMENT: u8 = 0x1;
pub const APPROVE_EXECUTION: u8 = 0x2;
pub const APPROVE_SCOPE_MASK: u8 = 0x3;
pub const ATOMIC_BATCH_FLAG: u8 = 0x4;
/// The rule set's proof lengths: key and signature (-65: 1,952 + 3,309; -87: 2,592 + 4,627).
pub const PROOF_LEN_65: usize = 5_261;
pub const PROOF_LEN_87: usize = 7_219;
