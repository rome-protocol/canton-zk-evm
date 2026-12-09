// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! C23 (the approval decision), AR22 (default code) and C32 (the claim set).
mod common;
use common::*;
use ostia_frames::*;

fn u(v: u64) -> U256 {
    U256::from_u64(v)
}

const PAYER_A: Address = [0x44; 20];

/// The EIP's text for `APPROVE`, written again as plainly as it reads (E:773-793). `None` is a
/// revert.
fn oracle(cur: &Approval, i: &ApproveInput) -> Option<(Approval, u64, bool, bool)> {
    if i.address != i.resolved_target {
        return None;
    }
    let scope = i.scope.to_u64()?;
    let allowed = (i.frame_flags & 3) as u64;
    if scope == 0 || scope & !allowed != 0 {
        return None;
    }
    let mut next = *cur;
    let insufficient = i.payer_balance < i.max_cost;
    let new_account = if i.sender_dead { 25_000 } else { 0 };
    match scope {
        2 => {
            if cur.sender_approved || i.resolved_target != i.sender {
                return None;
            }
            next.sender_approved = true;
            Some((next, 0, false, false))
        }
        1 => {
            if cur.payer.is_some() || insufficient || !cur.sender_approved {
                return None;
            }
            next.payer = Some(i.resolved_target);
            Some((next, new_account, true, true))
        }
        3 => {
            if cur.sender_approved || cur.payer.is_some() {
                return None;
            }
            if i.resolved_target != i.sender || insufficient {
                return None;
            }
            next.sender_approved = true;
            next.payer = Some(i.resolved_target);
            Some((next, new_account, true, true))
        }
        _ => None,
    }
}

