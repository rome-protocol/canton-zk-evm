// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The static rules, the start checks and the gas anchors of a transaction.

use crate::error::Error;
use crate::rules::Rules;
use crate::tx::{Frame, FrameTx, Mode};
use crate::{
    APPROVE_EXECUTION, APPROVE_SCOPE_MASK, ATOMIC_BATCH_FLAG, EXPIRY_DATA_LENGTH, EXPIRY_VERIFIER,
    FLOOR_TOKEN_COST, FRAME_TX_INTRINSIC_COST, FRAME_TX_PER_FRAME_COST, MAX_FRAMES,
    STANDARD_TOKEN_COST, TX_MAX_GAS_LIMIT, TX_VALUE_COST, U256,
};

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

struct Wide {
    intrinsic: u128,
    floor: u128,
    exec_sum: u128,
}

/// Tokens of a byte string: a zero byte counts 1, any other 4.
fn tokens_in(d: &[u8]) -> u128 {
    d.iter().map(|b| if *b == 0 { 1u128 } else { 4 }).sum()
}

fn value_cost(f: &Frame<'_>, sender: &[u8; 20]) -> u128 {
    match &f.target {
        Some(t) if !f.value.is_zero() && t != sender => TX_VALUE_COST as u128,
        _ => 0,
    }
}

fn wide(tx: &FrameTx<'_>) -> Wide {
    let n = tx.frames().len() as u128;
    let mut data_weight = 0u128;
    let mut data_bytes = 0u128;
    let mut values = 0u128;
    let mut exec_sum = 0u128;
    for f in tx.frames() {
        data_weight += if f.mode == Mode::Proof {
            // The proof is priced as if all non-zero: its cost is a function of its length alone.
            let (claim, proof) = crate::tx::split_proof(f.data);
            tokens_in(claim) + 4 * proof.len() as u128
        } else {
            tokens_in(f.data)
        };
        data_bytes += f.data.len() as u128;
        values += value_cost(f, &tx.sender);
        exec_sum += f.exec_limit as u128;
    }
    let base = FRAME_TX_INTRINSIC_COST as u128 + n * FRAME_TX_PER_FRAME_COST as u128 + values;
    Wide {
        intrinsic: base + STANDARD_TOKEN_COST as u128 * data_weight,
        floor: base + FLOOR_TOKEN_COST as u128 * 4 * data_bytes,
        exec_sum,
    }
}

fn to_anchors(w: &Wide) -> Result<Anchors, Error> {
    let standard = w.intrinsic + w.exec_sum;
    let reservation = standard.max(w.floor);
    let conv = |v: u128| u64::try_from(v).map_err(|_| Error::Overflow);
    Ok(Anchors {
        intrinsic: conv(w.intrinsic)?,
        calldata_floor: conv(w.floor)?,
        standard_gas_limit: conv(standard)?,
        max_gas: conv(reservation)?,
        execution_reservation: conv(reservation)?,
    })
}

/// The same arithmetic as the static rules' anchors, without the checks. All in 128 bits, so a
/// sum near 2^64 is an error, never a wrap.
pub fn anchors(tx: &FrameTx<'_>, _rules: &Rules) -> Result<Anchors, Error> {
    to_anchors(&wide(tx))
}

