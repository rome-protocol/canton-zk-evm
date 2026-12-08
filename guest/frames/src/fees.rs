// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The fee budget, the settlement, the block-gas comparison and the new-account test.

use crate::checks::Anchors;
use crate::error::Error;
use crate::frameloop::FrameUsed;
use crate::tx::FrameTx;
use crate::{MAX_REFUND_QUOTIENT, NEW_ACCOUNT_GAS, U256};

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
pub fn fees(tx: &FrameTx<'_>, a: &Anchors, base_fee_per_gas: &U256) -> Result<Fees, Error> {
    if a.max_gas == 0 {
        return Err(Error::Overflow);
    }
    let required_max_fee = match base_fee_per_gas.checked_mul_u64(a.max_gas) {
        Some(r) if r <= tx.max_fee => r,
        _ => return Err(Error::InsufficientMaxFee),
    };
    let headroom = tx
        .max_fee
        .checked_sub(&required_max_fee)
        .ok_or(Error::Overflow)?;
    let max_priority_fee = tx
        .max_priority_fee_per_gas
        .min_mul_u64(a.max_gas, &headroom);
    let max_cost = required_max_fee
        .checked_add(&max_priority_fee)
        .ok_or(Error::Overflow)?;
    let gas_price = base_fee_per_gas
        .checked_add(&max_priority_fee.div_u64(a.max_gas))
        .ok_or(Error::Overflow)?;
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

/// Settlement in one dimension. `used` is `FrameLoop::used()`: a proof frame's usage is its
/// whole limit and a skipped frame's is 0.
pub fn settle(
    tx: &FrameTx<'_>,
    a: &Anchors,
    f: &Fees,
    used: &[FrameUsed],
    refund_counter: u64,
    base_fee_per_gas: &U256,
) -> Result<Settlement, Error> {
    let frames = tx.frames();
    if used.len() != frames.len() {
        return Err(Error::FrameCount);
    }
    let mut unused = 0u64;
    for (fr, u) in frames.iter().zip(used) {
        let left = fr.exec_limit.saturating_sub(u.gas_used);
        unused = unused.checked_add(left).ok_or(Error::Overflow)?;
    }
    let before = a
        .standard_gas_limit
        .checked_sub(unused)
        .ok_or(Error::Overflow)?;
    let applied_refund = refund_counter.min(before / MAX_REFUND_QUOTIENT);
    let gas_used = (before - applied_refund).max(a.calldata_floor);
    let base_fee_paid = base_fee_per_gas
        .checked_mul_u64(gas_used)
        .ok_or(Error::Overflow)?;
    let tip_room = f
        .max_cost
        .checked_sub(&base_fee_paid)
        .ok_or(Error::Overflow)?;
    let priority_fee_paid = tx.max_priority_fee_per_gas.min_mul_u64(gas_used, &tip_room);
    let payer_refund = tip_room
        .checked_sub(&priority_fee_paid)
        .ok_or(Error::Overflow)?;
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
    match block_gas_limit.checked_sub(block_gas_used) {
        Some(left) => a.execution_reservation <= left,
        None => false,
    }
}

/// EIP-161's "dead": no code, nonce 0, balance 0.
pub fn is_dead(nonce: u64, balance: &U256, has_code: bool) -> bool {
    nonce == 0 && balance.is_zero() && !has_code
}

/// The new-account charge of a frame with value: `NEW_ACCOUNT_GAS` if the value is above 0 and
/// the resolved target is dead, else 0.
pub fn value_charge(value: &U256, target_dead: bool) -> u64 {
    if !value.is_zero() && target_dead {
        NEW_ACCOUNT_GAS
    } else {
        0
    }
}
