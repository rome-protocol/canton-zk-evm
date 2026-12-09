// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The frame loop as a step function over frame results (in `ostia-frames-proved`): the approval context, atomic batches and the skip
//! set, statuses and usage. It touches no state: the adapter runs each frame and reports its result.

pub use ostia_frames_proved::frameloop::{Begin, End, FrameLoop, FrameResult, FrameUsed, Status};
