// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! C26 to C29, AR9 (the core's part), AR12 and AR21: intrinsic cost, floor, fee budget,
//! settlement, the new-account test and the block-gas comparison.
mod common;
use common::*;
use ostia_frames::*;

fn anchors_of(tx: &FrameTx<'_>) -> Anchors {
    static_checks(tx, &rules()).unwrap()
}

fn u(v: u64) -> U256 {
    U256::from_u64(v)
}

/// An ML-DSA-65 send whose call has the given execution limit.
fn send65<'a>(proof: &'a [u8], call: &'a [u8], call_gas: u64) -> FrameTx<'a> {
    let mut f = send_frames(proof, call);
    f[2].exec_limit = call_gas;
    tx_of(&f)
}

fn send87<'a>(proof: &'a [u8], call: &'a [u8], call_gas: u64) -> FrameTx<'a> {
    let mut f = send_frames(proof, call);
    f[0].target = Some(MLDSA87_VERIFIER);
    f[0].exec_limit = 112_700;
    f[2].exec_limit = call_gas;
    tx_of(&f)
}

#[test]
fn c26_mldsa65_send() {
    // 12,000 + 3 x 475 + 4 x weight: claim weight 67 (a key of one non-zero byte and 31 zeros, a
    // zero message), proof 5,261 x 4, call data 4 x 4.
    let p = proof_data(5261);
    let tx = send65(&p, &[1, 2, 3, 4], 100_000);
    assert_eq!(
        anchors_of(&tx).intrinsic,
        12_000 + 3 * 475 + 4 * (67 + 5261 * 4 + 16)
    );
    assert_eq!(anchors_of(&tx).intrinsic, 97_933);
}

#[test]
fn c26_mldsa87_send() {
    let p = proof_data(7219);
    let tx = send87(&p, &[1, 2, 3, 4], 100_000);
    assert_eq!(
        anchors_of(&tx).intrinsic,
        12_000 + 3 * 475 + 4 * (67 + 7219 * 4 + 16)
    );
    assert_eq!(anchors_of(&tx).intrinsic, 129_261);
}

#[test]
fn c26_proof_priced_nonzero() {
    // A proof of zero bytes costs what a proof of non-zero bytes costs: its price is its length.
    let nz = proof_data(5261);
    let mut z = nz.clone();
    z[64..].fill(0);
    let a = anchors_of(&send65(&nz, &[1], 1000));
    let b = anchors_of(&send65(&z, &[1], 1000));
    assert_eq!(a.intrinsic, b.intrinsic);
}

#[test]
fn c26_claim_640() {
    // The claim's 64 bytes count by the token rule: a zero byte 1, any other 4.
    let mut d = proof_data(10);
    let base = anchors_of(&send65(&d, &[], 1000)).intrinsic;
    d[40] = 9; // one message byte becomes non-zero: +3 tokens
    assert_eq!(anchors_of(&send65(&d, &[], 1000)).intrinsic, base + 4 * 3);
    d[..32].fill(0xff);
    d[40] = 0;
    // key: 32 non-zero bytes instead of one non-zero and 31 zero: +31 x 3 tokens
    assert_eq!(anchors_of(&send65(&d, &[], 1000)).intrinsic, base + 4 * 93);
}

#[test]
fn c26_value_cost() {
    let p = proof_data(5261);
    let mut f = send_frames(&p, &[]).to_vec();
    let base = anchors_of(&tx_of(&f)).intrinsic;
    f[2].value = u(1);
    assert_eq!(
        anchors_of(&tx_of(&f)).intrinsic,
        base + 6000,
        "explicit target"
    );
    f[2].target = None;
    assert_eq!(anchors_of(&tx_of(&f)).intrinsic, base, "null target: none");
    f[2].target = Some(SENDER);
    assert_eq!(
        anchors_of(&tx_of(&f)).intrinsic,
        base,
        "the sender itself: none"
    );
    let mut g = send_frames(&p, &[]).to_vec();
    g.push(g[2]);
    g[2].value = u(1);
    g[3].value = u(1);
    assert_eq!(
        anchors_of(&tx_of(&g)).intrinsic
            - 475
            - anchors_of(&tx_of(&send_frames(&p, &[]))).intrinsic,
        12_000
    );
}

#[test]
fn c27_floor_binds_mldsa65() {
    let p = proof_data(5261);
    let tx = send65(&p, &[1, 2, 3, 4], 10_000);
    let a = anchors_of(&tx);
    // 12,000 + 3 x 475 + 10 x (4 x 5,329 data bytes)
    assert_eq!(a.calldata_floor, 13_425 + 10 * 4 * 5_329);
    assert_eq!(a.calldata_floor, 226_585);
    assert_eq!(a.standard_gas_limit, 97_933 + 66_300 + 40_000 + 10_000);
    assert!(a.calldata_floor > a.standard_gas_limit);
    assert_eq!(a.max_gas, 226_585);
    assert_eq!(a.execution_reservation, 226_585);
}

