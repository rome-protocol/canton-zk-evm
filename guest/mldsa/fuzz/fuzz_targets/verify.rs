// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// ML-DSA.Verify on any bytes. The first byte picks the parameter set (its value modulo 3: ML-DSA-44 at 0x12, ML-DSA-65 at 0x13, ML-DSA-87 at 0x14); the key, the signature and
// the message follow, and a key or signature that the data is too short for is padded with zeros, so that every input reaches libcrux's verify.
// Never a panic (a panic is the crash libFuzzer reports), the gas is the crate's, and the answer is a word of 0 or 1.
#![no_main]
use libfuzzer_sys::fuzz_target;
use ostia_mldsa::{gas, run, Error, Level87, Settings, ADDR_MLDSA44, ADDR_MLDSA65, ADDR_MLDSA87};

const S: Settings = Settings { time: 0, base44: 39_168, base65: 65_720, per_word: 42, l87: Some(Level87 { time87: 0, base87: 112_000 }) };

fn take(data: &[u8], at: usize, len: usize) -> Vec<u8> {
    let mut v = vec![0u8; len];
    if at < data.len() {
        let n = len.min(data.len() - at);
        v[..n].copy_from_slice(&data[at..at + n]);
    }
    v
}

fuzz_target!(|data: &[u8]| {
    let Some((&pick, rest)) = data.split_first() else { return };
    let (addr, pk, sig) = match pick % 3 {
        0 => (ADDR_MLDSA44, 1312, 2420),
        1 => (ADDR_MLDSA65, 1952, 3309),
        _ => (ADDR_MLDSA87, 2592, 4627),
    };
    let mut input = take(rest, 0, pk);
    input.extend(take(rest, pk, sig));
    input.extend_from_slice(rest.get(pk + sig..).unwrap_or(&[]));
    let (used, out) = run(addr, &S, &input, u64::MAX).expect("u64::MAX is enough gas");
    assert_eq!(used, gas(addr, &S, input.len()));
    assert!(out[..31] == [0; 31] && out[31] <= 1, "not a word of 0 or 1");
    // Charged first: one gas less is out of gas, and no check runs.
    assert_eq!(run(addr, &S, &input, used - 1), Err(Error::OutOfGas));
    // The same bytes through the raw layout (input as it is, any length): also never a panic.
    let _ = run(addr, &S, rest, u64::MAX);
});
