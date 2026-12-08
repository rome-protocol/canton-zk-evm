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
//! ML-DSA-44 is served at address 0x12, ML-DSA-65 at 0x13 and ML-DSA-87 at 0x14. The first two are
//! served from `Settings::time`; 0x14 only when the settings carry the level and from its own time.
#![no_std]
#![forbid(unsafe_code)]

use libcrux_ml_dsa::{ml_dsa_44, ml_dsa_65, ml_dsa_87};

#[cfg(feature = "config")]
mod config;
#[cfg(feature = "config")]
pub use config::{settings_from_config, settings_from_genesis, ConfigError};

/// Last byte of the precompile address of ML-DSA-44.
pub const ADDR_MLDSA44: u8 = 0x12;
/// Last byte of the precompile address of ML-DSA-65.
pub const ADDR_MLDSA65: u8 = 0x13;

/// Last byte of the precompile address of ML-DSA-87.
pub const ADDR_MLDSA87: u8 = 0x14;

const PK44: usize = 1312;
const SIG44: usize = 2420;
const PK65: usize = 1952;
const SIG65: usize = 3309;
const PK87: usize = 2592;
const SIG87: usize = 4627;

/// The settings of ML-DSA-87, which come together or not at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level87 {
    /// The first block timestamp at which 0x14 exists.
    pub time87: u64,
    /// Base gas of ML-DSA-87.
    pub base87: u64,
}

/// The chain's settings for the precompiles. Values of the chain config, never constants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The first block timestamp at which 0x12 and 0x13 exist.
    pub time: u64,
    /// Base gas of ML-DSA-44.
    pub base44: u64,
    /// Base gas of ML-DSA-65.
    pub base65: u64,
    /// Gas per 32-byte word of message, at every level.
    pub per_word: u64,
    /// ML-DSA-87. `None`: 0x14 is never served.
    pub l87: Option<Level87>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The gas limit is lower than the gas of the call. No check ran.
    OutOfGas,
    /// The address is not 0x12, 0x13 or 0x14, or it is 0x14 and the settings have no ML-DSA-87.
    UnknownAddress,
}

/// Whether 0x12 and 0x13 exist at this block time. No settings: never.
pub fn active(s: Option<&Settings>, block_timestamp: u64) -> bool {
    matches!(s, Some(s) if block_timestamp >= s.time)
}

/// Whether 0x14 exists at this block time: the settings carry ML-DSA-87 and the time is at least its time.
pub fn active87(s: Option<&Settings>, block_timestamp: u64) -> bool {
    match s {
        Some(s) => match s.l87 {
            Some(l) => block_timestamp >= l.time87,
            None => false,
        },
        None => false,
    }
}

/// The adapters' one question per address: 0x12 and 0x13 by `active`, 0x14 by `active87`, any other address no.
/// An address that is not served is left out of the precompile set, so it is an ordinary account.
pub fn serves(addr: u8, s: Option<&Settings>, block_timestamp: u64) -> bool {
    if addr == ADDR_MLDSA44 || addr == ADDR_MLDSA65 {
        active(s, block_timestamp)
    } else if addr == ADDR_MLDSA87 {
        active87(s, block_timestamp)
    } else {
        false
    }
}

/// Sizes of the key and the signature at this address: 0x12 (1312, 2420), 0x13 (1952, 3309), 0x14 (2592, 4627).
pub const fn sizes(addr: u8) -> Option<(usize, usize)> {
    match addr {
        ADDR_MLDSA44 => Some((PK44, SIG44)),
        ADDR_MLDSA65 => Some((PK65, SIG65)),
        ADDR_MLDSA87 => Some((PK87, SIG87)),
        _ => None,
    }
}

/// The base gas at this address. `None` for an address that is not served: not 0x12, 0x13 or 0x14, or 0x14 with no ML-DSA-87 settings.
/// The inner `match` stays a `match`: the proof of this file reads it as the translation of plain Rust.
#[allow(clippy::manual_map)]
fn base(addr: u8, s: &Settings) -> Option<u64> {
    match addr {
        ADDR_MLDSA44 => Some(s.base44),
        ADDR_MLDSA65 => Some(s.base65),
        ADDR_MLDSA87 => match s.l87 {
            Some(l) => Some(l.base87),
            None => None,
        },
        _ => None,
    }
}