#[test]
fn c27_floor_binds_mldsa87() {
    let p = proof_data(7219);
    let a = anchors_of(&send87(&p, &[1, 2, 3, 4], 10_000));
    assert_eq!(a.calldata_floor, 13_425 + 10 * 4 * 7_287);
    assert_eq!(a.calldata_floor, 304_905);
    assert_eq!(a.max_gas, 304_905);
}

#[test]
fn c27_standard_binds() {
    let p = proof_data(5261);
    let a = anchors_of(&send65(&p, &[1, 2, 3, 4], 100_000));
    assert_eq!(a.standard_gas_limit, 97_933 + 66_300 + 40_000 + 100_000);
    assert!(a.standard_gas_limit > a.calldata_floor);
    assert_eq!(a.max_gas, a.standard_gas_limit);
}

#[test]
fn c27_floor_rate_10_not_16() {
    assert_eq!(FLOOR_TOKEN_COST, 10);
    // 100 bytes of data in one SENDER frame: the floor grows by 40 gas per byte.
    let d0 = vec![0u8; 1000];
    let d1 = vec![0u8; 1100];
    let v = frame(Mode::Verify, 3, None, 1, &[]);
    let f0 = anchors_of(&tx_of(&[v, frame(Mode::Sender, 0, Some(APP), 1, &d0)])).calldata_floor;
    let f1 = anchors_of(&tx_of(&[v, frame(Mode::Sender, 0, Some(APP), 1, &d1)])).calldata_floor;
    assert_eq!(f1 - f0, 100 * 40);
}

fn fee_tx<'a>(p: &'a [u8], max_fee: U256, tip: U256) -> FrameTx<'a> {
    let mut tx = send65(p, &[1, 2, 3, 4], 100_000);
    tx.max_fee = max_fee;
    tx.max_priority_fee_per_gas = tip;
    tx
}

#[test]
fn c28_max_fee_exact_and_one_wei_below() {
    let p = proof_data(5261);
    let a = anchors_of(&send65(&p, &[1, 2, 3, 4], 100_000));
    let required = a.max_gas * 7;
    let tx = fee_tx(&p, u(required), u(0));
    let f = fees(&tx, &a, &u(7)).unwrap();
    assert_eq!(f.required_max_fee, u(required));
    assert_eq!(f.max_priority_fee, u(0));
    assert_eq!(f.max_cost, u(required));
    assert_eq!(f.gas_price, u(7));
    let tx = fee_tx(&p, u(required - 1), u(0));
    assert_eq!(fees(&tx, &a, &u(7)).err(), Some(Error::InsufficientMaxFee));
}

#[test]
fn c28_tip_capped() {
    let p = proof_data(5261);
    let a = anchors_of(&send65(&p, &[1, 2, 3, 4], 100_000));
    let required = a.max_gas * 7;
    // The tip would be 3 x max_gas, the room is 1,000 wei.
    let tx = fee_tx(&p, u(required + 1000), u(3));
    let f = fees(&tx, &a, &u(7)).unwrap();
    assert_eq!(f.max_priority_fee, u(1000));
    assert_eq!(f.max_cost, u(required + 1000));
    assert_eq!(f.gas_price, u(7 + 1000 / a.max_gas));
    // Room for the whole tip: the price per gas is exact.
    let tx = fee_tx(&p, u(required + 3 * a.max_gas + 5), u(3));
    let f = fees(&tx, &a, &u(7)).unwrap();
    assert_eq!(f.max_priority_fee, u(3 * a.max_gas));
    assert_eq!(f.gas_price, u(10));
    // The division rounds down.
    let tx = fee_tx(&p, u(required + a.max_gas + 77), u(5));
    let f = fees(&tx, &a, &u(7)).unwrap();
    assert_eq!(f.max_priority_fee, u(a.max_gas + 77));
    assert_eq!(f.gas_price, u(8));
}

#[test]
fn c28_tip_zero() {
    let p = proof_data(5261);
    let a = anchors_of(&send65(&p, &[1, 2, 3, 4], 100_000));
    let tx = fee_tx(&p, u(a.max_gas * 9), u(0));
    let f = fees(&tx, &a, &u(7)).unwrap();
    assert_eq!((f.max_priority_fee, f.gas_price), (u(0), u(7)));
}

