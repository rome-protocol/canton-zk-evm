// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The ML-DSA precompile rules that the node and the guest must agree on: the EIP-8355 input
//! layout, the gas, the check and the activation rule. The node and the guest each call [`run`]
//! and nothing else, so they cannot drift.
//!
//! Layout (EIP-8355): `public key || signature || message`, compressed key, any message length,
//! empty context. The answer is always 32 bytes, word 1 for a valid signature and word 0 for an
//! invalid or malformed input; only running out of gas is an error. Gas is
//! `base + per_word * ceil(message bytes / 32)`, charged before the check.
//!
//! ML-DSA-44 is served at address 0x12 and ML-DSA-65 at 0x13. 0x14 (ML-DSA-87) is never served.
#![no_std]
#![forbid(unsafe_code)]

use libcrux_ml_dsa::{ml_dsa_44, ml_dsa_65};

#[cfg(feature = "config")]
mod config;
#[cfg(feature = "config")]
pub use config::{settings_from_config, settings_from_genesis, ConfigError};

/// Last byte of the precompile address of ML-DSA-44.
pub const ADDR_MLDSA44: u8 = 0x12;
/// Last byte of the precompile address of ML-DSA-65.
pub const ADDR_MLDSA65: u8 = 0x13;

const PK44: usize = 1312;
const SIG44: usize = 2420;
const PK65: usize = 1952;
const SIG65: usize = 3309;

/// The chain's settings for the precompiles. Values of the chain config, never constants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The first block timestamp at which 0x12 and 0x13 exist.
    pub time: u64,
    /// Base gas of ML-DSA-44.
    pub base44: u64,
    /// Base gas of ML-DSA-65.
    pub base65: u64,
    /// Gas per 32-byte word of message.
    pub per_word: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The gas limit is lower than the gas of the call. No check ran.
    OutOfGas,
    /// The address is not 0x12 or 0x13.
    UnknownAddress,
}

/// Whether the precompiles exist at this block time. No settings: never.
pub fn active(s: Option<&Settings>, block_timestamp: u64) -> bool {
    matches!(s, Some(s) if block_timestamp >= s.time)
}

/// Sizes of the key and the signature at this address.
fn sizes(addr: u8) -> Option<(usize, usize)> {
    match addr {
        ADDR_MLDSA44 => Some((PK44, SIG44)),
        ADDR_MLDSA65 => Some((PK65, SIG65)),
        _ => None,
    }
}

/// Gas of a call with `input_len` input bytes. Capped at `u64::MAX`, never wraps, never falls as
/// the input grows. An unknown address costs `u64::MAX`, so nothing can pay for it.
pub fn gas(addr: u8, s: &Settings, input_len: usize) -> u64 {
    let Some((pk, sig)) = sizes(addr) else {
        return u64::MAX;
    };
    let base = if addr == ADDR_MLDSA44 {
        s.base44
    } else {
        s.base65
    };
    let message = input_len.saturating_sub(pk + sig) as u64;
    let words = message.div_ceil(32);
    base.saturating_add(s.per_word.saturating_mul(words))
}

/// The one entry both the node and the guest call. Charges first: `OutOfGas` if `gas_limit` is
/// lower than the gas, and then no check runs. Otherwise returns the gas used and the 32-byte
/// answer: word 1 for a valid signature, word 0 for an invalid or malformed input.
pub fn run(addr: u8, s: &Settings, input: &[u8], gas_limit: u64) -> Result<(u64, [u8; 32]), Error> {
    let (pk_len, sig_len) = sizes(addr).ok_or(Error::UnknownAddress)?;
    let used = gas(addr, s, input.len());
    if gas_limit < used {
        return Err(Error::OutOfGas);
    }
    let mut out = [0u8; 32];
    if let Some((pk, sig, msg)) = parse(pk_len, sig_len, input) {
        if verify(addr, pk, sig, msg) {
            out[31] = 1;
        }
    }
    Ok((used, out))
}

/// Splits the input into key, signature and message. `None` if it is shorter than the fixed part.
fn parse(pk_len: usize, sig_len: usize, input: &[u8]) -> Option<(&[u8], &[u8], &[u8])> {
    if input.len() < pk_len + sig_len {
        return None;
    }
    let (pk, rest) = input.split_at(pk_len);
    let (sig, msg) = rest.split_at(sig_len);
    Some((pk, sig, msg))
}

