// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! STAND-IN for `guest/mldsa` (crate `ostia-mldsa`). It has that crate's API and gas rule, but it checks no
//! signature: every well-formed or malformed input answers word 0. Never ship a chain with it; the last
//! step of the wiring replaces it with the real crate (a path change in `guest-reth`'s `Cargo.toml`).
#![no_std]
#![forbid(unsafe_code)]

pub const ADDR_MLDSA44: u8 = 0x12;
pub const ADDR_MLDSA65: u8 = 0x13;

const FIXED44: usize = 1312 + 2420;
const FIXED65: usize = 1952 + 3309;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub time: u64,
    pub base44: u64,
    pub base65: u64,
    pub per_word: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    OutOfGas,
    UnknownAddress,
}

/// Some(settings) and the block time at or after `settings.time`.
pub fn active(s: Option<&Settings>, block_timestamp: u64) -> bool {
    matches!(s, Some(s) if block_timestamp >= s.time)
}

/// base + per_word * ceil(message bytes / 32), capped at u64::MAX. An unknown address costs u64::MAX.
pub fn gas(addr: u8, s: &Settings, input_len: usize) -> u64 {
    let (base, fixed) = match addr {
        ADDR_MLDSA44 => (s.base44, FIXED44),
        ADDR_MLDSA65 => (s.base65, FIXED65),
        _ => return u64::MAX,
    };
    let words = (input_len.saturating_sub(fixed) as u64).div_ceil(32);
    base.saturating_add(s.per_word.saturating_mul(words))
}

/// Charges first; the stand-in then answers word 0.
pub fn run(addr: u8, s: &Settings, input: &[u8], gas_limit: u64) -> Result<(u64, [u8; 32]), Error> {
    if addr != ADDR_MLDSA44 && addr != ADDR_MLDSA65 {
        return Err(Error::UnknownAddress);
    }
    let used = gas(addr, s, input.len());
    if used > gas_limit {
        return Err(Error::OutOfGas);
    }
    Ok((used, [0u8; 32]))
}
