// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// leanSPHINCS verify on any bytes. The data is the key, the message and the signature one after the other, each padded with zeros to its size, so that every input reaches the scheme's check:
// `verify` never panics, `verify_claim` never panics (on these bytes, and on the raw data as a claim), and the claim of these three fields answers what `verify` answers.
#![no_main]
use libfuzzer_sys::fuzz_target;
use ostia_leansphincs::{claim::verify_claim, verify, MESSAGE_LEN, PUB_KEY_SIZE, SIG_SIZE};

fn take(data: &[u8], at: usize, len: usize) -> Vec<u8> {
    let mut v = vec![0u8; len];
    if at < data.len() {
        let n = len.min(data.len() - at);
        v[..n].copy_from_slice(&data[at..at + n]);
    }
    v
}

fuzz_target!(|data: &[u8]| {
    let key = take(data, 0, PUB_KEY_SIZE);
    let message = take(data, PUB_KEY_SIZE, MESSAGE_LEN);
    let signature = take(data, PUB_KEY_SIZE + MESSAGE_LEN, SIG_SIZE);
    let answer = verify(&key, &message, &signature);
    let claim = [&[40u8, 40][..], &key, &message, &signature].concat();
    assert_eq!(verify_claim(&claim), answer);
    let _ = verify_claim(data);
    let _ = verify(data, data, data);
});