/// ML-DSA.Verify with the empty context. `pk` and `sig` have exactly their sizes.
fn verify(addr: u8, pk: &[u8], sig: &[u8], msg: &[u8]) -> bool {
    if addr == ADDR_MLDSA44 {
        let (Ok(pk), Ok(sig)) = (<[u8; PK44]>::try_from(pk), <[u8; SIG44]>::try_from(sig)) else {
            return false;
        };
        ml_dsa_44::verify(
            &ml_dsa_44::MLDSA44VerificationKey::new(pk),
            msg,
            b"",
            &ml_dsa_44::MLDSA44Signature::new(sig),
        )
        .is_ok()
    } else {
        let (Ok(pk), Ok(sig)) = (<[u8; PK65]>::try_from(pk), <[u8; SIG65]>::try_from(sig)) else {
            return false;
        };
        ml_dsa_65::verify(
            &ml_dsa_65::MLDSA65VerificationKey::new(pk),
            msg,
            b"",
            &ml_dsa_65::MLDSA65Signature::new(sig),
        )
        .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Settings = Settings {
        time: 100,
        base44: 39_168,
        base65: 65_720,
        per_word: 42,
    };

    #[test]
    fn parse_at_the_fixed_part_edges() {
        for (pk, sig) in [(PK44, SIG44), (PK65, SIG65)] {
            let fixed = pk + sig;
            let input = [7u8; 5261 + 40];
            assert!(parse(pk, sig, &input[..fixed - 1]).is_none());
            for extra in [0usize, 1, 31, 32, 33] {
                let (k, s, m) = parse(pk, sig, &input[..fixed + extra]).unwrap();
                assert_eq!((k.len(), s.len(), m.len()), (pk, sig, extra));
                assert_eq!(k.as_ptr(), input.as_ptr());
            }
            assert!(parse(pk, sig, &[]).is_none());
        }
    }

    #[test]
    fn gas_rows() {
        let rows = [
            (ADDR_MLDSA44, 3732usize, 39_168u64),
            (ADDR_MLDSA65, 5261, 65_720),
        ];
        for (addr, fixed, base) in rows {
            assert_eq!(gas(addr, &S, 0), base);
            assert_eq!(gas(addr, &S, fixed - 1), base);
            assert_eq!(gas(addr, &S, fixed), base);
            assert_eq!(gas(addr, &S, fixed + 1), base + 42);
            assert_eq!(gas(addr, &S, fixed + 32), base + 42);
            assert_eq!(gas(addr, &S, fixed + 33), base + 84);
            assert_eq!(gas(addr, &S, fixed + 1024), base + 42 * 32);
            assert_eq!(gas(addr, &S, fixed + 102_400), base + 42 * 3200);
        }
        assert_eq!(gas(ADDR_MLDSA44, &S, 3732 + 32), 39_210);
        assert_eq!(gas(ADDR_MLDSA44, &S, 3732 + 1024), 40_512);
        assert_eq!(gas(ADDR_MLDSA44, &S, 3732 + 102_400), 173_568);
        assert_eq!(gas(ADDR_MLDSA65, &S, 5261 + 32), 65_762);
        assert_eq!(gas(ADDR_MLDSA65, &S, 5261 + 1024), 67_064);
        assert_eq!(gas(ADDR_MLDSA65, &S, 5261 + 102_400), 200_120);
    }

    #[test]
    fn gas_is_capped_and_never_wraps() {
        let big = Settings {
            time: 0,
            base44: u64::MAX - 5,
            base65: 1,
            per_word: u64::MAX,
        };
        assert_eq!(gas(ADDR_MLDSA44, &big, 0), u64::MAX - 5);
        assert_eq!(gas(ADDR_MLDSA44, &big, 3732 + 1), u64::MAX);
        assert_eq!(gas(ADDR_MLDSA65, &big, 5261 + 33), u64::MAX);
        assert_eq!(gas(ADDR_MLDSA65, &big, usize::MAX), u64::MAX);
        let zero = Settings {
            time: 0,
            base44: 0,
            base65: 0,
            per_word: 0,
        };
        assert_eq!(gas(ADDR_MLDSA65, &zero, usize::MAX), 0);
        assert_eq!(gas(0x14, &S, 0), u64::MAX);
    }

    #[test]
    fn activation_by_time() {
        assert!(!active(None, u64::MAX));
        assert!(!active(Some(&S), 99));
        assert!(active(Some(&S), 100));
        assert!(active(Some(&S), 101));
    }

    #[test]
    fn unknown_address_and_out_of_gas() {
        assert_eq!(run(0x11, &S, &[], u64::MAX), Err(Error::UnknownAddress));
        assert_eq!(run(0x14, &S, &[], u64::MAX), Err(Error::UnknownAddress));
        // Charges first: one gas short refuses, exactly enough answers (here, malformed: word 0)
        assert_eq!(run(ADDR_MLDSA44, &S, &[], 39_167), Err(Error::OutOfGas));
        assert_eq!(run(ADDR_MLDSA44, &S, &[], 39_168), Ok((39_168, [0; 32])));
        assert_eq!(
            run(ADDR_MLDSA65, &S, &[1, 2, 3], 65_719),
            Err(Error::OutOfGas)
        );
        assert_eq!(
            run(ADDR_MLDSA65, &S, &[1, 2, 3], 65_720),
            Ok((65_720, [0; 32]))
        );
    }
}
