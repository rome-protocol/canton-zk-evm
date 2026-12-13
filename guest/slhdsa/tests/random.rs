// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// Random and awkward inputs: never a panic, always a 32-byte word of 0 or 1 at the crate's gas (R4, R7), gas never falls as the input grows (R2).
mod common;
use common::*;
use ostia_slhdsa::{gas, run, sizes, Settings};

fn check(addr: u8, input: &[u8]) {
    let (used, out) = run(addr, &A, input, u64::MAX).unwrap();
    assert_eq!(used, gas(addr, &A, input.len()));
    assert!(
        out[..31].iter().all(|b| *b == 0) && out[31] <= 1,
        "not a word of 0 or 1"
    );
}

#[test]
fn random_inputs_of_every_size_class() {
    let mut rng = Rng(0x72616e64);
    for addr in ADDRS {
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
            for _ in 0..3 {
                check(addr, &rng.vec(len));
            }
        }
        for _ in 0..40 {
            let len = rng.below(fixed + 600);
            check(addr, &rng.vec(len));
        }
        // awkward byte patterns across the whole input
        for fill in [0x00u8, 0xff, 0xaa, 0x55, 0x01, 0x80] {
            for len in [fixed, fixed + 1, fixed + 32, fixed + 200] {
                check(addr, &vec![fill; len]);
            }
        }
        // random key and message with an all-zero or all-one signature
        for fill in [0x00u8, 0xff] {
            let mut input = rng.vec(fixed + 64);
            input[sizes(addr).unwrap().0..fixed].fill(fill);
            check(addr, &input);
        }
    }
}

#[test]
fn gas_never_falls_as_the_input_grows() {
    for addr in ADDRS {
        let mut last = 0;
        for len in 0..40_000usize {
            let g = gas(addr, &A, len);
            assert!(g >= last, "falls at {len}");
            last = g;
        }
        let mut last = 0;
        let mut len = 0usize;
        while len < usize::MAX / 2 {
            let g = gas(addr, &A, len);
            assert!(g >= last);
            last = g;
            len = len * 2 + 1;
        }
        assert!(gas(addr, &A, usize::MAX) >= last);
    }
    // monotone also under settings near the cap
    let big = Settings {
        time: 0,
        base128s: u64::MAX / 2,
        base192s: u64::MAX - 100,
        base256s: u64::MAX - 7,
        per_word: u64::MAX / 3,
    };
    for addr in ADDRS {
        let mut last = 0;
        for len in (0..200_000usize).step_by(7) {
            let g = gas(addr, &big, len);
            assert!(g >= last);
            last = g;
        }
    }
}
