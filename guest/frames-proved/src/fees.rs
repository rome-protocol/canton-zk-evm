// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The fee budget, the settlement, the block-gas comparison and the new-account test.

use crate::anchors::Anchors;
use crate::consts::{MAX_REFUND_QUOTIENT, NEW_ACCOUNT_GAS};
use crate::error::FrameError;
use crate::frameloop::FrameUsed;
use crate::types::{Data, Frame, FrameTx};
use crate::u256::U256;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Fees {
    pub required_max_fee: U256,
    pub max_priority_fee: U256,
    pub max_cost: U256,
    /// What `GASPRICE` returns in every frame.
    pub gas_price: U256,
}

/// `required_max_fee = max_gas * base_fee` (no blob term); `max_priority_fee =
/// min(max_priority_fee_per_gas * max_gas, max_fee - required_max_fee)` over unbounded integers;
/// `max_cost = required + priority`; `gas_price = base_fee + max_priority_fee / max_gas`.
/// `InsufficientMaxFee` if `max_fee < required_max_fee`, which includes a product that does not
/// fit in 256 bits. No `Overflow` for a transaction that passed `static_checks`.
pub fn fees<D>(tx: &FrameTx<D>, a: &Anchors, base_fee_per_gas: &U256) -> Result<Fees, FrameError> {
    if a.max_gas == 0 {
        return Err(FrameError::Overflow);
    }
    let required_max_fee = match base_fee_per_gas.checked_mul_u64(a.max_gas) {
        Some(r) => {
            if tx.max_fee.at_least(&r) {
                r
            } else {
                return Err(FrameError::InsufficientMaxFee);
            }
        }
        None => return Err(FrameError::InsufficientMaxFee),
    };
    let headroom = match tx.max_fee.checked_sub(&required_max_fee) {
        Some(h) => h,
        None => return Err(FrameError::Overflow),
    };
    let max_priority_fee = tx
        .max_priority_fee_per_gas
        .min_mul_u64(a.max_gas, &headroom);
    let max_cost = match required_max_fee.checked_add(&max_priority_fee) {
        Some(c) => c,
        None => return Err(FrameError::Overflow),
    };
    let gas_price = match base_fee_per_gas.checked_add(&max_priority_fee.div_u64(a.max_gas)) {
        Some(g) => g,
        None => return Err(FrameError::Overflow),
    };
    Ok(Fees {
        required_max_fee,
        max_priority_fee,
        max_cost,
        gas_price,
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Settlement {
    pub tx_unused_gas: u64,
    pub gas_used_before_refund: u64,
    pub applied_refund: u64,
    pub gas_used: u64,
    pub base_fee_paid: U256,
    pub priority_fee_paid: U256,
    pub payer_refund: U256,
}

/// The sum of what each frame left of its limit, over 128 bits: at most 64 terms below 2^64.
fn left_over<D: Data>(frames: [Frame<D>; 64], count: usize, used: &[FrameUsed]) -> u128 {
    let mut left_sum = 0u128;
    let mut i = 0;
    while i < count && i < 64 && i < used.len() {
        let limit = frames[i].exec_limit;
        let spent = used[i].gas_used;
        if limit > spent {
            left_sum += (limit - spent) as u128;
        }
        i += 1;
    }
    left_sum
}

/// Settlement in one dimension. `used` is `FrameLoop::used()`: a proof frame's usage is its
/// whole limit and a skipped frame's is 0.
pub fn settle<D: Data>(
    tx: &FrameTx<D>,
    a: &Anchors,
    f: &Fees,
    used: &[FrameUsed],
    refund_counter: u64,
    base_fee_per_gas: &U256,
) -> Result<Settlement, FrameError> {
    let frames = tx.frames();
    if used.len() != frames.len() {
        return Err(FrameError::FrameCount);
    }
    let left_sum = left_over(tx.frames, tx.count(), used);
    if left_sum > 0xffff_ffff_ffff_ffff {
        return Err(FrameError::Overflow);
    }
    let unused = left_sum as u64;
    if unused > a.standard_gas_limit {
        return Err(FrameError::Overflow);
    }
    let before = a.standard_gas_limit - unused;
    let cap = before / MAX_REFUND_QUOTIENT;
    let applied_refund = if refund_counter < cap {
        refund_counter
    } else {
        cap
    };
    let net = before - applied_refund;
    let gas_used = if net >= a.calldata_floor {
        net
    } else {
        a.calldata_floor
    };
    let base_fee_paid = match base_fee_per_gas.checked_mul_u64(gas_used) {
        Some(b) => b,
        None => return Err(FrameError::Overflow),
    };
    let tip_room = match f.max_cost.checked_sub(&base_fee_paid) {
        Some(t) => t,
        None => return Err(FrameError::Overflow),
    };
    let priority_fee_paid = tx.max_priority_fee_per_gas.min_mul_u64(gas_used, &tip_room);
    let payer_refund = match tip_room.checked_sub(&priority_fee_paid) {
        Some(r) => r,
        None => return Err(FrameError::Overflow),
    };
    Ok(Settlement {
        tx_unused_gas: unused,
        gas_used_before_refund: before,
        applied_refund,
        gas_used,
        base_fee_paid,
        priority_fee_paid,
        payer_refund,
    })
}

/// The block counts what the payer is charged (Osaka's rule), not the figure before the refund.
pub fn block_gas_used(s: &Settlement) -> u64 {
    s.gas_used
}

/// Whether the transaction may be in the block: `execution_reservation` must fit what is left of
/// the block's gas. False when `block_gas_used` is above the limit.
pub fn fits_block(a: &Anchors, block_gas_limit: u64, block_gas_used: u64) -> bool {
    if block_gas_limit >= block_gas_used {
        a.execution_reservation <= block_gas_limit - block_gas_used
    } else {
        false
    }
}

/// EIP-161's "dead": no code, nonce 0, balance 0.
pub fn is_dead(nonce: u64, balance: &U256, has_code: bool) -> bool {
    nonce == 0 && balance.is_zero() && !has_code
}

/// The new-account charge of a frame with value: `NEW_ACCOUNT_GAS` if the value is above 0 and
/// the resolved target is dead, else 0.
pub fn value_charge(value: &U256, dead: bool) -> u64 {
    if !value.is_zero() && dead {
        NEW_ACCOUNT_GAS
    } else {
        0
    }
}
