// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The static rules of a transaction. Its gas anchors and the start checks are in `ostia-frames-proved`.

use crate::error::Error;
use crate::rules::Rules;
use crate::tx::{FrameTx, Mode};
use crate::{
    APPROVE_EXECUTION, APPROVE_SCOPE_MASK, ATOMIC_BATCH_FLAG, EXPIRY_DATA_LENGTH, EXPIRY_VERIFIER,
    MAX_FRAMES, TX_MAX_GAS_LIMIT,
};
use ostia_frames_proved::anchors::{to_anchors, wide};

pub use ostia_frames_proved::anchors::{check_start, Anchors};

/// The same arithmetic as the static rules' anchors, without the checks. All in 128 bits, so a
/// sum near 2^64 is an error, never a wrap.
pub fn anchors(tx: &FrameTx<'_>, _rules: &Rules) -> Result<Anchors, Error> {
    ostia_frames_proved::anchors::anchors_of(tx)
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
