// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! `APPROVE`'s decision (in `ostia-frames-proved`) and the default code of an account with no code.

use crate::claims::ClaimSet;
use crate::tx::{Address, Mode};
use crate::u256::Word;
use crate::APPROVE_SCOPE_MASK;

pub use ostia_frames_proved::approve::{approve, Approval, ApproveInput, ApproveOutcome};

/// The key the default code looks up: the address `0x81a1`. It is a lookup key and not a
/// verifier: no claim to it can be in a valid transaction of rule set 1, so the VERIFY branch of
/// a codeless account always reverts.
const DEFAULT_CODE_KEY: Address = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x81, 0xa1,
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DefaultCode {
    Revert,
    Return,
    /// Approve the allowed scope: through `approve` like any `APPROVE`.
    Approve(u8),
}

fn pad(a: &Address) -> Word {
    let mut w = [0u8; 32];
    w[12..].copy_from_slice(a);
    w
}

/// What the default code of an account with no code does in a frame. VERIFY, in order: revert if
/// the allowed scope is 0, revert if `data` is not empty, revert unless the transaction proves
/// `(0x81a1, resolved_target, sig_hash)`, else approve the allowed scope. PROOF reverts; SENDER
/// and DEFAULT return. It draws no gas of its own: only the frame's entry access.
pub fn default_code(
    mode: Mode,
    frame_flags: u8,
    data_len: usize,
    claims: &ClaimSet,
    resolved_target: &Address,
    sig_hash: &Word,
) -> DefaultCode {
    match mode {
        Mode::Proof => DefaultCode::Revert,
        Mode::Sender | Mode::Default => DefaultCode::Return,
        Mode::Verify => {
            let scope = frame_flags & APPROVE_SCOPE_MASK;
            if scope == 0 || data_len != 0 {
                return DefaultCode::Revert;
            }
            if !claims.has(&pad(&DEFAULT_CODE_KEY), &pad(resolved_target), sig_hash) {
                return DefaultCode::Revert;
            }
            DefaultCode::Approve(scope)
        }
    }
}
