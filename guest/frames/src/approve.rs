// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! `APPROVE`'s decision and the default code of an account with no code.

use crate::claims::ClaimSet;
use crate::tx::{Address, Mode};
use crate::u256::{Word, U256};
use crate::{APPROVE_EXECUTION, APPROVE_PAYMENT, APPROVE_SCOPE_MASK, NEW_ACCOUNT_GAS};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Approval {
    pub sender_approved: bool,
    pub payer: Option<Address>,
}

pub struct ApproveInput {
    /// The stack operand.
    pub scope: U256,
    /// `ADDRESS` of the executing code.
    pub address: Address,
    /// The flags of the transaction frame that is running.
    pub frame_flags: u8,
    /// That frame's resolved target.
    pub resolved_target: Address,
    pub sender: Address,
    /// The balance of `resolved_target` now.
    pub payer_balance: U256,
    /// `is_dead(sender)`.
    pub sender_dead: bool,
    pub max_cost: U256,
}

pub enum ApproveOutcome {
    /// Revert the current call frame.
    Revert,
    Grant {
        next: Approval,
        /// `NEW_ACCOUNT_GAS` when payment is approved and the sender is dead, else 0. The adapter
        /// charges it from the executing call frame's gas first; if it cannot, it halts that call
        /// frame and drops the grant.
        extra_gas: u64,
        /// The adapter raises the sender's nonce by one.
        increment_sender_nonce: bool,
        /// The adapter takes `max_cost` from the payer.
        collect_max_cost: bool,
    },
}

/// Every decision of `APPROVE`. Insufficient balance means `payer_balance < max_cost`.
pub fn approve(cur: &Approval, i: &ApproveInput) -> ApproveOutcome {
    if i.address != i.resolved_target {
        return ApproveOutcome::Revert;
    }
    // A scope with any bit outside the byte can never be one of the frame's allowed scopes.
    let scope = match i.scope.to_u64() {
        Some(s) if s <= 0xff => s as u8,
        _ => return ApproveOutcome::Revert,
    };
    let allowed = i.frame_flags & APPROVE_SCOPE_MASK;
    if scope == 0 || scope & !allowed != 0 {
        return ApproveOutcome::Revert;
    }
    let is_sender = i.resolved_target == i.sender;
    let funded = i.payer_balance >= i.max_cost;
    let charge = if i.sender_dead { NEW_ACCOUNT_GAS } else { 0 };
    match scope {
        APPROVE_EXECUTION => {
            if cur.sender_approved || !is_sender {
                return ApproveOutcome::Revert;
            }
            ApproveOutcome::Grant {
                next: Approval {
                    sender_approved: true,
                    payer: cur.payer,
                },
                extra_gas: 0,
                increment_sender_nonce: false,
                collect_max_cost: false,
            }
        }
        APPROVE_PAYMENT => {
            if cur.payer.is_some() || !funded || !cur.sender_approved {
                return ApproveOutcome::Revert;
            }
            ApproveOutcome::Grant {
                next: Approval {
                    sender_approved: cur.sender_approved,
                    payer: Some(i.resolved_target),
                },
                extra_gas: charge,
                increment_sender_nonce: true,
                collect_max_cost: true,
            }
        }
        _ => {
            if cur.sender_approved || cur.payer.is_some() || !is_sender || !funded {
                return ApproveOutcome::Revert;
            }
            ApproveOutcome::Grant {
                next: Approval {
                    sender_approved: true,
                    payer: Some(i.resolved_target),
                },
                extra_gas: charge,
                increment_sender_nonce: true,
                collect_max_cost: true,
            }
        }
    }
}

/// The key the default code looks up: the address `0x81a1`. It is a lookup key and not a
/// verifier: no claim to it can be in a valid transaction of rule set 1, so the VERIFY branch of
/// a codeless account always reverts.
pub const DEFAULT_CODE_KEY: Address = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x81, 0xa1,
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DefaultCode {
    Revert,
    Return,
    /// Approve the allowed scope: through `approve` like any `APPROVE`.
    Approve(u8),
}

fn pad(a: &Address) -> Word {
    let mut w = [0u8; 32];
    w[12..].copy_from_slice(a);
    w
}

/// What the default code of an account with no code does in a frame. VERIFY, in order: revert if
/// the allowed scope is 0, revert if `data` is not empty, revert unless the transaction proves
/// `(0x81a1, resolved_target, sig_hash)`, else approve the allowed scope. PROOF reverts; SENDER
/// and DEFAULT return. It draws no gas of its own: only the frame's entry access.
pub fn default_code(
    mode: Mode,
    frame_flags: u8,
    data_len: usize,
    claims: &ClaimSet,
    resolved_target: &Address,
    sig_hash: &Word,
) -> DefaultCode {
    match mode {
        Mode::Proof => DefaultCode::Revert,
        Mode::Sender | Mode::Default => DefaultCode::Return,
        Mode::Verify => {
            let scope = frame_flags & APPROVE_SCOPE_MASK;
            if scope == 0 || data_len != 0 {
                return DefaultCode::Revert;
            }
            if !claims.has(&pad(&DEFAULT_CODE_KEY), &pad(resolved_target), sig_hash) {
                return DefaultCode::Revert;
            }
            DefaultCode::Approve(scope)
        }
    }
}
