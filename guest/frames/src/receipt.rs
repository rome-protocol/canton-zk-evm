// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The receipt payload: `0x06 || rlp([cumulative_gas_used, payer, [[status, [execution, state],
//! logs], ...]])`. It has no transaction-level status.

use crate::error::Error;
use crate::frameloop::Status;
use crate::tx::{header_len, uint_len, Address};
use crate::FRAME_TX_TYPE;

pub struct FrameReceipt<'a> {
    pub status: Status,
    pub gas_used_execution: u64,
    /// Always 0 in rule set 1.
    pub gas_used_state: u64,
    /// The RLP of the frame's log list, made by the adapter.
    pub logs_rlp: &'a [u8],
}

/// The RLP of an empty log list.
const NO_LOGS: &[u8] = &[0xc0];

fn frame_payload(f: &FrameReceipt<'_>) -> (usize, usize) {
    let gas = uint_len(f.gas_used_execution) + uint_len(f.gas_used_state);
    (gas, uint_len(f.status as u64) + 1 + gas + f.logs_rlp.len())
}

fn frames_payload(frames: &[FrameReceipt<'_>]) -> usize {
    frames
        .iter()
        .map(|f| {
            let p = frame_payload(f).1;
            header_len(p) + p
        })
        .sum()
}

fn payload_len(cumulative: u64, frames: &[FrameReceipt<'_>]) -> (usize, usize) {
    let fp = frames_payload(frames);
    (fp, uint_len(cumulative) + 21 + header_len(fp) + fp)
}

pub fn receipt_len(
    cumulative_gas_used: u64,
    _payer: &Address,
    frames: &[FrameReceipt<'_>],
) -> usize {
    let p = payload_len(cumulative_gas_used, frames).1;
    1 + header_len(p) + p
}

struct W<'o> {
    out: &'o mut [u8],
    at: usize,
}

impl W<'_> {
    fn put(&mut self, b: &[u8]) -> Result<(), Error> {
        let end = self.at + b.len();
        if end > self.out.len() {
            return Err(Error::BufferTooSmall);
        }
        self.out[self.at..end].copy_from_slice(b);
        self.at = end;
        Ok(())
    }

    fn header(&mut self, base: u8, len: usize) -> Result<(), Error> {
        if len < 56 {
            return self.put(&[base + len as u8]);
        }
        let be = (len as u64).to_be_bytes();
        let skip = be.iter().take_while(|b| **b == 0).count();
        self.put(&[base + 55 + (8 - skip) as u8])?;
        self.put(&be[skip..])
    }

    fn uint(&mut self, v: u64) -> Result<(), Error> {
        let be = v.to_be_bytes();
        let skip = be.iter().take_while(|b| **b == 0).count();
        let b = &be[skip..];
        if b.len() != 1 || b[0] >= 0x80 {
            self.put(&[0x80 + b.len() as u8])?;
        }
        self.put(b)
    }
}

/// Writes the receipt into `out` and returns the bytes written.
pub fn encode_receipt(
    cumulative_gas_used: u64,
    payer: &Address,
    frames: &[FrameReceipt<'_>],
    out: &mut [u8],
) -> Result<usize, Error> {
    let (fp, p) = payload_len(cumulative_gas_used, frames);
    let mut w = W { out, at: 0 };
    w.put(&[FRAME_TX_TYPE])?;
    w.header(0xc0, p)?;
    w.uint(cumulative_gas_used)?;
    w.put(&[0x94])?;
    w.put(payer)?;
    w.header(0xc0, fp)?;
    for f in frames {
        let (gas, fpay) = frame_payload(f);
        w.header(0xc0, fpay)?;
        w.uint(f.status as u64)?;
        w.header(0xc0, gas)?;
        w.uint(f.gas_used_execution)?;
        w.uint(f.gas_used_state)?;
        w.put(f.logs_rlp)?;
    }
    Ok(w.at)
}

/// After `End::Unroll`: the frames from `first_frame` to the end of the slice keep their status
/// and execution gas, with empty logs and zero state gas. The caller passes the frames up to and
/// including the one that failed.
pub fn unroll_receipts(frames: &mut [FrameReceipt<'_>], first_frame: usize) {
    for f in frames.iter_mut().skip(first_frame) {
        f.logs_rlp = NO_LOGS;
        f.gas_used_state = 0;
    }
}
