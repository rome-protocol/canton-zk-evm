// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// The sizes, the gas at the edges of the by-hand table of the spec (R2), unknown addresses (R0), the gas limit one short and exact (R3), inputs shorter than the
// fixed part (R5), and the activation rule (R8).
mod common;
use common::*;
use ostia_slhdsa::{
    gas, run, serves, sizes, Error, Settings, ADDR_SLHDSA128S as A128, ADDR_SLHDSA192S as A192,
    ADDR_SLHDSA256S as A256,
};

#[test]
fn the_sizes_are_slh_dsa_and_fips_205() {
    assert_eq!(sizes(A128), Some((32, 7856)));
    assert_eq!(sizes(A192), Some((48, 16224)));
    assert_eq!(sizes(A256), Some((64, 29792)));
    assert_eq!(
        (
            fips205::slh_dsa_sha2_128s::PK_LEN,
            fips205::slh_dsa_sha2_128s::SIG_LEN
        ),
        (32, 7856)
    );
    assert_eq!(
        (
            fips205::slh_dsa_sha2_192s::PK_LEN,
            fips205::slh_dsa_sha2_192s::SIG_LEN
        ),
        (48, 16224)
    );
    assert_eq!(
        (
            fips205::slh_dsa_sha2_256s::PK_LEN,
            fips205::slh_dsa_sha2_256s::SIG_LEN
        ),
        (64, 29792)
    );
    // slh-dsa takes a key and a signature of exactly these sizes and no other
    macro_rules! slh_dsa_takes_exactly {
        ($p:ty, $pk:expr, $sig:expr) => {
            for (len, ok) in [($pk - 1, false), ($pk, true), ($pk + 1, false)] {
                assert_eq!(
                    slh_dsa::VerifyingKey::<$p>::try_from(&vec![0u8; len][..]).is_ok(),
                    ok
                );
            }
            for (len, ok) in [($sig - 1, false), ($sig, true), ($sig + 1, false)] {
                assert_eq!(
                    slh_dsa::Signature::<$p>::try_from(&vec![0u8; len][..]).is_ok(),
                    ok
                );
            }
        };
    }
    slh_dsa_takes_exactly!(slh_dsa::Sha2_128s, 32, 7856);
    slh_dsa_takes_exactly!(slh_dsa::Sha2_192s, 48, 16224);
    slh_dsa_takes_exactly!(slh_dsa::Sha2_256s, 64, 29792);
}

#[test]
fn only_three_addresses_are_known() {
    for addr in 0..=u8::MAX {
        assert_eq!(sizes(addr).is_some(), ADDRS.contains(&addr), "{addr:#x}");
    }
}

#[test]
fn gas_at_every_row_of_the_table_under_settings_a() {
    let rows: [(u8, usize, u64); 14] = [
        (A128, 0, 1_000),
        (A128, 7_887, 1_000),
        (A128, 7_888, 1_000),
        (A128, 7_889, 1_006),
        (A128, 7_920, 1_006),
        (A128, 7_921, 1_012),
        (A128, 110_288, 20_200),
        (A192, 16_272, 2_000),
        (A192, 16_273, 2_006),
        (A192, 16_304, 2_006),
        (A192, 16_305, 2_012),
        (A256, 29_856, 3_000),
        (A256, 29_857, 3_006),
        (A256, 132_256, 22_200),
    ];
    for (addr, len, want) in rows {
        assert_eq!(gas(addr, &A, len), want, "{addr:#x} at {len}");
    }
}

#[test]
fn gas_is_capped_and_never_wraps() {
    let s = Settings {
        base128s: u64::MAX,
        per_word: 1,
        ..A
    };
    assert_eq!(gas(A128, &s, 7_889), u64::MAX);
    let s = Settings {
        base128s: 5,
        per_word: 1 << 63,
        ..A
    };
    assert_eq!(gas(A128, &s, 7_889), 9_223_372_036_854_775_813);
    assert_eq!(gas(A128, &s, 7_921), u64::MAX);
    assert_eq!(gas(A128, &s, usize::MAX), u64::MAX);
    // the longest input, under settings A: 3,000 + 6 x ceil((2^64 - 1 - 29,856) / 32)
    assert_eq!(gas(A256, &A, usize::MAX), 3_458_764_513_820_538_330);
}

#[test]
fn an_unknown_address_costs_everything_and_is_unknown_at_any_gas_limit() {
    for addr in [0x00, 0x14, 0x18, 0xff] {
        for len in [0usize, 7_888, 100_000] {
            assert_eq!(gas(addr, &A, len), u64::MAX);
            for limit in [0, 1_000, u64::MAX] {
                assert_eq!(
                    run(addr, &A, &vec![0; len], limit),
                    Err(Error::UnknownAddress)
                );
            }
        }
    }
}

#[test]
fn the_gas_limit_one_short_is_out_of_gas_and_exact_is_ok() {
    let input = vec![0u8; 7_888];
    assert_eq!(run(A128, &A, &input, 999), Err(Error::OutOfGas));
    assert_eq!(run(A128, &A, &input, 1_000).map(|(g, _)| g), Ok(1_000));
    assert_eq!(run(A128, &A, &input, u64::MAX).map(|(g, _)| g), Ok(1_000));
    let input = vec![0u8; 7_889];
    assert_eq!(run(A128, &A, &input, 1_005), Err(Error::OutOfGas));
    assert_eq!(run(A128, &A, &input, 1_006).map(|(g, _)| g), Ok(1_006));
    assert_eq!(run(A128, &A, &input, 0), Err(Error::OutOfGas));
}

#[test]
fn an_input_shorter_than_the_fixed_part_is_word_0_at_the_base_gas() {
    let input = vec![0u8; 7_887];
    assert_eq!(run(A128, &A, &input, 999), Err(Error::OutOfGas));
    assert_eq!(run(A128, &A, &input, 1_000), Ok((1_000, [0; 32])));
    for addr in ADDRS {
        let base = gas(addr, &A, 0);
        for len in [0, 1, fixed_len(addr) - 1] {
            assert_eq!(run(addr, &A, &vec![0xff; len], base), Ok((base, [0; 32])));
        }
    }
}

#[test]
fn activation_is_the_settings_time_and_the_three_addresses() {
    assert!(!serves(A128, Some(&A), 99));
    assert!(serves(A128, Some(&A), 100));
    for addr in 0..=u8::MAX {
        for time in [0, 99, 100, u64::MAX] {
            assert!(!serves(addr, None, time));
            assert_eq!(
                serves(addr, Some(&A), time),
                time >= 100 && ADDRS.contains(&addr)
            );
        }
    }
}
