// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// Kani proofs of the rules R0 to R5, R7 and R8 of the crate's spec (R6 has no harness; the harnesses that give `run` an input cap it at `MAX` bytes). Run with `cargo kani --lib -Z stubbing --harness <name>` (README, "Proofs"). `verify`, the one
// private function that calls slh-dsa, is replaced per harness: by a stub that fails the proof if it is called, or by one that returns any bool.
// Where `gas` is called with a symbolic price and length, the 64-bit product is hard for the default solver: those harnesses name kissat, which is much faster on them (R2 is not: kissat is slower there).
use crate::*;

/// The longest input a harness gives `run`: the fixed part of 0x17 and 64 bytes of message. Only the length matters to `run`'s own code.
const MAX: usize = 29_856 + 64;
static BYTES: [u8; MAX] = [0; MAX];

fn any_settings() -> Settings {
    Settings {
        time: kani::any(),
        base128s: kani::any(),
        base192s: kani::any(),
        base256s: kani::any(),
        per_word: kani::any(),
    }
}

fn any_input() -> &'static [u8] {
    let len: usize = kani::any();
    kani::assume(len <= MAX);
    &BYTES[..len]
}

fn known(addr: u8) -> bool {
    (ADDR_SLHDSA128S..=ADDR_SLHDSA256S).contains(&addr)
}

fn never_called(_: u8, _: &[u8], _: &[u8], _: &[u8]) -> bool {
    panic!("the check ran");
}

fn any_word(_: u8, _: &[u8], _: &[u8], _: &[u8]) -> bool {
    kani::any()
}

fn by_message_length(_: u8, _: &[u8], _: &[u8], msg: &[u8]) -> bool {
    msg.len() % 2 == 0
}

#[kani::proof]
#[kani::stub(crate::verify, never_called)]
fn r0_unknown_address() {
    let addr: u8 = kani::any();
    kani::assume(!known(addr));
    assert_eq!(
        run(addr, &any_settings(), any_input(), kani::any()),
        Err(Error::UnknownAddress)
    );
}

#[kani::proof]
fn r1_sizes() {
    let addr: u8 = kani::any();
    let want = match addr {
        0x15 => Some((32, 7856)),
        0x16 => Some((48, 16224)),
        0x17 => Some((64, 29792)),
        _ => None,
    };
    assert_eq!(sizes(addr), want);
}

#[kani::proof]
fn r2_gas_is_the_u128_formula() {
    let addr: u8 = kani::any();
    kani::assume(known(addr));
    let (s, len): (Settings, usize) = (any_settings(), kani::any());
    let (pk, sig) = sizes(addr).unwrap();
    let base = match addr {
        0x15 => s.base128s,
        0x16 => s.base192s,
        _ => s.base256s,
    };
    let words = (len.saturating_sub(pk + sig) as u128).div_ceil(32);
    let want = (base as u128 + s.per_word as u128 * words).min(u64::MAX as u128);
    assert_eq!(gas(addr, &s, len) as u128, want);
}

#[kani::proof]
#[kani::solver(kissat)]
#[kani::stub(crate::verify, never_called)]
fn r3_out_of_gas_runs_no_check() {
    let addr: u8 = kani::any();
    kani::assume(known(addr));
    let (s, input, limit) = (any_settings(), any_input(), kani::any());
    kani::assume(limit < gas(addr, &s, input.len()));
    assert_eq!(run(addr, &s, input, limit), Err(Error::OutOfGas));
}

#[kani::proof]
#[kani::solver(kissat)]
#[kani::stub(crate::verify, any_word)]
fn r4_the_answer_is_a_word_and_the_gas_is_gas() {
    let addr: u8 = kani::any();
    kani::assume(known(addr));
    let (s, input, limit) = (any_settings(), any_input(), kani::any());
    kani::assume(limit >= gas(addr, &s, input.len()));
    let (used, word) = run(addr, &s, input, limit).unwrap();
    assert_eq!(used, gas(addr, &s, input.len()));
    assert!(word[..31] == [0; 31] && word[31] <= 1);
}

#[kani::proof]
#[kani::stub(crate::verify, never_called)]
fn r5_a_short_input_is_word_0_with_no_check() {
    let addr: u8 = kani::any();
    kani::assume(known(addr));
    let (s, input, limit) = (any_settings(), any_input(), kani::any());
    let (pk, sig) = sizes(addr).unwrap();
    kani::assume(input.len() < pk + sig);
    kani::assume(limit >= gas(addr, &s, input.len()));
    assert_eq!(
        run(addr, &s, input, limit),
        Ok((gas(addr, &s, input.len()), [0; 32]))
    );
}

#[kani::proof]
#[kani::stub(crate::verify, any_word)]
fn r7_run_never_panics() {
    let _ = run(kani::any(), &any_settings(), any_input(), kani::any());
}

#[kani::proof]
fn r8_serves() {
    let (addr, time): (u8, u64) = (kani::any(), kani::any());
    let s = any_settings();
    assert_eq!(serves(addr, Some(&s), time), time >= s.time && known(addr));
    assert!(!serves(addr, None, time));
}

#[kani::proof]
#[kani::solver(kissat)]
#[kani::stub(crate::verify, by_message_length)]
fn r8_run_never_reads_the_time() {
    let (addr, s, input, limit) = (kani::any(), any_settings(), any_input(), kani::any());
    let other = Settings {
        time: kani::any(),
        ..s
    };
    assert_eq!(run(addr, &s, input, limit), run(addr, &other, input, limit));
}
