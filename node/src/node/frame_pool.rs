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
use alloy_consensus::Transaction;
use alloy_primitives::{Address, B256, U256};
use ostia_frames::{Anchors, FrameTx, Mode, APPROVE_EXECUTION, APPROVE_PAYMENT, APPROVE_SCOPE_MASK, ATOMIC_BATCH_FLAG, EXPIRY_DATA_LENGTH, EXPIRY_VERIFIER};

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
    pub sender_balance: U256,
}

/// A refusal, or an error of the state it was reading.
#[derive(Debug, thiserror::Error)]
pub enum AdmitError<E> {
    #[error(transparent)]
    Refused(#[from] Refusal),
    #[error("reading the state: {0}")]
    State(E),
}

/// The checks that read no state: the chain id, the static rules, the validation prefix and its declared gas, and the proof frames' claims, in that order. Before the
/// first rule set's time (or with no `ostiaFrames`) the type is not a transaction type.
pub fn check_stateless(tx: &FrameTransaction, settings: &ChainSettings, chain_id: u64, timestamp: u64) -> Result<(Anchors, Prefix), Refusal> {
    let rules = ostia_frames::rules_at(settings.frames.as_ref(), settings.mldsa.as_ref(), timestamp).ok_or(Refusal::NotActive)?;
    let have = Transaction::chain_id(tx).unwrap_or(u64::MAX);
    if have != chain_id {
        return Err(Refusal::ChainId { have, want: chain_id });
    }
    tx.with_fields(|fields| {
        let anchors = ostia_frames::static_checks(fields, &rules).map_err(Refusal::Static)?;
        let prefix = recognize_prefix(fields)?;
        if prefix.verify_gas > MAX_VERIFY_GAS {
            return Err(Refusal::VerifyGas { sum: prefix.verify_gas });
        }
        // The claims of the protocol verifiers read no state, so they are checked here, in order, and the first that fails stops the check.
        let sig_hash = tx.sig_hash().0;
        for (index, frame) in fields.frames().iter().enumerate() {
            if frame.mode != Mode::Proof {
                continue;
            }
            match ostia_frames::eval_proof_frame(&rules, fields, index, &sig_hash, keccak_parts) {
                ostia_frames::ProofEval::Holds => {}
                ostia_frames::ProofEval::Fails => return Err(Refusal::ClaimFails { index }),
                // A contract verifier needs a run of its code in a pure context, which the pool does not do: the pool takes only what it can check in full.
                ostia_frames::ProofEval::ContractVerifier => return Err(Refusal::ProofVerifierNotProtocol { index }),
            }
        }
        Ok((anchors, prefix))
    })
}

/// The validation prefix of a decoded transaction: the proof frames, at most one expiry frame, at most one deploy frame, and then one of the two approving shapes.
/// A rule of the EIP's structure (E:1011-1022) that the shape does not already hold is named in the refusal.
pub fn recognize_prefix(tx: &FrameTx<'_>) -> Result<Prefix, Refusal> {
    let frames = tx.frames();
    let is_expiry = |f: &ostia_frames::Frame<'_>| f.mode == Mode::Verify && f.target == Some(EXPIRY_VERIFIER);
    let mut i = 0;
    while i < frames.len() && frames[i].mode == Mode::Proof {
        i += 1;
    }
    let mut expiry = None;
    if frames.get(i).is_some_and(is_expiry) {
        let data = frames[i].data;
        expiry = data.get(..EXPIRY_DATA_LENGTH).and_then(|d| <[u8; 8]>::try_from(d).ok()).map(u64::from_be_bytes);
        i += 1;
    }
    if frames[i..].iter().any(is_expiry) {
        return Err(Refusal::Prefix(PrefixRule::ExpiryNotFirst));
    }
    let mut deploy = false;
    if frames.get(i).is_some_and(|f| f.mode == Mode::Default) {
        if frames[i].flags & ATOMIC_BATCH_FLAG != 0 {
            return Err(Refusal::Prefix(PrefixRule::AtomicInPrefix));
        }
        deploy = true;
        i += 1;
        if frames.get(i).is_some_and(|f| f.mode == Mode::Default) {
            return Err(Refusal::Prefix(PrefixRule::DeployNotFirst));
        }
    }
    let Some(approve) = frames.get(i).filter(|f| f.mode == Mode::Verify) else {
        return Err(Refusal::Prefix(PrefixRule::Unrecognized));
    };
    let (shape, payer, len) = match approve.flags & APPROVE_SCOPE_MASK {
        // Approve and pay: the sender's own VERIFY frame (the static rules hold its target to the sender or none).
        scope if scope == APPROVE_EXECUTION | APPROVE_PAYMENT => (if deploy { Shape::DeploySelfVerify } else { Shape::SelfVerify }, tx.sender, i + 1),
        APPROVE_EXECUTION => {
            let Some(pay) = frames.get(i + 1) else {
                return Err(Refusal::Prefix(PrefixRule::Unrecognized));
            };
            if pay.mode != Mode::Verify || pay.flags != APPROVE_PAYMENT {
                return Err(Refusal::Prefix(PrefixRule::PayFlags));
            }
            (if deploy { Shape::DeployOnlyVerifyPay } else { Shape::OnlyVerifyPay }, pay.target.unwrap_or(tx.sender), i + 2)
        }
        _ => return Err(Refusal::Prefix(PrefixRule::Unrecognized)),
    };
    if frames[..len].iter().any(|f| f.flags & ATOMIC_BATCH_FLAG != 0) {
        return Err(Refusal::Prefix(PrefixRule::AtomicInPrefix));
    }
    if frames[len..].iter().any(|f| f.mode == Mode::Verify) {
        return Err(Refusal::Prefix(PrefixRule::VerifyAfterPrefix));
    }
    let verify_gas = frames[..len].iter().fold(0u64, |sum, f| sum.saturating_add(f.exec_limit));
    Ok(Prefix { shape, payer: Address::from(payer), len, verify_gas, expiry })
}

/// The whole of the pool's check: the size, the checks that read no state, then the block (gas limit, deadline, fees), and only then the state: the sender's next nonce
/// (one pending transaction for a sender, so the nonce is the next one), the code the prefix needs, and the balances.
pub fn admit<S: StateView>(tx: &FrameTransaction, head: Head, settings: &ChainSettings, chain_id: u64, max_size: usize, state: &S) -> Result<Admission, AdmitError<S::Error>> {
    let size = tx.as_bytes().len();
    if size > max_size {
        return Err(Refusal::Oversize { size, limit: max_size }.into());
    }
    let (anchors, prefix) = check_stateless(tx, settings, chain_id, head.timestamp)?;
    if anchors.execution_reservation > head.gas_limit {
        return Err(Refusal::GasLimit { gas: anchors.execution_reservation, limit: head.gas_limit }.into());
    }
    if let Some(deadline) = prefix.expiry.filter(|deadline| *deadline < head.timestamp) {
        return Err(Refusal::Expired { deadline, now: head.timestamp }.into());
    }
    let max_fee = tx.with_fields(|fields| {
        match ostia_frames::fees(fields, &anchors, &ostia_frames::U256::from_u64(head.base_fee)) {
            Ok(_) => Ok(U256::from_be_bytes(fields.max_fee.to_be_bytes())),
            Err(ostia_frames::Error::InsufficientMaxFee) => {
                Err(Refusal::MaxFee { max_fee: U256::from_be_bytes(fields.max_fee.to_be_bytes()), required: U256::from(head.base_fee) * U256::from(anchors.execution_reservation) })
            }
            Err(other) => Err(Refusal::Static(other)),
        }
    })?;
    let sender = tx.sender();
    let sender_account = state.account(sender).map_err(AdmitError::State)?;
    if tx.nonce() != sender_account.nonce {
        return Err(Refusal::Nonce { have: tx.nonce(), want: sender_account.nonce }.into());
    }
    let deploys = matches!(prefix.shape, Shape::DeploySelfVerify | Shape::DeployOnlyVerifyPay);
    if !deploys && !sender_account.has_code {
        return Err(Refusal::SenderNoCode.into());
    }
    if prefix.expiry.is_some() && !state.account(Address::new(EXPIRY_VERIFIER)).map_err(AdmitError::State)?.has_code {
        return Err(Refusal::NoExpiryCode.into());
    }
    let value = Transaction::value(tx);
    let payer_account = if prefix.payer == sender {
        sender_account
    } else {
        let payer_account = state.account(prefix.payer).map_err(AdmitError::State)?;
        if !payer_account.has_code {
            return Err(Refusal::PayerNoCode(prefix.payer).into());
        }
        payer_account
    };
    if prefix.payer == sender {
        let cost = max_fee.saturating_add(value);
        if payer_account.balance < cost {
            return Err(Refusal::PayerBalance { balance: payer_account.balance, cost }.into());
        }
    } else {
        if payer_account.balance < max_fee {
            return Err(Refusal::PayerBalance { balance: payer_account.balance, cost: max_fee }.into());
        }
        if sender_account.balance < value {
            return Err(Refusal::SenderBalance { balance: sender_account.balance, cost: value }.into());
        }
    }
    Ok(Admission { prefix, anchors, sender_nonce: sender_account.nonce, sender_code_hash: sender_account.code_hash, payer_balance: payer_account.balance, sender_balance: sender_account.balance })
}
