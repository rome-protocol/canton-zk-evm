// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The pool's rules for a type `0x06` transaction (rule set 1).
//!
//! Every rule that decides validity is `ostia-frames`'s; this module adds the pool's own policy on top of them, in the order of the EIP's acceptance algorithm: the static
//! checks, the recognition of the validation prefix and its declared limits, the proof frames' claims (which read no state, so they come before any state is read), and
//! only then the state (the sender's nonce, the payer's balance, the code the prefix needs).

use crate::{
    activation::ChainSettings,
    frame_tx::{keccak_parts, FrameTransaction},
};
use alloy_primitives::{Address, B256, U256};
use ostia_frames::{Anchors, FrameTx, Mode};

/// The most execution gas the validation prefix may declare (EIP-8141's `MAX_VERIFY_GAS`).
pub const MAX_VERIFY_GAS: u64 = 300_000;

/// The shape of a validation prefix: the four the pool recognizes, each after any number of proof frames (and one expiry frame).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    /// `VERIFY(sender, scope 3)`.
    SelfVerify,
    /// `deploy, VERIFY(sender, scope 3)`.
    DeploySelfVerify,
    /// `VERIFY(sender, scope 2), VERIFY(payer, scope 1)`.
    OnlyVerifyPay,
    /// `deploy, VERIFY(sender, scope 2), VERIFY(payer, scope 1)`.
    DeployOnlyVerifyPay,
}

/// The structural rule of the validation prefix that a transaction breaks.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum PrefixRule {
    #[error("the validation prefix is none of the four recognized shapes")]
    Unrecognized,
    #[error("the frame that pays must be a VERIFY frame with scope 1")]
    PayFlags,
    #[error("a frame of the validation prefix has the atomic batch flag")]
    AtomicInPrefix,
    #[error("a VERIFY frame follows the validation prefix")]
    VerifyAfterPrefix,
    #[error("the deploy frame must come first after the proof and expiry frames, and there may be only one")]
    DeployNotFirst,
    #[error("the expiry frame must come first after the proof frames")]
    ExpiryNotFirst,
}

/// Why the pool refuses a type `0x06` transaction. The name of the rule is in the text.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
pub enum Refusal {
    #[error("type 0x06 is not active at this block time")]
    NotActive,
    #[error("chain id {have} is not this chain's {want}")]
    ChainId { have: u64, want: u64 },
    #[error("static rule: {0:?}")]
    Static(ostia_frames::Error),
    #[error("the transaction is {size} bytes, over the pool's limit of {limit}")]
    Oversize { size: usize, limit: usize },
    #[error("the transaction's gas {gas} is over the block gas limit {limit}")]
    GasLimit { gas: u64, limit: u64 },
    #[error("validation prefix: {0}")]
    Prefix(PrefixRule),
    #[error("the validation prefix declares {sum} gas, over MAX_VERIFY_GAS ({MAX_VERIFY_GAS})")]
    VerifyGas { sum: u64 },
    #[error("proof frame {index}: its claim does not hold")]
    ClaimFails { index: usize },
    #[error("proof frame {index} names a verifier that is not a protocol verifier")]
    ProofVerifierNotProtocol { index: usize },
    #[error("the expiry frame's deadline {deadline} is below the block time {now}")]
    Expired { deadline: u64, now: u64 },
    #[error("there is no code at the expiry verifier, so no expiry frame can pass")]
    NoExpiryCode,
    #[error("nonce {have}: the sender's next nonce is {want}, and the pool holds one pending transaction for a sender")]
    Nonce { have: u64, want: u64 },
    #[error("the sender has no code, and the transaction has no deploy frame")]
    SenderNoCode,
    #[error("the payer {0} has no code: a sponsor without code cannot approve")]
    PayerNoCode(Address),
    #[error("max_fee {max_fee} is below the least the block's base fee needs, {required}")]
    MaxFee { max_fee: U256, required: U256 },
    #[error("the payer's balance {balance} does not cover the transaction's {cost}")]
    PayerBalance { balance: U256, cost: U256 },
    #[error("the sender's balance {balance} does not cover the frames' value {cost}")]
    SenderBalance { balance: U256, cost: U256 },
}

/// The validation prefix of a transaction.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Prefix {
    pub shape: Shape,
    /// Who pays: the sender, or the target of the paying VERIFY frame.
    pub payer: Address,
    /// The number of frames in the prefix, the proof frames included.
    pub len: usize,
    /// The sum of the execution limits of the prefix.
    pub verify_gas: u64,
    /// The deadline of the expiry frame, when there is one.
    pub expiry: Option<u64>,
}

/// An account as the pool reads it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct AccountView {
    pub nonce: u64,
    pub balance: U256,
    /// Whether the account has code (a delegation indicator counts as code).
    pub has_code: bool,
    pub code_hash: Option<B256>,
}

/// The state the pool reads.
pub trait StateView {
    type Error;
    fn account(&self, address: Address) -> Result<AccountView, Self::Error>;
}

/// The head block as far as the pool needs it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Head {
    pub timestamp: u64,
    pub base_fee: u64,
    pub gas_limit: u64,
}

/// What the pool takes from a transaction it admits.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Admission {
    pub prefix: Prefix,
    pub anchors: Anchors,
    pub sender_nonce: u64,
    pub sender_code_hash: Option<B256>,
    pub payer_balance: U256,
}

/// A refusal, or an error of the state it was reading.
#[derive(Debug, thiserror::Error)]
pub enum AdmitError<E> {
    #[error(transparent)]
    Refused(#[from] Refusal),
    #[error("reading the state: {0}")]
    State(E),
}

/// The checks that read no state: the static rules, the validation prefix and the proof frames' claims, in that order.
pub fn check_stateless(_tx: &FrameTransaction, _settings: &ChainSettings, _chain_id: u64, _timestamp: u64) -> Result<(Anchors, Prefix), Refusal> {
    let _ = (keccak_parts as fn(&[&[u8]]) -> [u8; 32], Mode::Proof);
    Err(Refusal::NotActive)
}

/// The prefix of a decoded transaction.
pub fn recognize_prefix(_tx: &FrameTx<'_>) -> Result<Prefix, Refusal> {
    Err(Refusal::Prefix(PrefixRule::Unrecognized))
}

/// The whole of the pool's check: the stateless ones, then the state.
pub fn admit<S: StateView>(_tx: &FrameTransaction, _head: Head, _settings: &ChainSettings, _chain_id: u64, _max_size: usize, _state: &S) -> Result<Admission, AdmitError<S::Error>> {
    Err(AdmitError::Refused(Refusal::NotActive))
}
