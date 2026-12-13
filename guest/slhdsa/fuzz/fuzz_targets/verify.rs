// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// SLH-DSA verify on any bytes. The first byte picks the parameter set (its value modulo 3: SHA2-128s at 0x15, -192s at 0x16, -256s at 0x17); the key, the signature and
// the message follow, and a key or signature that the data is too short for is padded with zeros, so that every input reaches slh-dsa's verify.
// Never a panic (a panic is the crash libFuzzer reports), the gas is the crate's, and the answer is a word of 0 or 1.
#![no_main]
use libfuzzer_sys::fuzz_target;
use ostia_slhdsa::{
    gas, run, sizes, Error, Settings, ADDR_SLHDSA128S, ADDR_SLHDSA192S, ADDR_SLHDSA256S,
};

const S: Settings = Settings {
    time: 0,
    base128s: 31_113,
    base192s: 91_255,
    base256s: 136_595,
    per_word: 30,
};

fn take(data: &[u8], at: usize, len: usize) -> Vec<u8> {
    let mut v = vec![0u8; len];
    if at < data.len() {
        let n = len.min(data.len() - at);
        v[..n].copy_from_slice(&data[at..at + n]);
    }
    v
}

fuzz_target!(|data: &[u8]| {
    let Some((&pick, rest)) = data.split_first() else {
        return;
    };
    let addr = [ADDR_SLHDSA128S, ADDR_SLHDSA192S, ADDR_SLHDSA256S][usize::from(pick % 3)];
    let (pk, sig) = sizes(addr).unwrap();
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
