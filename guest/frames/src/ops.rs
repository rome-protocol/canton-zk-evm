// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The values the six opcodes return, and each opcode's operands and fixed gas.

use crate::frameloop::FrameLoop;
use crate::tx::{FrameTx, Mode};
use crate::u256::{Word, U256};
use crate::{
    FRAME_TX_TYPE, OP_APPROVE, OP_FRAMEDATACOPY, OP_FRAMEDATALOAD, OP_FRAMEPARAM, OP_HASCLAIM,
    OP_TXPARAM,
};

/// An exceptional halt of the current call frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Halt;

/// The opcode, the operands popped from the top of the stack in order, and the fixed gas.
/// `FRAMEDATACOPY`'s gas is 3 + 3 per word + memory expansion, charged as `CALLDATACOPY`;
/// `APPROVE` charges memory expansion only.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct OpInfo {
    pub opcode: u8,
    pub pops: u8,
    pub gas: u64,
}

pub const OPS: [OpInfo; 6] = [
    // offset, length, scope
    OpInfo {
        opcode: OP_APPROVE,
        pops: 3,
        gas: 0,
    },
    // param
    OpInfo {
        opcode: OP_TXPARAM,
        pops: 1,
        gas: 2,
    },
    // offset, frameIndex
    OpInfo {
        opcode: OP_FRAMEDATALOAD,
        pops: 2,
        gas: 3,
    },
    // memOffset, dataOffset, length, frameIndex
    OpInfo {
        opcode: OP_FRAMEDATACOPY,
        pops: 4,
        gas: 3,
    },
    // frameIndex (top), param
    OpInfo {
        opcode: OP_FRAMEPARAM,
        pops: 2,
        gas: 2,
    },
    // verifier (top), key, msg
    OpInfo {
        opcode: OP_HASCLAIM,
        pops: 3,
        gas: 3,
    },
];

fn as_index(v: &U256) -> Result<usize, Halt> {
    usize::try_from(v.to_u64().ok_or(Halt)?).map_err(|_| Halt)
}

fn address_word(a: &[u8; 20]) -> U256 {
    let mut w = [0u8; 32];
    w[12..].copy_from_slice(a);
    U256::from_be_bytes(&w)
}

/// `TXPARAM`: `cur` is the executing transaction frame (also in nested calls). Defined values are
/// 0x00 to 0x04 and 0x07 to 0x0B; any other halts. In the profile the values of 0x07 and 0x0B
/// are 0, because blobs are empty and state limits are 0.
pub fn txparam(tx: &FrameTx<'_>, cur: usize, sig_hash: &Word, param: &U256) -> Result<U256, Halt> {
    let p = param.to_u64().ok_or(Halt)?;
    Ok(match p {
        0x00 => U256::from_u64(FRAME_TX_TYPE as u64),
        0x01 => U256::from_u64(tx.nonce),
        0x02 => address_word(&tx.sender),
        0x03 => tx.max_priority_fee_per_gas,
        0x04 => tx.max_fee,
        0x07 => U256::from_u64(tx.blob_count as u64),
        0x08 => U256::from_be_bytes(sig_hash),
        0x09 => U256::from_u64(tx.n_frames as u64),
        0x0a => U256::from_u64(cur as u64),
        0x0b => U256::ZERO,
        _ => return Err(Halt),
    })
}

/// `FRAMEPARAM`. Halts on an index out of range, an undefined param, and on 0x05, 0x0A and 0x0B
/// for the current or a later frame.
pub fn frameparam(
    tx: &FrameTx<'_>,
    lp: &FrameLoop,
    cur: usize,
    index: &U256,
    param: &U256,
) -> Result<U256, Halt> {
    let idx = as_index(index)?;
    let f = tx.frames().get(idx).ok_or(Halt)?;
    let p = param.to_u64().ok_or(Halt)?;
    let done = idx < cur;
    Ok(match p {
        0x00 => address_word(&tx.resolved_target(idx)),
        0x01 => U256::from_u64(f.exec_limit),
        0x02 => U256::from_u64(f.mode as u64),
        0x03 => U256::from_u64(f.flags as u64),
        0x04 => U256::from_u64(f.data.len() as u64),
        0x05 => {
            let s = lp.status(idx).filter(|_| done).ok_or(Halt)?;
            U256::from_u64(s as u64)
        }
        0x06 => U256::from_u64((f.flags & 0x3) as u64),
        0x07 => U256::from_u64(((f.flags >> 2) & 1) as u64),
        0x08 => f.value,
        0x09 => U256::from_u64(f.state_limit),
        0x0a => {
            let g = lp.gas_used(idx).filter(|_| done).ok_or(Halt)?;
            U256::from_u64(g)
        }
        0x0b => {
            lp.status(idx).filter(|_| done).ok_or(Halt)?;
            U256::ZERO
        }
        _ => return Err(Halt),
    })
}

/// The `data` that `FRAMEDATALOAD` and `FRAMEDATACOPY` read: halts when the current frame is a
/// proof frame, when the index is out of range, and when the frame read is a proof frame; also
/// for a zero-length copy. The adapter applies `CALLDATALOAD` and `CALLDATACOPY` semantics.
pub fn framedata<'a>(tx: &FrameTx<'a>, cur: usize, index: &U256) -> Result<&'a [u8], Halt> {
    let here = tx.frames().get(cur).ok_or(Halt)?;
    if here.mode == Mode::Proof {
        return Err(Halt);
    }
    let idx = as_index(index)?;
    let f = tx.frames().get(idx).ok_or(Halt)?;
    if f.mode == Mode::Proof {
        return Err(Halt);
    }
    Ok(f.data)
}
