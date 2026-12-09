// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The one error type, in `ostia-frames-proved`: every `Err` of a transaction means the transaction is invalid; in a block, the block is
//! invalid.

pub use ostia_frames_proved::error::{FrameError as Error, RlpError};
