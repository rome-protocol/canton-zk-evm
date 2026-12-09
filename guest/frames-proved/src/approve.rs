// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! `APPROVE`'s decision.

use crate::consts::{APPROVE_EXECUTION, APPROVE_PAYMENT, APPROVE_SCOPE_MASK, NEW_ACCOUNT_GAS};
use crate::types::Address;
use crate::u256::U256;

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
    let funded = i.payer_balance.at_least(&i.max_cost);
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