/// Every static rule, in the EIP's order with the profile's rules where they sit, then the
/// EIP-7825 cap. Pure, no state. Returns the anchors.
pub fn static_checks(tx: &FrameTx<'_>, _rules: &Rules) -> Result<Anchors, Error> {
    if tx.nonce_keys_len != 0 {
        return Err(Error::NonceKeysNotEmpty);
    }
    if tx.nonce == u64::MAX {
        return Err(Error::NonceTooHigh);
    }
    if tx.n_frames == 0 || tx.n_frames > MAX_FRAMES {
        return Err(Error::FrameCount);
    }
    check_blobs(tx)?;
    let frames = tx.frames();
    let mut total_gas = 0u128;
    let mut expiry_seen = false;
    for (i, f) in frames.iter().enumerate() {
        if f.mode != Mode::Sender && !f.value.is_zero() {
            return Err(Error::ValueOnNonSender);
        }
        total_gas += f.exec_limit as u128 + f.state_limit as u128;
        if total_gas >= 1u128 << 64 {
            return Err(Error::TotalFrameGasOverflow);
        }
        if f.mode == Mode::Proof {
            if i != 0 && frames[i - 1].mode != Mode::Proof {
                return Err(Error::ProofNotLeading);
            }
            if f.flags != 0 {
                return Err(Error::ProofFlags);
            }
            if f.state_limit != 0 {
                return Err(Error::ProofStateGas);
            }
            if f.data.len() < 64 {
                return Err(Error::ProofDataShort);
            }
            if f.data[..32] == [0u8; 32] {
                return Err(Error::ProofKeyZero);
            }
        } else if f.flags & !(APPROVE_SCOPE_MASK | ATOMIC_BATCH_FLAG) != 0 {
            return Err(Error::FlagsReserved);
        }
        if f.flags & APPROVE_EXECUTION != 0 && f.target.is_some_and(|t| t != tx.sender) {
            return Err(Error::ApproveExecutionTarget);
        }
        if f.flags & ATOMIC_BATCH_FLAG != 0 {
            if f.mode == Mode::Verify {
                return Err(Error::AtomicOnVerify);
            }
            match frames.get(i + 1) {
                None => return Err(Error::AtomicLast),
                Some(next) if next.mode == Mode::Verify => return Err(Error::AtomicBeforeVerify),
                Some(_) => {}
            }
        }
        let in_batch = f.flags & ATOMIC_BATCH_FLAG != 0
            || (i > 0 && frames[i - 1].flags & ATOMIC_BATCH_FLAG != 0);
        if in_batch && f.flags & APPROVE_SCOPE_MASK != 0 {
            return Err(Error::ApproveScopeInBatch);
        }
        if f.mode == Mode::Verify && f.target == Some(EXPIRY_VERIFIER) {
            if expiry_seen {
                return Err(Error::ExpiryMultiple);
            }
            expiry_seen = true;
            if f.flags != 0 {
                return Err(Error::ExpiryFlags);
            }
            if !f.value.is_zero() {
                return Err(Error::ExpiryValue);
            }
            if f.state_limit != 0 {
                return Err(Error::ExpiryState);
            }
            if f.data.len() != EXPIRY_DATA_LENGTH {
                return Err(Error::ExpiryDataLength);
            }
        }
        // The profile: one gas dimension.
        if f.state_limit != 0 {
            return Err(Error::StateLimitNotZero);
        }
    }
    let w = wide(tx);
    if (w.intrinsic + w.exec_sum).max(w.floor) > TX_MAX_GAS_LIMIT as u128 {
        return Err(Error::GasCapExceeded);
    }
    to_anchors(&w)
}

fn check_blobs(tx: &FrameTx<'_>) -> Result<(), Error> {
    let mut b = tx.blob_raw;
    while !b.is_empty() {
        let Ok(h) = crate::rlp::next_str(&mut b) else {
            return Err(Error::BadBlobHash);
        };
        if h.len() != 32 || h[0] != 0x01 {
            return Err(Error::BadBlobHash);
        }
    }
    if tx.blob_count != 0 {
        return Err(Error::BlobsNotEmpty);
    }
    Ok(())
}

/// `chain_id` equals CHAINID, and `nonce` equals the sender's nonce at the start.
pub fn check_start(tx: &FrameTx<'_>, chain_id: u64, sender_nonce: u64) -> Result<(), Error> {
    if tx.chain_id != U256::from_u64(chain_id) {
        return Err(Error::WrongChainId);
    }
    if tx.nonce != sender_nonce {
        return Err(Error::WrongNonce);
    }
    Ok(())
}
