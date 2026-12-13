// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The SLH-DSA-SHA2 precompile rules that the node and the guest must agree on: the input layout, the
//! gas, the check and the activation rule. The node and the guest each call [`run`] and nothing else,
//! so they cannot drift.
//!
//! Layout: `public key || signature || message`, any message length, empty context (pure SLH-DSA,
//! FIPS 205). The answer is always 32 bytes, word 1 for a valid signature and word 0 for an invalid or
//! malformed input; only running out of gas is an error. Gas is `base + per_word * ceil(message bytes / 32)`,
//! charged before the check.
//!
//! SLH-DSA-SHA2-128s is served at address 0x15, -192s at 0x16 and -256s at 0x17, all from `Settings::time`.
#![no_std]
#![forbid(unsafe_code)]

use slh_dsa::{ParameterSet, Sha2_128s, Sha2_192s, Sha2_256s, Signature, VerifyingKey};

#[cfg(feature = "config")]
mod config;
#[cfg(feature = "config")]
pub use config::{settings_from_config, ConfigError};
#[cfg(kani)]
#[path = "kani.rs"]
mod proofs;

/// Last byte of the precompile address of SLH-DSA-SHA2-128s.
pub const ADDR_SLHDSA128S: u8 = 0x15;
/// Last byte of the precompile address of SLH-DSA-SHA2-192s.
pub const ADDR_SLHDSA192S: u8 = 0x16;
/// Last byte of the precompile address of SLH-DSA-SHA2-256s.
pub const ADDR_SLHDSA256S: u8 = 0x17;

/// The chain's settings for the precompiles. Values of the chain config, never constants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The first block timestamp at which 0x15, 0x16 and 0x17 exist.
    pub time: u64,
    /// Base gas of SLH-DSA-SHA2-128s.
    pub base128s: u64,
    /// Base gas of SLH-DSA-SHA2-192s.
    pub base192s: u64,
    /// Base gas of SLH-DSA-SHA2-256s.
    pub base256s: u64,
    /// Gas per 32-byte word of message, at every set.
    pub per_word: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The gas limit is lower than the gas of the call. No check ran.
    OutOfGas,
    /// The address is not 0x15, 0x16 or 0x17.
    UnknownAddress,
}

/// The adapters' one question per address: the settings exist, the block time is at least `Settings::time`, and the address is 0x15, 0x16 or 0x17.
/// An address that is not served is left out of the precompile set, so it is an ordinary account.
pub fn serves(addr: u8, s: Option<&Settings>, block_timestamp: u64) -> bool {
    match s {
        Some(s) => block_timestamp >= s.time && sizes(addr).is_some(),
        None => false,
    }
}

/// Sizes of the key and the signature at this address: 0x15 (32, 7856), 0x16 (48, 16224), 0x17 (64, 29792).
pub const fn sizes(addr: u8) -> Option<(usize, usize)> {
    match addr {
        ADDR_SLHDSA128S => Some((32, 7856)),
        ADDR_SLHDSA192S => Some((48, 16224)),
        ADDR_SLHDSA256S => Some((64, 29792)),
        _ => None,
    }
}

/// Gas of a call with `input_len` input bytes. Capped at `u64::MAX`, never wraps, never falls as
/// the input grows. An unknown address costs `u64::MAX`, so nothing can pay for it.
pub fn gas(addr: u8, s: &Settings, input_len: usize) -> u64 {
    let Some((pk, sig)) = sizes(addr) else {
        return u64::MAX;
    };
    let base = match addr {
        ADDR_SLHDSA128S => s.base128s,
        ADDR_SLHDSA192S => s.base192s,
        _ => s.base256s,
    };
    let words = (input_len.saturating_sub(pk + sig) as u64).div_ceil(32);
    base.saturating_add(s.per_word.saturating_mul(words))
}

/// The one entry both the node and the guest call. It does not look at the time: the adapters gate by `serves`.
/// `UnknownAddress` for any address but 0x15, 0x16 and 0x17. Charges first: `OutOfGas` if `gas_limit` is lower
/// than the gas, and then no check runs. Otherwise returns the gas used and the 32-byte answer: word 1 for a valid
/// signature, word 0 for an invalid input or one shorter than the fixed part (which runs no check).
pub fn run(addr: u8, s: &Settings, input: &[u8], gas_limit: u64) -> Result<(u64, [u8; 32]), Error> {
    let (pk_len, sig_len) = sizes(addr).ok_or(Error::UnknownAddress)?;
    let used = gas(addr, s, input.len());
    if gas_limit < used {
        return Err(Error::OutOfGas);
    }
    let mut out = [0u8; 32];
    if input.len() >= pk_len + sig_len {
        let (pk, rest) = input.split_at(pk_len);
        let (sig, msg) = rest.split_at(sig_len);
        out[31] = u8::from(verify(addr, pk, sig, msg));
    }
    Ok((used, out))
}

/// Pure SLH-DSA verification with the empty context, in the set of `addr`. `pk` and `sig` have exactly their sizes.
fn verify(addr: u8, pk: &[u8], sig: &[u8], msg: &[u8]) -> bool {
    match addr {
        ADDR_SLHDSA128S => check::<Sha2_128s>(pk, sig, msg),
        ADDR_SLHDSA192S => check::<Sha2_192s>(pk, sig, msg),
        _ => check::<Sha2_256s>(pk, sig, msg),
    }
}

fn check<P: ParameterSet>(pk: &[u8], sig: &[u8], msg: &[u8]) -> bool {
    let (Ok(pk), Ok(sig)) = (
        VerifyingKey::<P>::try_from(pk),
        Signature::<P>::try_from(sig),
    ) else {
        return false;
    };
    pk.try_verify_with_context(msg, &[], &sig).is_ok()
}
