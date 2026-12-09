// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The frame transaction's types.

use crate::u256::U256;

pub type Address = [u8; 20];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Default = 0,
    Verify = 1,
    Sender = 2,
    Proof = 3,
}

impl Mode {
    pub fn from_u64(v: u64) -> Option<Mode> {
        match v {
            0 => Some(Mode::Default),
            1 => Some(Mode::Verify),
            2 => Some(Mode::Sender),
            3 => Some(Mode::Proof),
            _ => None,
        }
    }
}

/// The bytes of a frame's `data` and of the blob list. The rules read them through this trait, so that no loop of this crate carries a
/// reference (Aeneas translates none that does); `&[u8]` is the one type the engines use.
#[allow(clippy::len_without_is_empty)]
pub trait Data: Copy {
    /// No bytes.
    fn empty() -> Self;
    fn len(self) -> usize;
    /// The byte at `i`, which must be below `len`.
    fn byte(self, i: usize) -> u8;
    /// The first `n` bytes, `n` at most `len`.
    fn prefix(self, n: usize) -> Self;
}

impl Data for &[u8] {
    fn empty() -> Self {
        &[]
    }

    fn len(self) -> usize {
        self.len()
    }

    fn byte(self, i: usize) -> u8 {
        self[i]
    }

    fn prefix(self, n: usize) -> Self {
        &self[..n]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Frame<D> {
    pub mode: Mode,
    /// Bits 0-1 the approval scope, bit 2 the atomic batch.
    pub flags: u8,
    /// `None` is the empty string: the sender.
    pub target: Option<Address>,
    pub exec_limit: u64,
    pub state_limit: u64,
    pub value: U256,
    pub data: D,
}

impl<D: Data> Frame<D> {
    /// A frame with no bytes and no limits, mode `Default`.
    pub fn empty() -> Frame<D> {
        Frame {
            mode: Mode::Default,
            flags: 0,
            target: None,
            exec_limit: 0,
            state_limit: 0,
            value: U256::ZERO,
            data: D::empty(),
        }
    }
}

#[derive(Clone, Copy)]
pub struct FrameTx<D> {
    pub chain_id: U256,
    /// The number of items in `nonce_keys`; the static rules require 0. The items are not kept.
    pub nonce_keys_len: u32,
    pub nonce: u64,
    pub sender: Address,
    pub n_frames: usize,
    pub frames: [Frame<D>; 64],
    pub max_fee: U256,
    pub max_priority_fee_per_gas: U256,
    pub blob_count: usize,
    /// The blob list's payload as received, fed to the hashes unchanged.
    pub blob_raw: D,
}

impl<D: Data> FrameTx<D> {
    /// A transaction with no frames, for callers that fill the fields in.
    pub fn new(chain_id: U256, nonce: u64, sender: Address) -> FrameTx<D> {
        let empty = Frame::empty();
        FrameTx {
            chain_id,
            nonce_keys_len: 0,
            nonce,
            sender,
            n_frames: 0,
            frames: [empty; 64],
            max_fee: U256::ZERO,
            max_priority_fee_per_gas: U256::ZERO,
            blob_count: 0,
            blob_raw: D::empty(),
        }
    }
}

impl<D> FrameTx<D> {
    /// The number of frames the transaction holds: at most 64.
    pub fn count(&self) -> usize {
        if self.n_frames < 64 {
            self.n_frames
        } else {
            64
        }
    }

    /// The frames the transaction holds: at most 64.
    pub fn frames(&self) -> &[Frame<D>] {
        let n = self.count();
        &self.frames[..n]
    }

    /// The frame's target, or the sender when it is `None`, in every mode. An index past the frames is the sender too.
    pub fn resolved_target(&self, i: usize) -> Address {
        if i < 64 {
            let target = self.frames[i].target;
            match target {
                Some(t) => t,
                None => self.sender,
            }
        } else {
            self.sender
        }
    }
}
