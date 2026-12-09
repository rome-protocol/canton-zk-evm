// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The frame loop as a step function over frame results: the approval context, atomic batches
//! and the skip set, statuses and usage. It touches no state: the adapter runs each frame and
//! reports its result.

use crate::approve::Approval;
use crate::consts::ATOMIC_BATCH_FLAG;
use crate::error::FrameError;
use crate::types::{Address, FrameTx, Mode};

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
    used: [FrameUsed; 64],
}

impl Default for FrameLoop {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameLoop {
    pub fn new() -> FrameLoop {
        FrameLoop {
            approval: Approval {
                sender_approved: false,
                payer: None,
            },
            entry_approval: Approval {
                sender_approved: false,
                payer: None,
            },
            batch_open: false,
            batch_first: 0,
            skipping: false,
            done: 0,
            used: [FrameUsed {
                status: Status::Skipped,
                gas_used: 0,
            }; 64],
        }
    }

    /// The order of the checks is fixed: (1) a frame of a failed atomic batch is skipped, and no
    /// other check applies to it; (2) otherwise a SENDER frame while `sender_approved` is false
    /// is `SenderBeforeApproval`; (3) otherwise the frame opens a batch if it carries the flag
    /// and none is open. Frames are taken in order, one `begin_frame` and one `end_frame` each.
    pub fn begin_frame<D>(&mut self, tx: &FrameTx<D>, i: usize) -> Result<Begin, FrameError> {
        let frames = tx.frames();
        if i != self.done || i >= frames.len() {
            return Err(FrameError::FrameCount);
        }
        let flags = frames[i].flags;
        let mode = frames[i].mode;
        let flagged = flags & ATOMIC_BATCH_FLAG != 0;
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
        if mode == Mode::Sender && !self.approval.sender_approved {
            return Err(FrameError::SenderBeforeApproval);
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
    pub fn end_frame<D>(
        &mut self,
        tx: &FrameTx<D>,
        i: usize,
        result: FrameResult,
        gas_used: u64,
    ) -> Result<End, FrameError> {
        let frames = tx.frames();
        if i != self.done || i >= frames.len() {
            return Err(FrameError::FrameCount);
        }
        let flags = frames[i].flags;
        let mode = frames[i].mode;
        let flagged = flags & ATOMIC_BATCH_FLAG != 0;
        let ok = result == FrameResult::Success;
        let gas = if mode == Mode::Proof {
            frames[i].exec_limit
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
            if mode == Mode::Proof {
                return Err(FrameError::ClaimFailed);
            }
            if mode == Mode::Verify {
                return Err(FrameError::VerifyFailed);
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
        if i < self.done && i < 64 {
            Some(self.used[i].status)
        } else {
            None
        }
    }

    /// `None` for the current or a later frame.
    pub fn gas_used(&self, i: usize) -> Option<u64> {
        if i < self.done && i < 64 {
            Some(self.used[i].gas_used)
        } else {
            None
        }
    }

    /// The frames done so far, for `settle`.
    pub fn used(&self) -> &[FrameUsed] {
        let n = if self.done < 64 { self.done } else { 64 };
        &self.used[..n]
    }

    /// After the last frame: the payer, or `NoPayer`.
    pub fn finish(&self) -> Result<Address, FrameError> {
        match self.approval.payer {
            Some(p) => Ok(p),
            None => Err(FrameError::NoPayer),
        }
    }
}
