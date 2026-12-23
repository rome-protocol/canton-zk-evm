// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The frame transaction rules (EIP-8141 at the pinned revision, with Ostia's profile) that the
//! node and the guest must agree on: the types and their RLP codec, the static rules, both
//! hashes, the gas and fee arithmetic, the approval and frame-loop decisions, the claim set, the
//! values of the six opcodes, the receipt payload, the settings and the protocol verifiers
//! (both ML-DSA levels and SLH-DSA-SHA2-128s). Keccak is the only function the engines pass in.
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
mod pure;
mod receipt;
mod rlp;
mod rules;
mod schedule;
mod tx;
mod u256;

pub use approve::{approve, default_code, Approval, ApproveInput, ApproveOutcome, DefaultCode};
pub use checks::{anchors, check_start, static_checks, Anchors};
pub use claims::{
    claim_set, eval_proof_frame, protocol_verifier, resolve_claim, verify_claim, Claim, ClaimSet,
    ProofEval, Scheme, SchemeId, VerifierRow, VERIFIERS,
};
#[cfg(feature = "config")]
pub use config::{settings_from_config, settings_from_genesis, ConfigError};
pub use error::{Error, RlpError};
pub use fees::{block_gas_used, fees, fits_block, is_dead, settle, value_charge, Fees, Settlement};
pub use frameloop::{Begin, End, FrameLoop, FrameResult, FrameUsed, Status};
pub use hash::{sig_hash, tx_hash, tx_hash_from_digests};
pub use ops::{framedata, frameparam, txparam, Halt, OpInfo, OPS};
pub use pure::{pure_allows, PureClass, PURE_CLASSES, PURE_STATICCALL};
pub use receipt::{encode_receipt, receipt_len, unroll_receipts, FrameReceipt};
pub use rules::{min_verifier_gas, rules_at, RuleEntry, Rules, Settings, MAX_RULE_SETS};
#[cfg(feature = "config")]
pub use schedule::{mldsa_schedule_from_config, mldsa_schedule_from_genesis, ScheduleConfigError};
pub use schedule::{MlDsaSchedule, PriceEntry, ScheduleError, MAX_PRICE_ENTRIES};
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

pub use ostia_frames_proved::consts::{
    APPROVE_EXECUTION, APPROVE_PAYMENT, APPROVE_SCOPE_MASK, ATOMIC_BATCH_FLAG, FLOOR_TOKEN_COST,
    FRAME_TX_INTRINSIC_COST, FRAME_TX_PER_FRAME_COST, FRAME_TX_TYPE, MAX_FRAMES,
    MAX_REFUND_QUOTIENT, NEW_ACCOUNT_GAS, STANDARD_TOKEN_COST, TX_MAX_GAS_LIMIT, TX_VALUE_COST,
    WARM_ACCESS_GAS,
};
pub const ENTRY_POINT: Address = addr(0xaa);
pub const EXPIRY_VERIFIER: Address = [
    0x81, 0x41, 0x3f, 0x0c, 0xf1, 0x2e, 0x9b, 0x6a, 0x49, 0xb1, 0xd0, 0x43, 0x9e, 0x08, 0x1c, 0x57,
    0x7d, 0x57, 0xff, 0xff,
];
pub const EXPIRY_DATA_LENGTH: usize = 8;
pub const MLDSA65_VERIFIER: Address = addr16(0x7713);
pub const MLDSA87_VERIFIER: Address = addr16(0x7714);
pub const OP_APPROVE: u8 = 0xaa;
pub const OP_TXPARAM: u8 = 0xb0;
pub const OP_FRAMEDATALOAD: u8 = 0xb1;
pub const OP_FRAMEDATACOPY: u8 = 0xb2;
pub const OP_FRAMEPARAM: u8 = 0xb3;
pub const OP_HASCLAIM: u8 = 0xb4;
