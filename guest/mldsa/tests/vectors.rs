// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// Replays vectors/mldsa.json through `run`: the word and the gas of every vector.
mod common;
use common::*;
use ostia_mldsa::{run, Error, ADDR_MLDSA44, ADDR_MLDSA65};

#[test]
fn every_vector_gives_its_word_and_its_gas() {
    let (settings, vectors) = load_vectors();
    assert!(vectors.len() >= 40);
    for (i, v) in vectors.iter().enumerate() {
        let (used, out) = run(v.addr, &settings, &v.input, u64::MAX).unwrap();
        assert_eq!(
            out.to_vec(),
            v.output,
            "vector {i}: addr {:#x}, input {} bytes",
            v.addr,
            v.input.len()
        );
        assert_eq!(
            used,
            v.gas,
            "vector {i}: addr {:#x}, input {} bytes",
            v.addr,
            v.input.len()
        );
        // Charges first: one gas short refuses, exactly enough passes
        assert_eq!(
            run(v.addr, &settings, &v.input, v.gas - 1),
            Err(Error::OutOfGas),
            "vector {i}"
        );
        assert_eq!(
            run(v.addr, &settings, &v.input, v.gas).map(|(g, o)| (g, o.to_vec())),
            Ok((v.gas, v.output.clone())),
            "vector {i}"
        );
    }
}

#[test]
fn the_file_covers_what_the_design_asks_for() {
    let (_, vectors) = load_vectors();
    for addr in [ADDR_MLDSA44, ADDR_MLDSA65] {
        let fixed = fixed_len(addr);
        let of =
            |f: &dyn Fn(&Vector) -> bool| vectors.iter().filter(|v| v.addr == addr && f(v)).count();
        let valid = |v: &Vector| v.output[31] == 1;
        // valid inputs at the boundary lengths, a step of SHAKE, 1 KB and 100 KB
        for extra in [0usize, 1, 31, 32, 33, 69, 70, 71, 1024, 102_400] {
            assert!(
                of(&|v| valid(v) && v.input.len() == fixed + extra) >= 1,
                "addr {addr:#x}: valid at fixed + {extra}"
            );
        }
        assert!(
            of(&|v| v.input.len() == fixed - 1) >= 1,
            "malformed at fixed - 1"
        );
        assert!(of(&|v| v.input.is_empty()) >= 1);
        assert!(
            of(&|v| !valid(v) && v.input.len() >= fixed) >= 6,
            "bad signatures and messages"
        );
        assert!(
            of(&|v| !valid(v) && v.input.len() < fixed) >= 4,
            "malformed inputs"
        );
    }
}
