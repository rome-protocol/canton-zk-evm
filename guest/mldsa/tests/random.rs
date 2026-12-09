// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// Random and awkward inputs: never a panic, always a 32-byte word of 0 or 1, gas never falls as the input grows.
mod common;
use common::*;
use ostia_mldsa::{gas, run, Error, Level87, Settings, ADDR_MLDSA44, ADDR_MLDSA65, ADDR_MLDSA87};

const S: Settings = Settings {
    time: 0,
    base44: 39_168,
    base65: 65_720,
    per_word: 42,
    l87: Some(Level87 {
        time87: 0,
        base87: 112_000,
    }),
};

fn check(addr: u8, input: &[u8]) {
    let (used, out) = run(addr, &S, input, u64::MAX).unwrap();
    assert_eq!(used, gas(addr, &S, input.len()));
    assert!(
        out[..31].iter().all(|b| *b == 0) && out[31] <= 1,
        "not a word of 0 or 1"
    );
}

#[test]
fn random_inputs_of_every_size_class() {
    let mut rng = Rng(0x72616e64);
    for addr in [ADDR_MLDSA44, ADDR_MLDSA65, ADDR_MLDSA87] {
        let fixed = fixed_len(addr);
        // random bytes: below, at and above the fixed part
        for len in [
            0usize,
            1,
            2,
            31,
            32,
            33,
            fixed - 2,
            fixed - 1,
            fixed,
            fixed + 1,
            fixed + 33,
            fixed + 4096,
        ] {
            for _ in 0..4 {
                let input = rng.vec(len);
                check(addr, &input);
            }
        }
        for _ in 0..200 {
            let len = rng.below(fixed + 600);
            let input = rng.vec(len);
            check(addr, &input);
        }
        // awkward byte patterns across the whole input
        for fill in [0x00u8, 0xff, 0xaa, 0x55, 0x01, 0x80] {
            for len in [fixed, fixed + 1, fixed + 32, fixed + 200] {
                check(addr, &vec![fill; len]);
            }
        }
        // a valid-looking key with every coefficient pattern in the signature
        for fill in [0x00u8, 0xff] {
            let mut input = rng.vec(fixed + 64);
            input[pk_len(addr)..fixed].fill(fill);
            check(addr, &input);
        }
    }
}

#[test]
fn gas_never_falls_as_the_input_grows() {
    for addr in [ADDR_MLDSA44, ADDR_MLDSA65, ADDR_MLDSA87] {
        let mut last = 0;
        for len in 0..30_000usize {
            let g = gas(addr, &S, len);
            assert!(g >= last, "falls at {len}");
            last = g;
        }
        let mut last = 0;
        let mut len = 0usize;
        while len < usize::MAX / 2 {
            let g = gas(addr, &S, len);
            assert!(g >= last);
            last = g;
            len = len * 2 + 1;
        }
        assert!(gas(addr, &S, usize::MAX) >= last);
    }
    // monotone also under settings near the cap
    let big = Settings {
        time: 0,
        base44: u64::MAX / 2,
        base65: u64::MAX - 100,
        per_word: u64::MAX / 3,
        l87: Some(Level87 {
            time87: 0,
            base87: u64::MAX - 7,
        }),
    };
    for addr in [ADDR_MLDSA44, ADDR_MLDSA65, ADDR_MLDSA87] {
        let mut last = 0;
        for len in (0..200_000usize).step_by(7) {
            let g = gas(addr, &big, len);
            assert!(g >= last);
            last = g;
        }
    }
}

#[test]
fn without_the_level_0x14_is_unknown_for_any_input_and_any_gas() {
    let s = Settings { l87: None, ..S };
    let mut rng = Rng(0x3837);
    for len in [0usize, 1, 100, 7218, 7219, 7220, 7251, 20_000] {
        let input = rng.vec(len);
        for gas_limit in [0, 112_000, u64::MAX] {
            assert_eq!(
                run(ADDR_MLDSA87, &s, &input, gas_limit),
                Err(Error::UnknownAddress)
            );
        }
        assert_eq!(gas(ADDR_MLDSA87, &s, len), u64::MAX);
    }
}
