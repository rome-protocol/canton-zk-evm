// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// Replays vectors/mldsa.json through `run`: the word and the gas of every vector.
mod common;
use common::*;
use ostia_mldsa::{run, Error, ADDR_MLDSA44, ADDR_MLDSA65, ADDR_MLDSA87};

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
    for addr in [ADDR_MLDSA44, ADDR_MLDSA65, ADDR_MLDSA87] {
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

#[test]
fn every_level_has_the_same_classes_and_gets_the_other_levels_valid_inputs() {
    let (_, vectors) = load_vectors();
    let count = |addr: u8| vectors.iter().filter(|v| v.addr == addr).count();
    assert_eq!(count(ADDR_MLDSA87), count(ADDR_MLDSA44));
    assert_eq!(count(ADDR_MLDSA87), count(ADDR_MLDSA65));
    // A valid input of one level, 2048 bytes of message, is given to each of the other two addresses and is invalid there.
    for addr in [ADDR_MLDSA44, ADDR_MLDSA65, ADDR_MLDSA87] {
        let crossed = vectors
            .iter()
            .filter(|v| {
                v.addr == addr
                    && v.output[31] == 0
                    && [ADDR_MLDSA44, ADDR_MLDSA65, ADDR_MLDSA87]
                        .iter()
                        .filter(|o| **o != addr)
                        .any(|o| v.input.len() == 2048 + fixed_len(*o))
            })
            .count();
        assert_eq!(
            crossed, 2,
            "addr {addr:#x}: the other two levels' valid inputs"
        );
    }
}

#[test]
fn without_the_level_in_the_settings_0x14_is_unknown_for_every_vector() {
    let (settings, vectors) = load_vectors();
    let s = ostia_mldsa::Settings {
        l87: None,
        ..settings
    };
    let mut n = 0;
    for v in vectors.iter().filter(|v| v.addr == ADDR_MLDSA87) {
        assert_eq!(
            run(v.addr, &s, &v.input, u64::MAX),
            Err(Error::UnknownAddress)
        );
        assert_eq!(ostia_mldsa::gas(v.addr, &s, v.input.len()), u64::MAX);
        n += 1;
    }
    assert!(n >= 20, "{n} vectors at 0x14");
}

// vectors/mldsa-prices.json: the same inputs and answers as mldsa.json, at the prices from the release.
#[test]
fn the_prices_file_has_the_same_inputs_and_answers_and_the_gas_of_the_new_prices() {
    let (old, old_vectors) = load_vectors();
    let (new, new_vectors) = load_price_vectors();
    assert_eq!(old_vectors.len(), new_vectors.len());
    // Not the old prices: a file that repeated the old gas would test nothing.
    assert_ne!(
        (old.base44, old.base65, old.l87, old.per_word),
        (new.base44, new.base65, new.l87, new.per_word)
    );
    assert!(
        new.base44 < old.base44
            && new.base65 < old.base65
            && new.l87.unwrap().base87 < old.l87.unwrap().base87
            && new.per_word < old.per_word
    );
    let mut differ = 0;
    for (i, (o, n)) in old_vectors.iter().zip(&new_vectors).enumerate() {
        assert_eq!(
            (o.addr, &o.input, &o.output),
            (n.addr, &n.input, &n.output),
            "vector {i}"
        );
        differ += usize::from(o.gas != n.gas);
        // The gas worked out from the settings of its file, not by calling the crate: base, and the per-word price for each 32 bytes of message.
        let msg = n.input.len().saturating_sub(fixed_len(n.addr)) as u64;
        let base = match n.addr {
            ADDR_MLDSA44 => new.base44,
            ADDR_MLDSA65 => new.base65,
            _ => new.l87.unwrap().base87,
        };
        assert_eq!(n.gas, base + new.per_word * msg.div_ceil(32), "vector {i}");
    }
    assert_eq!(
        differ,
        new_vectors.len(),
        "every vector is priced differently"
    );
}

#[test]
fn every_price_vector_gives_its_word_and_its_gas_and_one_less_gas_fails() {
    let (settings, vectors) = load_price_vectors();
    for (i, v) in vectors.iter().enumerate() {
        let (used, out) = run(v.addr, &settings, &v.input, u64::MAX).unwrap();
        assert_eq!(
            (out.to_vec(), used),
            (v.output.clone(), v.gas),
            "vector {i}"
        );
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
