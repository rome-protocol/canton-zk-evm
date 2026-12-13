// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// Replays vectors/slhdsa.json through `run`: the word and the gas of every vector.
mod common;
use common::*;
use ostia_slhdsa::{run, Error, ADDR_SLHDSA128S, ADDR_SLHDSA192S, ADDR_SLHDSA256S};

#[test]
fn every_vector_gives_its_word_and_its_gas() {
    let (settings, vectors) = load_vectors();
    assert_eq!(settings, A, "the file's gas is under settings A");
    assert!(vectors.len() >= 60);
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
fn the_file_covers_what_the_spec_asks_for() {
    let (_, vectors) = load_vectors();
    for (addr, edges) in [
        (ADDR_SLHDSA128S, &[5usize, 6, 69, 70][..]),
        (ADDR_SLHDSA192S, &[37, 38][..]),
        (ADDR_SLHDSA256S, &[13, 14][..]),
    ] {
        let fixed = fixed_len(addr);
        let of =
            |f: &dyn Fn(&Vector) -> bool| vectors.iter().filter(|v| v.addr == addr && f(v)).count();
        let valid = |v: &Vector| v.output[31] == 1;
        // valid inputs at the message lengths of the gas words, the hash block edges, 1 KB and 100 KB
        for extra in [0usize, 1, 31, 32, 33, 1024, 102_400].iter().chain(edges) {
            assert!(
                of(&|v| valid(v) && v.input.len() == fixed + extra) >= 1,
                "addr {addr:#x}: valid at fixed + {extra}"
            );
        }
        assert!(
            of(&|v| v.input.len() == fixed - 1) >= 1,
            "malformed at fixed - 1"
        );
        assert!(of(&|v| v.input.len() == 1 && !valid(v)) >= 1, "one byte");
        assert!(of(&|v| v.input.is_empty() && !valid(v)) >= 1, "empty");
        // a flipped bit in the signature (3), the message (1) and the key (1), and an all-zero key and signature
        assert!(
            of(&|v| !valid(v) && v.input.len() == fixed + 32) >= 6,
            "bad bits and all zero, 32-byte message"
        );
    }
}

#[test]
fn every_set_has_the_same_classes_and_each_valid_input_is_given_to_the_other_two_addresses() {
    let (_, vectors) = load_vectors();
    let count = |addr: u8| vectors.iter().filter(|v| v.addr == addr).count();
    let sets = [ADDR_SLHDSA128S, ADDR_SLHDSA192S, ADDR_SLHDSA256S];
    // 7 lengths, the set's block edges, 3 + 1 + 1 flipped bits, all zero, 3 malformed, 2 crossed: 18 + edges
    assert_eq!(count(ADDR_SLHDSA128S), 22);
    assert_eq!(count(ADDR_SLHDSA192S), 20);
    assert_eq!(count(ADDR_SLHDSA256S), 20);
    // The 32-byte-message valid input of a set, at each of the other two addresses, is invalid there.
    for addr in sets {
        let crossed = vectors
            .iter()
            .filter(|v| {
                v.addr == addr
                    && v.output[31] == 0
                    && sets
                        .iter()
                        .filter(|o| **o != addr)
                        .any(|o| v.input.len() == fixed_len(*o) + 32)
            })
            .count();
        assert_eq!(
            crossed, 2,
            "addr {addr:#x}: the other two sets' valid inputs"
        );
    }
}
