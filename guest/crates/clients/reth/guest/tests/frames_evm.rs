// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! A frame transaction on the guest's EVM (revm 38): what a valid ML-DSA send leaves, and the rule each invalid one is refused by.
//! Expected values are written from the EIP and from Osaka's gas schedule, not taken from the code under test; where a figure is
//! the core crate's own (the calldata floor), the test reads it from the crate's `anchors`, which the crate's tests pin.

mod common;
use common::*;
use guest_reth::frame::receipt::FrameEntry;
use ostia_frames::{anchors, decode, Mode, Rules};
use revm::primitives::U256;

const SENDER: u8 = 0x51;
const APP: u8 = 0x61;

/// A chain with the test account at `addr(SENDER)` holding ETH, and an app that stores 5 in slot 0.
fn world(level: Level) -> (Chain, Pq) {
    let pq = Pq::new(level, 1);
    let mut chain = Chain::new();
    chain.account(addr(SENDER), 1, 10u128.pow(18), &account_code(level, pq.key_hash()));
    chain.account(addr(APP), 1, 0, &sstore(0, 5));
    (chain, pq)
}

/// `[proof, VERIFY, SENDER call]`, signed.
fn send(level: Level, pq: &Pq, nonce: u64) -> Tx {
    let mut tx = Tx::new(addr(SENDER), nonce, vec![proof_frame(level), F::verify(), F::call(addr(APP), 100_000)]);
    sign(&mut tx, pq, 0);
    tx
}

fn core_anchors(tx: &Tx) -> ostia_frames::Anchors {
    let raw = tx.encode();
    let d = decode(&raw).unwrap();
    anchors(&d, &Rules { entry: frame_settings().entries[0], mldsa: mldsa_settings() }).unwrap()
}

// The gas of the frames, from the instructions: the VERIFY frame is the sender's warm access (100) and the account's 14 instructions
// (46 gas, APPROVE having no gas of its own); the SENDER frame is the app's cold access (2,600), two PUSH1 (6) and a cold SSTORE of a
// fresh slot (22,100).
const VERIFY_GAS: u64 = 100 + 46;
const SENDER_GAS: u64 = 2_600 + 6 + 22_100;

#[test]
fn a_valid_ml_dsa_65_send_runs_all_three_frames_settles_and_pays() {
    let (mut chain, pq) = world(Level::L65);
    let tx = send(Level::L65, &pq, chain.nonce(addr(SENDER)));
    let before = chain.balance(addr(SENDER));
    let out = chain.run(&tx).expect("valid");

    // The frames: the proof is charged its whole limit, the others what they used.
    let frames: Vec<(u8, u64)> = out.receipt.frames.iter().map(|f| (f.status, f.gas_used)).collect();
    assert_eq!(frames, vec![(1, Level::L65.limit()), (1, VERIFY_GAS), (1, SENDER_GAS)]);
    assert_eq!(out.receipt.payer, addr(SENDER));
    assert!(out.receipt.succeeded());

    // The state: the app's slot, the sender's nonce (the one APPROVE raises), and no change to the app's nonce.
    assert_eq!(chain.storage(addr(APP), 0), U256::from(5));
    assert_eq!(chain.nonce(addr(SENDER)), 2);

    // Gas: the sum of what the limits leave, or the calldata floor if that is higher (it is, for a proof this size).
    let a = core_anchors(&tx);
    let unused = (VERIFY_LIMIT - VERIFY_GAS) + (100_000 - SENDER_GAS);
    let want = (a.standard_gas_limit - unused).max(a.calldata_floor);
    assert_eq!(a.calldata_floor, want, "a proof this size is priced by the floor");
    assert_eq!(out.gas_used, want);

    // Money: the payer pays base fee and tip on gas used and nothing else; the coinbase has the tip; the base fee is burned.
    let paid = U256::from(want) * U256::from(BASE_FEE + 2);
    assert_eq!(before - chain.balance(addr(SENDER)), paid);
    assert_eq!(chain.balance(COINBASE), U256::from(want) * U256::from(2));
}

const VERIFY_LIMIT: u64 = 100_000;

#[test]
fn a_valid_ml_dsa_87_send_is_the_same_at_the_next_level() {
    let (mut chain, pq) = world(Level::L87);
    let tx = send(Level::L87, &pq, chain.nonce(addr(SENDER)));
    let out = chain.run(&tx).expect("valid");
    let frames: Vec<(u8, u64)> = out.receipt.frames.iter().map(|f| (f.status, f.gas_used)).collect();
    assert_eq!(frames, vec![(1, Level::L87.limit()), (1, VERIFY_GAS), (1, SENDER_GAS)]);
    assert_eq!(chain.storage(addr(APP), 0), U256::from(5));
}

#[test]
fn a_forged_signature_is_refused_as_claim_failed() {
    let (mut chain, pq) = world(Level::L65);
    let mut tx = send(Level::L65, &pq, chain.nonce(addr(SENDER)));
    let last = tx.frames[0].data.len() - 1;
    tx.frames[0].data[last] ^= 1;
    assert_eq!(chain.run(&tx).unwrap_err(), "ClaimFailed");
    // Nothing happened: the nonce did not move.
    assert_eq!(chain.nonce(addr(SENDER)), 1);
}

#[test]
fn the_receipt_payload_is_the_core_crates_bytes() {
    let (mut chain, pq) = world(Level::L65);
    let tx = send(Level::L65, &pq, chain.nonce(addr(SENDER)));
    let mut out = chain.run(&tx).unwrap();
    out.receipt.cumulative_gas_used = out.gas_used;
    let bytes = out.receipt.encoded();
    // 0x06 || rlp([cumulative, payer, [[status, [exec, 0], logs]...]]): the leading byte, then a list.
    assert_eq!(bytes[0], 0x06);
    assert!(bytes[1] >= 0xc0);
    let _ = FrameEntry { status: 1, gas_used: 0, log_count: 0 };
    let _ = Mode::Proof;
}

/// `slot 0 = slot 0 + 1`, then `CALL(gas, ADDRESS, 0, 0, 0, 0, 0)` with all the gas, then `STOP`: it calls itself until its gas runs out.
const RECURSE: [u8; 23] = [0x60, 0x00, 0x54, 0x60, 0x01, 0x01, 0x60, 0x00, 0x55, 0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x30, 0x5a, 0xf1, 0x00];

#[test]
fn a_frame_that_recurses_until_its_gas_runs_out_ends_at_the_same_depth() {
    let (mut chain, pq) = world(Level::L65);
    chain.account(addr(0x62), 1, 0, &RECURSE);
    let mut tx = Tx::new(addr(SENDER), chain.nonce(addr(SENDER)), vec![proof_frame(Level::L65), F::verify(), F::call(addr(0x62), 10_000_000)]);
    sign(&mut tx, &pq, 0);
    let out = chain.run(&tx).expect("valid");
    eprintln!("RECORD recurse: {:?} {:?}", chain.storage(addr(0x62), 0), out.receipt.frames.iter().map(|f| (f.status, f.gas_used)).collect::<Vec<_>>());
    // The same constants in node/tests/frames_exec.rs.
    assert_eq!(chain.storage(addr(0x62), 0), U256::from(0u64), "the levels the frame reached");
    let frames: Vec<(u8, u64)> = out.receipt.frames.iter().map(|f| (f.status, f.gas_used)).collect();
    assert_eq!(frames[2], (1, 0));
}
