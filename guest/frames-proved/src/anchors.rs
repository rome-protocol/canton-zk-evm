// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The gas anchors of a transaction, and the start checks.

use crate::consts::{
    FLOOR_TOKEN_COST, FRAME_TX_INTRINSIC_COST, FRAME_TX_PER_FRAME_COST, STANDARD_TOKEN_COST,
    TX_VALUE_COST,
};
use crate::error::FrameError;
use crate::types::{Address, Data, Frame, FrameTx, Mode};
use crate::u256::U256;

/// Gas anchors of a transaction, from its fields alone. One dimension: state limits are 0, so
/// `max_gas` equals `execution_reservation`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Anchors {
    pub intrinsic: u64,
    pub calldata_floor: u64,
    /// `intrinsic` plus the sum of the execution limits.
    pub standard_gas_limit: u64,
    pub max_gas: u64,
    /// What must fit the block: `max(intrinsic + sum of exec limits, calldata_floor)`.
    pub execution_reservation: u64,
}

pub struct Wide {
    pub intrinsic: u128,
    pub floor: u128,
    pub exec_sum: u128,
}

/// The length of the claim of a proof frame's `data`: its first 64 bytes, or all of it when shorter. The rest is the proof.
pub fn claim_len(len: usize) -> usize {
    if len < 64 {
        len
    } else {
        64
    }
}

/// Tokens of the first `n` bytes of `d`, which has at least that many: a zero byte counts 1, any other 4.
pub fn tokens_in<D: Data>(d: D, n: usize) -> u128 {
    let mut t = 0u128;
    let mut i = 0;
    while i < n && i < d.len() {
        t += if d.byte(i) == 0 { 1 } else { 4 };
        i += 1;
    }
    t
}

pub fn value_cost<D>(f: &Frame<D>, sender: &Address) -> u128 {
    if f.value.is_zero() {
        0
    } else {
        match f.target {
            Some(t) => {
                if t != *sender {
                    TX_VALUE_COST as u128
                } else {
                    0
                }
            }
            None => 0,
        }
    }
}

/// The anchors over 128 bits, before they are narrowed to 64.
pub fn wide<D: Data>(tx: &FrameTx<D>) -> Wide {
    wide_over(tx.frames, tx.count(), tx.sender)
}

// The loops of this crate carry no reference: Aeneas translates none that does, so they take the frames by value and read bytes through `Data`.
fn wide_over<D: Data>(frames: [Frame<D>; 64], count: usize, sender: Address) -> Wide {
    let n = count as u128;
    let mut data_weight = 0u128;
    let mut data_bytes = 0u128;
    let mut values = 0u128;
    let mut exec_sum = 0u128;
    let mut i = 0;
    while i < count && i < 64 {
        let f = frames[i];
        let len = f.data.len();
        if f.mode == Mode::Proof {
            // The proof is priced as if all non-zero: its cost is a function of its length alone.
            let c = claim_len(len);
            data_weight += tokens_in(f.data, c) + 4 * (len - c) as u128;
        } else {
            data_weight += tokens_in(f.data, len);
        }
        data_bytes += len as u128;
        values += value_cost(&f, &sender);
        exec_sum += f.exec_limit as u128;
        i += 1;
    }
    let base = FRAME_TX_INTRINSIC_COST as u128 + n * FRAME_TX_PER_FRAME_COST as u128 + values;
    Wide {
        intrinsic: base + STANDARD_TOKEN_COST as u128 * data_weight,
        floor: base + FLOOR_TOKEN_COST as u128 * 4 * data_bytes,
        exec_sum,
    }
}

fn narrow(v: u128) -> Result<u64, FrameError> {
    if v > 0xffff_ffff_ffff_ffff {
        Err(FrameError::Overflow)
    } else {
        Ok(v as u64)
    }
}

pub fn to_anchors(w: &Wide) -> Result<Anchors, FrameError> {
    let standard = w.intrinsic + w.exec_sum;
    let reservation = if standard >= w.floor {
        standard
    } else {
        w.floor
    };
    Ok(Anchors {
        intrinsic: narrow(w.intrinsic)?,
        calldata_floor: narrow(w.floor)?,
        standard_gas_limit: narrow(standard)?,
        max_gas: narrow(reservation)?,
        execution_reservation: narrow(reservation)?,
    })
}

/// The same arithmetic as the static rules' anchors, without the checks. All in 128 bits, so a
/// sum near 2^64 is an error, never a wrap.
pub fn anchors_of<D: Data>(tx: &FrameTx<D>) -> Result<Anchors, FrameError> {
    to_anchors(&wide(tx))
}

/// `chain_id` equals CHAINID, and `nonce` equals the sender's nonce at the start.
pub fn check_start<D>(tx: &FrameTx<D>, chain_id: u64, sender_nonce: u64) -> Result<(), FrameError> {
    if tx.chain_id != U256::from_u64(chain_id) {
        return Err(FrameError::WrongChainId);
    }
    if tx.nonce != sender_nonce {
        return Err(FrameError::WrongNonce);
    }
    Ok(())
}
