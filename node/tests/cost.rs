// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The work an opcode does is bounded by what it is charged: reading a field of the running frame transaction or a frame's data costs the same however large the
//! transaction is, and the node's own record of transient writes is kept only while a frame transaction runs.
mod common;

use std::time::{Duration, Instant};

use alloy_primitives::Address;
use common::*;
use ostia_frames::Mode;

const LOOP_GAS: u64 = 3_000_000;

/// `FRAMEDATALOAD(0, 2)` in a loop (frame 2 is the SENDER frame that runs it): JUMPDEST, PUSH1 2, PUSH0, FRAMEDATALOAD, POP, PUSH0, JUMP.
const DATALOAD_LOOP: &[u8] = &[0x5b, 0x60, 0x02, 0x5f, 0xb1, 0x50, 0x5f, 0x56];
/// `FRAMEDATACOPY(0, 0, 32, 2)` in a loop: JUMPDEST, PUSH1 2, PUSH1 32, PUSH0, PUSH0, FRAMEDATACOPY, PUSH0, JUMP.
const DATACOPY_LOOP: &[u8] = &[0x5b, 0x60, 0x02, 0x60, 0x20, 0x5f, 0x5f, 0xb2, 0x5f, 0x56];
/// `TXPARAM(9)` in a loop: JUMPDEST, PUSH1 9, TXPARAM, POP, PUSH0, JUMP.
const TXPARAM_LOOP: &[u8] = &[0x5b, 0x60, 0x09, 0xb0, 0x50, 0x5f, 0x56];
/// `FRAMEPARAM(0, 1)` in a loop: JUMPDEST, PUSH1 1, PUSH0, FRAMEPARAM, POP, PUSH0, JUMP.
const FRAMEPARAM_LOOP: &[u8] = &[0x5b, 0x60, 0x01, 0x5f, 0xb3, 0x50, 0x5f, 0x56];

const LOOPER: Address = Address::new([0x7a; 20]);

/// Runs a send whose frame 2 loops `code` until its gas is gone, with `data_len` zero bytes of data in that frame and `extra_frames` more frames after it: the time the
/// transaction took.
fn time_loop(code: &[u8], data_len: usize, extra_frames: usize) -> Duration {
    let key = key65(1);
    let mut evm = evm_at(T, &world65(&key, &[(LOOPER, code_account(code, 0, 1))]));
    let data = vec![0u8; data_len];
    let mut frames = vec![verify(), f(Mode::Sender, 0, Some(LOOPER), LOOP_GAS, &data)];
    for _ in 0..extra_frames {
        frames.push(call(APP, 30_000));
    }
    let raw = signed(&key, frames, 1);
    let start = Instant::now();
    let result = run(&mut evm, raw).expect("a valid send");
    let took = start.elapsed();
    assert_eq!(result.ext.frames[2].status, 0, "the loop runs out of gas");
    assert_eq!(result.ext.frames[2].gas_used, LOOP_GAS);
    took
}

fn best_of_three(code: &[u8], data_len: usize, extra_frames: usize) -> Duration {
    (0..3).map(|_| time_loop(code, data_len, extra_frames)).min().unwrap()
}

#[test]
fn reading_a_frames_data_costs_the_same_whatever_the_size_of_the_data() {
    for (name, code) in [("FRAMEDATALOAD", DATALOAD_LOOP), ("FRAMEDATACOPY", DATACOPY_LOOP)] {
        let small = best_of_three(code, 32, 0);
        let large = best_of_three(code, 200_000, 0);
        assert!(large < small * 2 + Duration::from_millis(100), "{name}: {large:?} for 200,000 bytes of data against {small:?} for 32");
    }
}

#[test]
fn reading_the_transaction_costs_the_same_whatever_the_number_of_frames() {
    for (name, code) in [("TXPARAM", TXPARAM_LOOP), ("FRAMEPARAM", FRAMEPARAM_LOOP)] {
        let few = best_of_three(code, 0, 0);
        let many = best_of_three(code, 0, 58);
        assert!(many < few * 2 + Duration::from_millis(100), "{name}: {many:?} with 61 frames against {few:?} with 3");
    }
}

#[test]
fn a_stock_transaction_records_no_transient_write_for_the_frame_loop() {
    // TSTORE(0, 1): in a stock transaction nothing is to be cleared between frames, so nothing is kept.
    let accounts = [(OTHER, eoa(1_000_000_000_000_000_000)), (APP, code_account(TSTORE, 0, 1)), (COINBASE, eoa(0))];
    for time in [T - 1, T] {
        let mut evm = evm_at(time, &accounts);
        let result = run_tx(&mut evm, &type_2_call(OTHER, 0, APP, 100_000, &[]));
        assert!(result.status);
        assert_eq!(evm.ext().transient_writes_recorded(), 0, "time {time}");
    }
}

#[test]
fn the_record_of_transient_writes_is_empty_after_a_frame_transaction() {
    let key = key65(1);
    let both: &[u8] = &[0x60, 0x00, 0x5c, 0x60, 0x05, 0x55, 0x60, 0x01, 0x60, 0x00, 0x5d, 0x00];
    let mut evm = evm_at(T, &world65(&key, &[(LOOPER, code_account(both, 0, 1))]));
    let result = run(&mut evm, signed(&key, vec![verify(), call(LOOPER, 100_000), call(LOOPER, 100_000)], 1)).unwrap();
    assert_eq!(statuses(&result.ext), [1, 1, 1, 1]);
    assert_eq!(evm.ext().transient_writes_recorded(), 0);
}

#[test]
fn a_transient_slot_cleared_between_frames_does_not_come_back_with_an_unrolled_batch() {
    // Frame 2 (in a batch with frame 3, which reverts) writes TSTORE(0, 1) in LOOPER; the batch is unrolled; frame 4 reads LOOPER's slot 0 into storage: it is 0.
    let key = key65(1);
    let both: &[u8] = &[0x60, 0x00, 0x5c, 0x60, 0x05, 0x55, 0x60, 0x01, 0x60, 0x00, 0x5d, 0x00];
    let mut evm = evm_at(T, &world65(&key, &[(LOOPER, code_account(both, 0, 1)), (OTHER, code_account(REVERT, 0, 1))]));
    let raw = signed(&key, vec![verify(), call(LOOPER, 100_000).flags(4), call(OTHER, 50_000), call(LOOPER, 100_000)], 1);
    let result = run(&mut evm, raw).unwrap();
    assert_eq!(statuses(&result.ext), [1, 1, 1, 0, 1]);
    assert_eq!(slot(&mut evm, LOOPER, 5), alloy_primitives::U256::ZERO, "the transient write of the unrolled frame is gone, and was gone before the last frame");
}