#[test]
fn c23_table() {
    let mut n = 0;
    for sender_approved in [false, true] {
        for payer in [None, Some(PAYER_A)] {
            for scope in [
                u(0),
                u(1),
                u(2),
                u(3),
                u(4),
                u(7),
                u(256),
                u(257),
                U256([1, 1, 0, 0]),
                U256::MAX,
            ] {
                for frame_flags in 0..=7u8 {
                    for resolved_is_sender in [false, true] {
                        for address_ok in [false, true] {
                            for balance in [0u64, 99, 100, 101] {
                                for dead in [false, true] {
                                    let resolved_target =
                                        if resolved_is_sender { SENDER } else { APP };
                                    let cur = Approval {
                                        sender_approved,
                                        payer,
                                    };
                                    let i = ApproveInput {
                                        scope,
                                        address: if address_ok {
                                            resolved_target
                                        } else {
                                            [0x55; 20]
                                        },
                                        frame_flags,
                                        resolved_target,
                                        sender: SENDER,
                                        payer_balance: u(balance),
                                        sender_dead: dead,
                                        max_cost: u(100),
                                    };
                                    let want = oracle(&cur, &i);
                                    match (approve(&cur, &i), want) {
                                        (ApproveOutcome::Revert, None) => {}
                                        (
                                            ApproveOutcome::Grant { next, extra_gas, increment_sender_nonce, collect_max_cost },
                                            Some((wn, wg, wi, wc)),
                                        ) => {
                                            assert_eq!(
                                                (next, extra_gas, increment_sender_nonce, collect_max_cost),
                                                (wn, wg, wi, wc)
                                            );
                                        }
                                        _ => panic!("approve and the plain reading differ for {cur:?} flags {frame_flags} scope {scope:?} sender {resolved_is_sender} addr {address_ok} balance {balance} dead {dead}"),
                                    }
                                    n += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(n > 10_000);
}

fn input(scope: u64, flags: u8, balance: u64) -> ApproveInput {
    ApproveInput {
        scope: u(scope),
        address: SENDER,
        frame_flags: flags,
        resolved_target: SENDER,
        sender: SENDER,
        payer_balance: u(balance),
        sender_dead: false,
        max_cost: u(100),
    }
}

#[test]
fn c23_balance_exact() {
    let cur = Approval::default();
    assert!(matches!(
        approve(&cur, &input(3, 3, 100)),
        ApproveOutcome::Grant { .. }
    ));
}

#[test]
fn c23_balance_one_short() {
    let cur = Approval::default();
    assert!(matches!(
        approve(&cur, &input(3, 3, 99)),
        ApproveOutcome::Revert
    ));
    let cur = Approval {
        sender_approved: true,
        payer: None,
    };
    assert!(matches!(
        approve(&cur, &input(1, 1, 99)),
        ApproveOutcome::Revert
    ));
}

#[test]
fn c23_sponsor_after_execution_only() {
    // The sender approves execution in one frame, a sponsor approves payment in a later one.
    let sender_frame = input(2, 2, 0);
    let ApproveOutcome::Grant { next, .. } = approve(&Approval::default(), &sender_frame) else {
        panic!("execution approval refused");
    };
    assert_eq!(
        next,
        Approval {
            sender_approved: true,
            payer: None
        }
    );
    let mut sponsor = input(1, 1, 1000);
    sponsor.address = APP;
    sponsor.resolved_target = APP;
    let ApproveOutcome::Grant {
        next: after,
        increment_sender_nonce,
        collect_max_cost,
        ..
    } = approve(&next, &sponsor)
    else {
        panic!("payment refused");
    };
    assert_eq!(
        after,
        Approval {
            sender_approved: true,
            payer: Some(APP)
        }
    );
    assert!(increment_sender_nonce && collect_max_cost);
}

#[test]
fn c23_sponsor_without_execution() {
    let mut sponsor = input(1, 1, 1000);
    sponsor.address = APP;
    sponsor.resolved_target = APP;
    assert!(matches!(
        approve(&Approval::default(), &sponsor),
        ApproveOutcome::Revert
    ));
}

#[test]
fn ar9_approve_charge_is_reported_for_a_dead_sender_only_with_payment() {
    let mut i = input(3, 3, 1000);
    i.sender_dead = true;
    let ApproveOutcome::Grant { extra_gas, .. } = approve(&Approval::default(), &i) else {
        panic!()
    };
    assert_eq!(extra_gas, 25_000);
    let mut e = input(2, 2, 0);
    e.sender_dead = true;
    let ApproveOutcome::Grant { extra_gas, .. } = approve(&Approval::default(), &e) else {
        panic!()
    };
    assert_eq!(extra_gas, 0);
}

// ---- default code (AR22) ----

fn pad(a: &Address) -> Word {
    let mut w = [0u8; 32];
    w[12..].copy_from_slice(a);
    w
}

/// A claim set that holds `(verifier, key, msg)` for one proof frame.
fn claim_set_with(verifier: Address, key: Word, msg: Word) -> ClaimSet {
    let mut d = vec![0u8; 64];
    d[..32].copy_from_slice(&key);
    d[32..].copy_from_slice(&msg);
    let tx = tx_of(&[
        frame(Mode::Proof, 0, Some(verifier), 1, &d),
        frame(Mode::Verify, 3, None, 1, &[]),
    ]);
    claim_set(&tx, &[0xee; 32])
}

fn key_81a1() -> Address {
    let mut a = [0u8; 20];
    a[18] = 0x81;
    a[19] = 0xa1;
    a
}

#[test]
fn ar14_eoa_verify_reverts() {
    // No claim in the set: the VERIFY branch of an account with no code reverts.
    let empty = claim_set_with(MLDSA65_VERIFIER, pad(&SENDER), [1; 32]);
    let sig = [0xee; 32];
    assert_eq!(
        default_code(Mode::Verify, 3, 0, &empty, &SENDER, &sig),
        DefaultCode::Revert
    );
}

#[test]
fn ar22_verify_scope_none() {
    let cs = claim_set_with(key_81a1(), pad(&SENDER), [0; 32]);
    assert_eq!(
        default_code(Mode::Verify, 0, 0, &cs, &SENDER, &[0xee; 32]),
        DefaultCode::Revert
    );
    assert_eq!(
        default_code(Mode::Verify, 4, 0, &cs, &SENDER, &[0xee; 32]),
        DefaultCode::Revert
    );
}

#[test]
fn ar22_verify_data_nonempty() {
    let cs = claim_set_with(key_81a1(), pad(&SENDER), [0; 32]);
    assert_eq!(
        default_code(Mode::Verify, 3, 1, &cs, &SENDER, &[0xee; 32]),
        DefaultCode::Revert
    );
}

#[test]
fn ar22_verify_claim_test_in_core() {
    let sig = [0xee; 32];
    // The claim (0x81a1, target, sig_hash) is in the set: the allowed scope is approved.
    let cs = claim_set_with(key_81a1(), pad(&SENDER), [0; 32]);
    assert_eq!(
        default_code(Mode::Verify, 3, 0, &cs, &SENDER, &sig),
        DefaultCode::Approve(3)
    );
    assert_eq!(
        default_code(Mode::Verify, 1, 0, &cs, &SENDER, &sig),
        DefaultCode::Approve(1)
    );
    // A claim for another target, another message or another verifier: revert.
    assert_eq!(
        default_code(Mode::Verify, 3, 0, &cs, &APP, &sig),
        DefaultCode::Revert
    );
    let other_msg = claim_set_with(key_81a1(), pad(&SENDER), [7; 32]);
    assert_eq!(
        default_code(Mode::Verify, 3, 0, &other_msg, &SENDER, &sig),
        DefaultCode::Revert
    );
    let other_verifier = claim_set_with(MLDSA65_VERIFIER, pad(&SENDER), [0; 32]);
    assert_eq!(
        default_code(Mode::Verify, 3, 0, &other_verifier, &SENDER, &sig),
        DefaultCode::Revert
    );
    // An explicit message equal to the signature hash is the same claim.
    let explicit = claim_set_with(key_81a1(), pad(&SENDER), sig);
    assert_eq!(
        default_code(Mode::Verify, 3, 0, &explicit, &SENDER, &sig),
        DefaultCode::Approve(3)
    );
}

#[test]
fn ar22_proof_reverts_and_sender_and_default_return() {
    let cs = claim_set_with(key_81a1(), pad(&SENDER), [0; 32]);
    let sig = [0xee; 32];
    assert_eq!(
        default_code(Mode::Proof, 0, 64, &cs, &SENDER, &sig),
        DefaultCode::Revert
    );
    assert_eq!(
        default_code(Mode::Sender, 0, 9, &cs, &SENDER, &sig),
        DefaultCode::Return
    );
    assert_eq!(
        default_code(Mode::Default, 4, 9, &cs, &SENDER, &sig),
        DefaultCode::Return
    );
}

#[test]
fn ar22_the_only_place_0x81a1_is_named() {
    let mut key = [0u8; 20];
    key[18] = 0x81;
    key[19] = 0xa1;
    let cs = claim_set_with(key, pad(&SENDER), [0x55; 32]);
    assert!(matches!(
        default_code(Mode::Verify, 3, 0, &cs, &SENDER, &[0x55; 32]),
        DefaultCode::Approve(_)
    ));
}

// ---- the claim set (C32) ----

fn two_claims() -> (FrameTx<'static>, Word) {
    static D1: [u8; 64] = {
        let mut d = [0u8; 64];
        d[0] = 1;
        d
    };
    static D2: [u8; 64] = {
        let mut d = [0u8; 64];
        d[0] = 2;
        d[32] = 9;
        d
    };
    let tx = tx_of(&[
        frame(Mode::Proof, 0, Some(MLDSA65_VERIFIER), 1, &D1),
        frame(Mode::Proof, 0, Some(MLDSA87_VERIFIER), 1, &D2),
        frame(Mode::Verify, 3, None, 1, &[]),
    ]);
    (tx, [0xaa; 32])
}

fn key(b: u8) -> Word {
    let mut k = [0u8; 32];
    k[0] = b;
    k
}

fn msg9() -> Word {
    let mut m = [0u8; 32];
    m[0] = 9;
    m
}

#[test]
fn c32_lookup() {
    let (tx, sig) = two_claims();
    let cs = claim_set(&tx, &sig);
    assert!(cs.has(&pad(&MLDSA65_VERIFIER), &key(1), &sig));
    assert!(cs.has(&pad(&MLDSA87_VERIFIER), &key(2), &msg9()));
    assert!(
        !cs.has(&pad(&MLDSA65_VERIFIER), &key(2), &sig),
        "another key"
    );
    assert!(
        !cs.has(&pad(&MLDSA87_VERIFIER), &key(2), &sig),
        "another message"
    );
    assert!(
        !cs.has(&pad(&MLDSA87_VERIFIER), &key(1), &sig),
        "another verifier"
    );
}

#[test]
fn c32_msg_equals_sighash() {
    let (tx, sig) = two_claims();
    let cs = claim_set(&tx, &sig);
    // The zero message of the frame was resolved to the signature hash.
    assert!(cs.has(&pad(&MLDSA65_VERIFIER), &key(1), &sig));
    assert!(!cs.has(&pad(&MLDSA65_VERIFIER), &key(1), &[0u8; 32]));
}

#[test]
fn c32_zero_msg_operand() {
    // A zero msg operand is the digest zero, not a sentinel: it matches no claim here.
    let (tx, sig) = two_claims();
    let cs = claim_set(&tx, &sig);
    for k in [key(1), key(2)] {
        assert!(!cs.has(&pad(&MLDSA65_VERIFIER), &k, &[0u8; 32]));
        assert!(!cs.has(&pad(&MLDSA87_VERIFIER), &k, &[0u8; 32]));
    }
}

#[test]
fn c32_upper_12_bytes_verifier() {
    let (tx, sig) = two_claims();
    let cs = claim_set(&tx, &sig);
    for at in 0..12 {
        let mut v = pad(&MLDSA65_VERIFIER);
        v[at] = 1;
        assert!(!cs.has(&v, &key(1), &sig), "byte {at}");
    }
}

#[test]
fn c32_order_independent() {
    let (tx, sig) = two_claims();
    let a = claim_set(&tx, &sig);
    let mut swapped = tx_of(&[tx.frames()[1], tx.frames()[0], tx.frames()[2]]);
    swapped.sender = tx.sender;
    let b = claim_set(&swapped, &sig);
    for (v, k, m) in [
        (pad(&MLDSA65_VERIFIER), key(1), sig),
        (pad(&MLDSA87_VERIFIER), key(2), msg9()),
        (pad(&MLDSA87_VERIFIER), key(1), sig),
    ] {
        assert_eq!(a.has(&v, &k, &m), b.has(&v, &k, &m));
    }
}

#[test]
fn c32_duplicate_claims() {
    static D: [u8; 70] = {
        let mut d = [0u8; 70];
        d[0] = 1;
        d
    };
    static D2: [u8; 90] = {
        let mut d = [0u8; 90];
        d[0] = 1;
        d[80] = 5;
        d
    };
    // Two proof frames prove the same claim with different proofs: it is one claim.
    let tx = tx_of(&[
        frame(Mode::Proof, 0, Some(MLDSA65_VERIFIER), 1, &D),
        frame(Mode::Proof, 0, Some(MLDSA65_VERIFIER), 1, &D2),
        frame(Mode::Verify, 3, None, 1, &[]),
    ]);
    let sig = [3u8; 32];
    let cs = claim_set(&tx, &sig);
    assert!(cs.has(&pad(&MLDSA65_VERIFIER), &key(1), &sig));
}

#[test]
fn c32_a_null_target_proof_frame_names_the_sender() {
    static D: [u8; 64] = {
        let mut d = [0u8; 64];
        d[0] = 1;
        d
    };
    let tx = tx_of(&[
        frame(Mode::Proof, 0, None, 1, &D),
        frame(Mode::Verify, 3, None, 1, &[]),
    ]);
    let sig = [3u8; 32];
    let cs = claim_set(&tx, &sig);
    assert!(cs.has(&pad(&SENDER), &key(1), &sig));
}