/// Gas of a call with `input_len` input bytes. Capped at `u64::MAX`, never wraps, never falls as
/// the input grows. An unknown address costs `u64::MAX`, so nothing can pay for it.
pub fn gas(addr: u8, s: &Settings, input_len: usize) -> u64 {
    let Some((pk, sig)) = sizes(addr) else {
        return u64::MAX;
    };
    let Some(base) = base(addr, s) else {
        return u64::MAX;
    };
    let message = input_len.saturating_sub(pk + sig) as u64;
    let words = message.div_ceil(32);
    base.saturating_add(s.per_word.saturating_mul(words))
}

/// The one entry both the node and the guest call. It does not look at the time: the adapters gate by `serves`.
/// Charges first: `OutOfGas` if `gas_limit` is lower than the gas, and then no check runs. Otherwise returns
/// the gas used and the 32-byte answer: word 1 for a valid signature, word 0 for an invalid or malformed input.
/// 0x14 with no ML-DSA-87 in the settings is `UnknownAddress`, as are all addresses but 0x12, 0x13 and 0x14.
pub fn run(addr: u8, s: &Settings, input: &[u8], gas_limit: u64) -> Result<(u64, [u8; 32]), Error> {
    let (pk_len, sig_len) = sizes(addr).ok_or(Error::UnknownAddress)?;
    let Some(_) = base(addr, s) else {
        return Err(Error::UnknownAddress);
    };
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
    } else if addr == ADDR_MLDSA65 {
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
    } else {
        let (Ok(pk), Ok(sig)) = (<[u8; PK87]>::try_from(pk), <[u8; SIG87]>::try_from(sig)) else {
            return false;
        };
        ml_dsa_87::verify(
            &ml_dsa_87::MLDSA87VerificationKey::new(pk),
            msg,
            b"",
            &ml_dsa_87::MLDSA87Signature::new(sig),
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
        l87: Some(Level87 {
            time87: 200,
            base87: 112_000,
        }),
    };
    const NO87: Settings = Settings { l87: None, ..S };

    #[test]
    fn the_sizes_are_libcrux_own() {
        assert_eq!(
            sizes(ADDR_MLDSA44),
            Some((
                ml_dsa_44::MLDSA44VerificationKey::len(),
                ml_dsa_44::MLDSA44Signature::len()
            ))
        );
        assert_eq!(
            sizes(ADDR_MLDSA65),
            Some((
                ml_dsa_65::MLDSA65VerificationKey::len(),
                ml_dsa_65::MLDSA65Signature::len()
            ))
        );
        assert_eq!(
            sizes(ADDR_MLDSA87),
            Some((
                ml_dsa_87::MLDSA87VerificationKey::len(),
                ml_dsa_87::MLDSA87Signature::len()
            ))
        );
        assert_eq!(sizes(ADDR_MLDSA87), Some((2592, 4627)));
        for addr in [0x00, 0x11, 0x15, 0xff] {
            assert_eq!(sizes(addr), None);
        }
    }

    #[test]
    fn parse_at_the_fixed_part_edges() {
        for (pk, sig) in [(PK44, SIG44), (PK65, SIG65), (PK87, SIG87)] {
            let fixed = pk + sig;
            let input = [7u8; 7219 + 40];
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
            (ADDR_MLDSA87, 7219, 112_000),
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
        assert_eq!(gas(ADDR_MLDSA87, &S, 7219 + 32), 112_042);
        assert_eq!(gas(ADDR_MLDSA87, &S, 7219 + 1024), 113_344);
        assert_eq!(gas(ADDR_MLDSA87, &S, 7219 + 102_400), 246_400);
    }

    #[test]
    fn gas_is_capped_and_never_wraps() {
        let big = Settings {
            time: 0,
            base44: u64::MAX - 5,
            base65: 1,
            per_word: u64::MAX,
            l87: Some(Level87 {
                time87: 0,
                base87: u64::MAX - 9,
            }),
        };
        assert_eq!(gas(ADDR_MLDSA44, &big, 0), u64::MAX - 5);
        assert_eq!(gas(ADDR_MLDSA44, &big, 3732 + 1), u64::MAX);
        assert_eq!(gas(ADDR_MLDSA65, &big, 5261 + 33), u64::MAX);
        assert_eq!(gas(ADDR_MLDSA65, &big, usize::MAX), u64::MAX);
        assert_eq!(gas(ADDR_MLDSA87, &big, 7219), u64::MAX - 9);
        assert_eq!(gas(ADDR_MLDSA87, &big, 7219 + 1), u64::MAX);
        assert_eq!(gas(ADDR_MLDSA87, &big, usize::MAX), u64::MAX);
        let zero = Settings {
            time: 0,
            base44: 0,
            base65: 0,
            per_word: 0,
            l87: Some(Level87 {
                time87: 0,
                base87: 0,
            }),
        };
        assert_eq!(gas(ADDR_MLDSA65, &zero, usize::MAX), 0);
        assert_eq!(gas(ADDR_MLDSA87, &zero, usize::MAX), 0);
        assert_eq!(gas(0x15, &S, 0), u64::MAX);
    }

    #[test]
    fn gas_at_0x14_needs_the_level() {
        assert_eq!(gas(ADDR_MLDSA87, &NO87, 0), u64::MAX);
        assert_eq!(gas(ADDR_MLDSA87, &NO87, 7219 + 33), u64::MAX);
        // the other two do not depend on it
        assert_eq!(gas(ADDR_MLDSA44, &NO87, 0), 39_168);
        assert_eq!(gas(ADDR_MLDSA65, &NO87, 0), 65_720);
    }

    #[test]
    fn activation_by_time() {
        assert!(!active(None, u64::MAX));
        assert!(!active(Some(&S), 99));
        assert!(active(Some(&S), 100));
        assert!(active(Some(&S), 101));
        // active is about 0x12 and 0x13 only: the level's time does not move it
        assert!(active(Some(&NO87), 100));
    }

    #[test]
    fn activation_of_0x14_by_its_own_time() {
        assert!(!active87(None, u64::MAX));
        assert!(!active87(Some(&NO87), u64::MAX));
        assert!(!active87(Some(&S), 0));
        assert!(!active87(Some(&S), 199));
        assert!(active87(Some(&S), 200));
        assert!(active87(Some(&S), 201));
        assert!(active87(Some(&S), u64::MAX));
        // a level before `time` still starts at its own time (the config reader refuses it)
        let early = Settings {
            l87: Some(Level87 {
                time87: 5,
                base87: 1,
            }),
            ..S
        };
        assert!(active87(Some(&early), 5));
        assert!(!active(Some(&early), 5));
    }

    #[test]
    fn serves_by_address_and_time() {
        for (t, want) in [(99u64, false), (100, true), (199, true), (u64::MAX, true)] {
            assert_eq!(serves(ADDR_MLDSA44, Some(&S), t), want, "0x12 at {t}");
            assert_eq!(serves(ADDR_MLDSA65, Some(&S), t), want, "0x13 at {t}");
        }
        for (t, want) in [
            (0u64, false),
            (100, false),
            (199, false),
            (200, true),
            (u64::MAX, true),
        ] {
            assert_eq!(serves(ADDR_MLDSA87, Some(&S), t), want, "0x14 at {t}");
        }
        assert!(!serves(ADDR_MLDSA87, Some(&NO87), u64::MAX));
        assert!(serves(ADDR_MLDSA65, Some(&NO87), 100));
        for addr in [ADDR_MLDSA44, ADDR_MLDSA65, ADDR_MLDSA87] {
            assert!(!serves(addr, None, u64::MAX));
        }
        for addr in [0x00, 0x01, 0x11, 0x15, 0xff] {
            assert!(!serves(addr, Some(&S), u64::MAX), "{addr:#x}");
        }
    }

    #[test]
    fn unknown_address_and_out_of_gas() {
        assert_eq!(run(0x11, &S, &[], u64::MAX), Err(Error::UnknownAddress));
        assert_eq!(run(0x15, &S, &[], u64::MAX), Err(Error::UnknownAddress));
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
        assert_eq!(
            run(ADDR_MLDSA87, &S, &[1, 2, 3], 111_999),
            Err(Error::OutOfGas)
        );
        assert_eq!(
            run(ADDR_MLDSA87, &S, &[1, 2, 3], 112_000),
            Ok((112_000, [0; 32]))
        );
    }

    #[test]
    fn at_0x14_without_the_level_is_unknown_whatever_the_gas() {
        for gas_limit in [0, 112_000, u64::MAX] {
            assert_eq!(
                run(ADDR_MLDSA87, &NO87, &[], gas_limit),
                Err(Error::UnknownAddress)
            );
            assert_eq!(
                run(ADDR_MLDSA87, &NO87, &[0; 7219 + 100], gas_limit),
                Err(Error::UnknownAddress)
            );
        }
    }

    #[test]
    fn at_0x14_malformed_and_wrong_input_answer_word_0() {
        // one byte short of the fixed part, and a zero key and signature
        for input in [&[0u8; 7218][..], &[0u8; 7219][..], &[0xffu8; 7219 + 64][..]] {
            let (used, out) = run(ADDR_MLDSA87, &S, input, u64::MAX).unwrap();
            assert_eq!(used, gas(ADDR_MLDSA87, &S, input.len()));
            assert_eq!(out, [0; 32]);
        }
    }
}