#[test]
fn c28_base_fee_zero() {
    let p = proof_data(5261);
    let a = anchors_of(&send65(&p, &[1, 2, 3, 4], 100_000));
    let tx = fee_tx(&p, u(5 * a.max_gas), u(5));
    let f = fees(&tx, &a, &u(0)).unwrap();
    assert_eq!(f.required_max_fee, u(0));
    assert_eq!(f.max_priority_fee, u(5 * a.max_gas));
    assert_eq!(f.gas_price, u(5));
}

#[test]
fn c28_no_overflow_u256() {
    // The tip cap is 2^256 - 1: the product is above it, so the tip is all the room.
    let p = proof_data(5261);
    let a = anchors_of(&send65(&p, &[1, 2, 3, 4], 100_000));
    let required = a.max_gas * 7;
    let max_fee = U256::MAX;
    let tx = fee_tx(&p, max_fee, U256::MAX);
    let f = fees(&tx, &a, &u(7)).unwrap();
    let room = max_fee.checked_sub(&u(required)).unwrap();
    assert_eq!(f.max_priority_fee, room);
    assert_eq!(f.max_cost, max_fee);
}

#[test]
fn c28_product_above_2_256_is_insufficient_max_fee() {
    let p = proof_data(5261);
    let a = anchors_of(&send65(&p, &[1, 2, 3, 4], 100_000));
    let tx = fee_tx(&p, U256::MAX, u(0));
    assert_eq!(
        fees(&tx, &a, &U256::MAX).err(),
        Some(Error::InsufficientMaxFee)
    );
}

fn used_all(tx: &FrameTx<'_>, gas: &[u64]) -> Vec<FrameUsed> {
    tx.frames()
        .iter()
        .zip(gas)
        .map(|(_, g)| FrameUsed {
            status: Status::Success,
            gas_used: *g,
        })
        .collect()
}

struct Ctx<'a> {
    tx: FrameTx<'a>,
    a: Anchors,
    f: Fees,
}

fn ctx<'a>(
    p: &'a [u8],
    call: &'a [u8],
    call_gas: u64,
    max_fee: U256,
    tip: U256,
    base: u64,
) -> Ctx<'a> {
    let mut tx = send65(p, call, call_gas);
    tx.max_fee = max_fee;
    tx.max_priority_fee_per_gas = tip;
    let a = anchors_of(&tx);
    let f = fees(&tx, &a, &u(base)).unwrap();
    Ctx { tx, a, f }
}

#[test]
fn c29_proof_frame_charged_limit_and_halted_frame_whole_limit() {
    let p = proof_data(5261);
    let c = ctx(&p, &[1, 2, 3, 4], 100_000, u(10_000_000_000), u(2), 7);
    // proof frame: its whole limit; VERIFY used 30,000 of 40,000; the call halted: whole limit.
    let used = used_all(&c.tx, &[66_300, 30_000, 100_000]);
    let s = settle(&c.tx, &c.a, &c.f, &used, 0, &u(7)).unwrap();
    assert_eq!(s.tx_unused_gas, 10_000);
    assert_eq!(s.gas_used_before_refund, c.a.standard_gas_limit - 10_000);
    assert_eq!(s.gas_used, s.gas_used_before_refund);
}

#[test]
fn c29_refund_cap_one_fifth() {
    let p = proof_data(5261);
    let c = ctx(&p, &[1, 2, 3, 4], 100_000, u(10_000_000_000), u(2), 7);
    let used = used_all(&c.tx, &[66_300, 40_000, 100_000]);
    let before = c.a.standard_gas_limit;
    let big = settle(&c.tx, &c.a, &c.f, &used, u64::MAX, &u(7)).unwrap();
    assert_eq!(big.applied_refund, before / 5);
    let small = settle(&c.tx, &c.a, &c.f, &used, 1234, &u(7)).unwrap();
    assert_eq!(small.applied_refund, 1234);
    assert_eq!(small.gas_used, before - 1234);
}

#[test]
fn c29_floor_binds() {
    let p = proof_data(5261);
    let c = ctx(&p, &[1, 2, 3, 4], 10_000, u(10_000_000_000), u(2), 7);
    // Almost nothing used by the VERIFY frame and the call: the floor is what is charged.
    let used = used_all(&c.tx, &[66_300, 0, 0]);
    let s = settle(&c.tx, &c.a, &c.f, &used, 0, &u(7)).unwrap();
    assert_eq!(s.gas_used, c.a.calldata_floor);
    assert!(s.gas_used_before_refund < c.a.calldata_floor);
}

