// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The frame loop as a step function over frame results: the approval context, atomic batches
//! and the skip set, statuses and usage. It touches no state: the adapter runs each frame and
//! reports its result.

use crate::approve::Approval;
use crate::error::Error;
use crate::tx::{Address, FrameTx, Mode};
use crate::{ATOMIC_BATCH_FLAG, MAX_FRAMES};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Failure = 0,
    Success = 1,
    Skipped = 2,
}

/// For a proof frame: whether the claim holds. For any other frame: whether the call neither
/// reverted nor halted.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FrameResult {
    Success,
    Failure,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FrameUsed {
    pub status: Status,
    pub gas_used: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Begin {
    /// Do nothing: the frame is skipped, and its status 2 is recorded.
    Skip,
    /// Run the frame. `open_batch`: take the journal checkpoint now (state, access sets, refund
    /// counter, scheduled deletions).
    Run { open_batch: bool },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum End {
    Continue,
    /// Restore the checkpoint taken at `first_frame`; the loop skips the rest of the batch.
    Unroll {
        first_frame: usize,
    },
}

pub struct FrameLoop {
    approval: Approval,
    entry_approval: Approval,
    batch_open: bool,
    batch_first: usize,
    skipping: bool,
    done: usize,
    used: [FrameUsed; MAX_FRAMES],
}

impl Default for FrameLoop {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameLoop {
    pub fn new() -> FrameLoop {
        FrameLoop {
            approval: Approval::default(),
            entry_approval: Approval::default(),
            batch_open: false,
            batch_first: 0,
            skipping: false,
            done: 0,
            used: [FrameUsed {
                status: Status::Skipped,
                gas_used: 0,
            }; MAX_FRAMES],
        }
    }

    /// The order of the checks is fixed: (1) a frame of a failed atomic batch is skipped, and no
    /// other check applies to it; (2) otherwise a SENDER frame while `sender_approved` is false
    /// is `SenderBeforeApproval`; (3) otherwise the frame opens a batch if it carries the flag
    /// and none is open. Frames are taken in order, one `begin_frame` and one `end_frame` each.
    pub fn begin_frame(&mut self, tx: &FrameTx<'_>, i: usize) -> Result<Begin, Error> {
        let frames = tx.frames();
        if i != self.done || i >= frames.len() {
            return Err(Error::FrameCount);
        }
        let f = &frames[i];
        let flagged = f.flags & ATOMIC_BATCH_FLAG != 0;
        if self.skipping {
            self.used[i] = FrameUsed {
                status: Status::Skipped,
                gas_used: 0,
            };
            self.done += 1;
            // The frame without the flag ends the batch.
            if !flagged {
                self.skipping = false;
            }
            return Ok(Begin::Skip);
        }
        if f.mode == Mode::Sender && !self.approval.sender_approved {
            return Err(Error::SenderBeforeApproval);
        }
        self.entry_approval = self.approval;
        let open_batch = flagged && !self.batch_open;
        if open_batch {
            self.batch_open = true;
            self.batch_first = i;
        }
        Ok(Begin::Run { open_batch })
    }

    pub fn approval(&self) -> Approval {
        self.approval
    }

    /// Commits a grant, or restores a journaled value when an enclosing call reverts.
    pub fn set_approval(&mut self, a: Approval) {
        self.approval = a;
    }

    /// `gas_used` is the execution gas used, measured at frame exit (the whole limit after a
    /// halt). A proof frame always records its whole limit. A failure restores the approval to
    /// its value at frame entry. Errors: `ClaimFailed` (a proof frame), `VerifyFailed` (a VERIFY
    /// frame). A failure inside an open batch, the frame that ends it included, unrolls the batch;
    /// a failed frame that carries the flag also skips the rest of the batch.
    pub fn end_frame(
        &mut self,
        tx: &FrameTx<'_>,
        i: usize,
        result: FrameResult,
        gas_used: u64,
    ) -> Result<End, Error> {
        let frames = tx.frames();
        if i != self.done || i >= frames.len() {
            return Err(Error::FrameCount);
        }
        let f = &frames[i];
        let flagged = f.flags & ATOMIC_BATCH_FLAG != 0;
        let ok = result == FrameResult::Success;
        let gas = if f.mode == Mode::Proof {
            f.exec_limit
        } else {
            gas_used
        };
        self.used[i] = FrameUsed {
            status: if ok { Status::Success } else { Status::Failure },
            gas_used: gas,
        };
        self.done += 1;
        if !ok {
            self.approval = self.entry_approval;
            match f.mode {
                Mode::Proof => return Err(Error::ClaimFailed),
                Mode::Verify => return Err(Error::VerifyFailed),
                _ => {}
            }
        }
        if !self.batch_open {
            return Ok(End::Continue);
        }
        let first_frame = self.batch_first;
        if !ok {
            self.batch_open = false;
            self.skipping = flagged;
            return Ok(End::Unroll { first_frame });
        }
        if !flagged {
            self.batch_open = false;
        }
        Ok(End::Continue)
    }

    /// `None` for the current or a later frame.
    pub fn status(&self, i: usize) -> Option<Status> {
        (i < self.done).then(|| self.used[i].status)
    }

    /// `None` for the current or a later frame.
    pub fn gas_used(&self, i: usize) -> Option<u64> {
        (i < self.done).then(|| self.used[i].gas_used)
    }

    /// The frames done so far, for `settle`.
    pub fn used(&self) -> &[FrameUsed] {
        &self.used[..self.done]
    }

    /// After the last frame: the payer, or `NoPayer`.
    pub fn finish(&self) -> Result<Address, Error> {
        self.approval.payer.ok_or(Error::NoPayer)
    }
}
