// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// Random and awkward inputs: never a panic, always a 32-byte word of 0 or 1, gas never falls as the input grows.
mod common;
use common::*;
use ostia_mldsa::{gas, run, Settings, ADDR_MLDSA44, ADDR_MLDSA65};

const S: Settings = Settings {
    time: 0,
    base44: 39_168,
    base65: 65_720,
    per_word: 42,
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
    for addr in [ADDR_MLDSA44, ADDR_MLDSA65] {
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
            let pk_len = if addr == ADDR_MLDSA44 { 1312 } else { 1952 };
            input[pk_len..fixed].fill(fill);
            check(addr, &input);
        }
    }
}

#[test]
fn gas_never_falls_as_the_input_grows() {
    for addr in [ADDR_MLDSA44, ADDR_MLDSA65] {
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
    };
    for addr in [ADDR_MLDSA44, ADDR_MLDSA65] {
        let mut last = 0;
        for len in (0..200_000usize).step_by(7) {
            let g = gas(addr, &big, len);
            assert!(g >= last);
            last = g;
        }
    }
}