#[test]
fn c29_skipped_frames_unused() {
    let p = proof_data(5261);
    let c = ctx(&p, &[1, 2, 3, 4], 100_000, u(10_000_000_000), u(2), 7);
    let used = vec![
        FrameUsed {
            status: Status::Success,
            gas_used: 66_300,
        },
        FrameUsed {
            status: Status::Success,
            gas_used: 40_000,
        },
        FrameUsed {
            status: Status::Skipped,
            gas_used: 0,
        },
    ];
    let s = settle(&c.tx, &c.a, &c.f, &used, 0, &u(7)).unwrap();
    assert_eq!(s.tx_unused_gas, 100_000);
    assert_eq!(
        settle(&c.tx, &c.a, &c.f, &used[..2], 0, &u(7)).err(),
        Some(Error::FrameCount)
    );
}

#[test]
fn c29_payer_refund_exact() {
    let p = proof_data(5261);
    for (max_fee, tip, used_call) in [
        (10_000_000_000u64, 2u64, 100_000u64),
        (10_000_000_000, 2, 3),
        (1_000_000_000_000, 100, 55_555),
        (10_000_000_000, 0, 55_555),
    ] {
        let c = ctx(&p, &[1, 2, 3, 4], 100_000, u(max_fee), u(tip), 7);
        let used = used_all(&c.tx, &[66_300, 31_337, used_call]);
        let s = settle(&c.tx, &c.a, &c.f, &used, 500, &u(7)).unwrap();
        let total = s
            .payer_refund
            .checked_add(&s.base_fee_paid)
            .unwrap()
            .checked_add(&s.priority_fee_paid)
            .unwrap();
        assert_eq!(total, c.f.max_cost);
        assert_eq!(s.base_fee_paid, u(7 * s.gas_used));
        assert_eq!(block_gas_used(&s), s.gas_used);
    }
}

#[test]
fn c29_no_negative_refund_at_the_extreme() {
    // base fee x max gas is all of max_fee and gas_used is max_gas: the refund is exactly 0.
    let p = proof_data(5261);
    let a = anchors_of(&send65(&p, &[1, 2, 3, 4], 100_000));
    let c = ctx(&p, &[1, 2, 3, 4], 100_000, u(a.max_gas * 7), u(0), 7);
    let used = used_all(&c.tx, &[66_300, 40_000, 100_000]);
    let s = settle(&c.tx, &c.a, &c.f, &used, 0, &u(7)).unwrap();
    assert_eq!(s.gas_used, a.max_gas);
    assert_eq!(s.payer_refund, u(0));
}

#[test]
fn c29_tip_cap_max() {
    let p = proof_data(5261);
    let c = ctx(&p, &[1, 2, 3, 4], 100_000, U256::MAX, U256::MAX, 7);
    let used = used_all(&c.tx, &[66_300, 40_000, 100_000]);
    let s = settle(&c.tx, &c.a, &c.f, &used, 0, &u(7)).unwrap();
    assert_eq!(
        s.priority_fee_paid,
        c.f.max_cost.checked_sub(&s.base_fee_paid).unwrap()
    );
    assert_eq!(s.payer_refund, u(0));
    let total = s.base_fee_paid.checked_add(&s.priority_fee_paid).unwrap();
    assert_eq!(total, c.f.max_cost);
}

#[test]
fn ar9_dead_means_no_code_nonce0_balance0() {
    assert!(is_dead(0, &U256::ZERO, false));
    assert!(!is_dead(1, &U256::ZERO, false));
    assert!(
        !is_dead(0, &u(1), false),
        "a balance and nonce 0 is not dead"
    );
    assert!(!is_dead(0, &U256::ZERO, true));
}

#[test]
fn ar9_value_charge() {
    assert_eq!(value_charge(&u(1), true), 25_000);
    assert_eq!(value_charge(&u(1), false), 0);
    assert_eq!(value_charge(&U256::ZERO, true), 0);
}

#[test]
fn ar12_gas_price_is_one_value() {
    let p = proof_data(5261);
    let a = anchors_of(&send65(&p, &[1, 2, 3, 4], 100_000));
    let tx = fee_tx(&p, u(a.max_gas * 7 + a.max_gas * 3), u(3));
    let f = fees(&tx, &a, &u(7)).unwrap();
    assert_eq!(f.gas_price, u(10));
}

#[test]
fn ar21_block_gas() {
    let p = proof_data(5261);
    let a = anchors_of(&send65(&p, &[1, 2, 3, 4], 100_000));
    let r = a.execution_reservation;
    assert!(fits_block(&a, 30_000_000, 0));
    assert!(fits_block(&a, r + 1000, 1000), "exactly the remaining gas");
    assert!(!fits_block(&a, r + 999, 1000), "one over");
    assert!(!fits_block(&a, 1000, 2000), "used above the limit: no wrap");
    assert!(fits_block(&a, u64::MAX, 0));
    assert!(!fits_block(&a, r - 1, 0));
}
