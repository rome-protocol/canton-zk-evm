// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The claim of EIP-8141's address 0x81a3, the one place that knows its form: `0x28 || 0x28 || key (40) || message (40) || signature (6,772)`, 6,854 bytes, the two length bytes first.
//! The form is that of the EIP's pull request 12932 (the 160-bit set), which is what the Ethereum execution clients' first Hegota devnet runs. The text of the EIP's master branch today
//! still has the 144-bit row (`0x24 0x20`, 5,716 bytes, a 36-byte key and a 32-byte message), which no 160-bit check can take: [`verify_claim`] refuses it, and this module changes if
//! the pull request's form changes.
use crate::{verify, MESSAGE_LEN, PUB_KEY_SIZE, SIG_SIZE};

const PREFIX: [u8; 2] = [40, 40];
const LEN: usize = PREFIX.len() + PUB_KEY_SIZE + MESSAGE_LEN + SIG_SIZE;
const _: () = assert!(PUB_KEY_SIZE == 40 && MESSAGE_LEN == 40 && SIG_SIZE == 6772 && LEN == 6854);

/// Whether `input`, the resolved claim, is exactly 6,854 bytes, starts with the two length bytes 40 and 40, and holds a valid signature of its message under its key.
pub fn verify_claim(input: &[u8]) -> bool {
    if input.len() != LEN || input[..2] != PREFIX {
        return false;
    }
    let (key, rest) = input[2..].split_at(PUB_KEY_SIZE);
    let (message, signature) = rest.split_at(MESSAGE_LEN);
    verify(key, message, signature)
}
