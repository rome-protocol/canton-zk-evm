// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! AR13 (the values of the six opcodes) and C18 (the receipt payload).
mod common;
use common::*;
use ostia_frames::*;

fn u(v: u64) -> U256 {
    U256::from_u64(v)
}

fn addr_word(a: &Address) -> U256 {
    let mut w = [0u8; 32];
    w[12..].copy_from_slice(a);
    U256::from_be_bytes(&w)
}

#[test]
fn ar13_stack_orders_and_gas() {
    let by_code = |c: u8| *OPS.iter().find(|o| o.opcode == c).unwrap();
    assert_eq!(OPS.len(), 6);
    assert_eq!((by_code(0xaa).pops, by_code(0xaa).gas), (3, 0)); // offset, length, scope
    assert_eq!((by_code(0xb0).pops, by_code(0xb0).gas), (1, 2)); // param
    assert_eq!((by_code(0xb1).pops, by_code(0xb1).gas), (2, 3)); // offset, frameIndex
    assert_eq!((by_code(0xb2).pops, by_code(0xb2).gas), (4, 3)); // memOffset, dataOffset, length, frameIndex
    assert_eq!((by_code(0xb3).pops, by_code(0xb3).gas), (2, 2)); // frameIndex on top, then param
    assert_eq!((by_code(0xb4).pops, by_code(0xb4).gas), (3, 3)); // verifier on top, key, msg
}

fn sample() -> FrameTx<'static> {
    static PD: [u8; 70] = {
        let mut d = [0u8; 70];
        d[0] = 1;
        d
    };
    let mut tx = tx_of(&[
        frame(Mode::Proof, 0, Some(MLDSA65_VERIFIER), 66_300, &PD),
        frame(Mode::Verify, 3, None, 40_000, &[]),
        {
            let mut f = frame(Mode::Sender, 4, Some(APP), 777, &[9, 8, 7]);
            f.value = u(5);
            f
        },
        frame(Mode::Sender, 0, Some(APP), 1, &[1]),
    ]);
    tx.nonce = 42;
    tx.max_fee = u(1000);
    tx.max_priority_fee_per_gas = u(3);
    tx
}

#[test]
fn ar13_txparam_each() {
    let tx = sample();
    let sig = [0xab; 32];
    let q = |p: u64| txparam(&tx, 2, &sig, &u(p));
    assert_eq!(q(0x00), Ok(u(6)));
    assert_eq!(q(0x01), Ok(u(42)));
    assert_eq!(q(0x02), Ok(addr_word(&SENDER)));
    assert_eq!(q(0x03), Ok(u(3)));
    assert_eq!(q(0x04), Ok(u(1000)));
    assert_eq!(q(0x07), Ok(u(0)));
    assert_eq!(q(0x08), Ok(U256::from_be_bytes(&sig)));
    assert_eq!(q(0x09), Ok(u(4)));
    assert_eq!(q(0x0a), Ok(u(2)));
    assert_eq!(q(0x0b), Ok(u(0)));
    for bad in [0x05u64, 0x06, 0x0c, 0xff, 1 << 40] {
        assert_eq!(q(bad), Err(Halt), "{bad}");
    }
    assert_eq!(txparam(&tx, 0, &sig, &U256::MAX), Err(Halt));
}

#[test]
fn ar13_state_params_zero() {
    let tx = sample();
    let lp = FrameLoop::new();
    assert_eq!(txparam(&tx, 0, &[0; 32], &u(0x0b)), Ok(u(0)));
    assert_eq!(frameparam(&tx, &lp, 3, &u(2), &u(0x09)), Ok(u(0)));
}

fn finished_loop(tx: &FrameTx<'_>, upto: usize) -> FrameLoop {
    let mut lp = FrameLoop::new();
    for i in 0..upto {
        lp.begin_frame(tx, i).unwrap();
        if i == 1 {
            lp.set_approval(Approval {
                sender_approved: true,
                payer: Some(SENDER),
            });
        }
        lp.end_frame(tx, i, FrameResult::Success, 10 * (i as u64 + 1))
            .unwrap();
    }
    lp
}

#[test]
fn ar13_frameparam_each() {
    let tx = sample();
    let lp = finished_loop(&tx, 3);
    let q = |idx: u64, p: u64| frameparam(&tx, &lp, 3, &u(idx), &u(p));
    assert_eq!(
        q(1, 0x00),
        Ok(addr_word(&SENDER)),
        "a null target resolves to the sender"
    );
    assert_eq!(q(2, 0x00), Ok(addr_word(&APP)));
    assert_eq!(q(2, 0x01), Ok(u(777)));
    assert_eq!(q(2, 0x02), Ok(u(2)));
    assert_eq!(q(2, 0x03), Ok(u(4)));
    assert_eq!(q(2, 0x04), Ok(u(3)));
    assert_eq!(q(0, 0x05), Ok(u(1)));
    assert_eq!(q(1, 0x06), Ok(u(3)));
    assert_eq!(q(2, 0x06), Ok(u(0)));
    assert_eq!(q(2, 0x07), Ok(u(1)));
    assert_eq!(q(1, 0x07), Ok(u(0)));
    assert_eq!(q(2, 0x08), Ok(u(5)));
    assert_eq!(q(2, 0x09), Ok(u(0)));
    assert_eq!(q(0, 0x0a), Ok(u(66_300)), "a proof frame: its whole limit");
    assert_eq!(q(1, 0x0a), Ok(u(20)));
    assert_eq!(q(2, 0x0a), Ok(u(30)));
    assert_eq!(q(1, 0x0b), Ok(u(0)));
}

#[test]
fn ar13_frameparam_halts() {
    let tx = sample();
    let lp = finished_loop(&tx, 2);
    // The current frame is 2: 0x05, 0x0A and 0x0B halt for it and for a later one.
    for idx in [2u64, 3] {
        for p in [0x05u64, 0x0a, 0x0b] {
            assert_eq!(
                frameparam(&tx, &lp, 2, &u(idx), &u(p)),
                Err(Halt),
                "{idx} {p}"
            );
        }
        // The static ones are readable.
        assert!(frameparam(&tx, &lp, 2, &u(idx), &u(0x01)).is_ok());
    }
    assert_eq!(
        frameparam(&tx, &lp, 2, &u(4), &u(0x01)),
        Err(Halt),
        "out of range"
    );
    assert_eq!(frameparam(&tx, &lp, 2, &U256::MAX, &u(0x01)), Err(Halt));
    assert_eq!(
        frameparam(&tx, &lp, 2, &u(0), &u(0x0c)),
        Err(Halt),
        "undefined"
    );
    assert_eq!(frameparam(&tx, &lp, 2, &u(0), &U256::MAX), Err(Halt));
}

#[test]
fn ar13_frameparam_status_of_a_skipped_frame() {
    let tx = tx_of(&[
        frame(Mode::Verify, 3, None, 40_000, &[]),
        frame(Mode::Sender, 4, Some(APP), 1000, &[]),
        frame(Mode::Sender, 0, Some(APP), 1000, &[]),
        frame(Mode::Sender, 0, Some(APP), 1000, &[]),
    ]);
    let mut lp = FrameLoop::new();
    lp.begin_frame(&tx, 0).unwrap();
    lp.set_approval(Approval {
        sender_approved: true,
        payer: Some(SENDER),
    });
    lp.end_frame(&tx, 0, FrameResult::Success, 1).unwrap();
    lp.begin_frame(&tx, 1).unwrap();
    lp.end_frame(&tx, 1, FrameResult::Failure, 1000).unwrap();
    assert_eq!(lp.begin_frame(&tx, 2).unwrap(), Begin::Skip);
    assert_eq!(frameparam(&tx, &lp, 3, &u(2), &u(0x05)), Ok(u(2)));
}

#[test]
fn ar13_framedata_proof() {
    let tx = sample();
    // From a SENDER frame (2): data of frames 1 to 3 is readable, a proof frame's is not.
    assert_eq!(framedata(&tx, 2, &u(1)), Ok(&[][..]));
    assert_eq!(framedata(&tx, 2, &u(2)), Ok(&[9u8, 8, 7][..]));
    assert_eq!(framedata(&tx, 2, &u(0)), Err(Halt));
    assert_eq!(framedata(&tx, 2, &u(4)), Err(Halt), "out of range");
    assert_eq!(framedata(&tx, 2, &U256::MAX), Err(Halt));
    // From inside a proof frame nothing is readable.
    assert_eq!(framedata(&tx, 0, &u(2)), Err(Halt));
}

// ---- the receipt payload (C18) ----

fn independent_receipt(cum: u64, payer: &Address, frames: &[(u64, u64, u64, Vec<u8>)]) -> Vec<u8> {
    let fr: Vec<Vec<u8>> = frames
        .iter()
        .map(|(s, e, st, logs)| {
            item_list(&[
                item_int(*s),
                item_list(&[item_int(*e), item_int(*st)]),
                logs.clone(),
            ])
        })
        .collect();
    let body = item_list(&[item_int(cum), item_str(payer), item_list(&fr)]);
    [&[0x06u8][..], &body].concat()
}

fn receipt(frames: &[(Status, u64, Vec<u8>)], cum: u64) -> (Vec<u8>, usize) {
    let fr: Vec<FrameReceipt<'_>> = frames
        .iter()
        .map(|(s, g, l)| FrameReceipt {
            status: *s,
            gas_used_execution: *g,
            gas_used_state: 0,
            logs_rlp: l,
        })
        .collect();
    let mut out = vec![0u8; receipt_len(cum, &SENDER, &fr)];
    let n = encode_receipt(cum, &SENDER, &fr, &mut out).unwrap();
    assert_eq!(n, out.len());
    (out, n)
}

#[test]
fn c18_receipt_encoding() {
    let log = item_list(&[item_list(&[
        item_str(&[7; 20]),
        item_list(&[]),
        item_str(&[1, 2, 3]),
    ])]);
    let (got, _) = receipt(
        &[
            (Status::Success, 66_300, vec![0xc0]),
            (Status::Failure, 40_000, log.clone()),
            (Status::Success, 5, vec![0xc0]),
        ],
        1_234_567,
    );
    let want = independent_receipt(
        1_234_567,
        &SENDER,
        &[
            (1, 66_300, 0, vec![0xc0]),
            (0, 40_000, 0, log),
            (1, 5, 0, vec![0xc0]),
        ],
    );
    assert_eq!(got, want);
}

#[test]
fn c18_skipped_status_2() {
    let (got, _) = receipt(&[(Status::Skipped, 0, vec![0xc0])], 21_000);
    assert_eq!(
        got,
        independent_receipt(21_000, &SENDER, &[(2, 0, 0, vec![0xc0])])
    );
}

#[test]
fn c18_state_gas_zero_and_no_status_field() {
    let (got, _) = receipt(&[(Status::Success, 9, vec![0xc0])], 9);
    // [cumulative, payer, [frames]]: three items in the payload, and each frame's gas is a pair.
    assert_eq!(got[0], 0x06);
    assert_eq!(
        got,
        independent_receipt(9, &SENDER, &[(1, 9, 0, vec![0xc0])])
    );
}

#[test]
fn c18_cumulative_and_long_forms() {
    let logs = vec![0xf9, 0x01, 0x00]
        .into_iter()
        .chain(std::iter::repeat_n(0x80u8, 256))
        .collect::<Vec<u8>>();
    for cum in [0u64, 1, 0x7f, 0x80, 0xffff, u64::MAX] {
        let (got, _) = receipt(
            &[
                (Status::Success, 100, logs.clone()),
                (Status::Success, 0x80, vec![0xc0]),
            ],
            cum,
        );
        let want = independent_receipt(
            cum,
            &SENDER,
            &[(1, 100, 0, logs.clone()), (1, 0x80, 0, vec![0xc0])],
        );
        assert_eq!(got, want, "{cum}");
    }
}

#[test]
fn c18_buffer_too_small() {
    let fr = [FrameReceipt {
        status: Status::Success,
        gas_used_execution: 1,
        gas_used_state: 0,
        logs_rlp: &[0xc0],
    }];
    let need = receipt_len(1, &SENDER, &fr);
    let mut out = vec![0u8; need - 1];
    assert_eq!(
        encode_receipt(1, &SENDER, &fr, &mut out).err(),
        Some(Error::BufferTooSmall)
    );
}

#[test]
fn c18_unroll_receipts() {
    let log = vec![0xc1, 0x80];
    let mut fr = vec![
        FrameReceipt {
            status: Status::Success,
            gas_used_execution: 1,
            gas_used_state: 0,
            logs_rlp: &[0xc0],
        },
        FrameReceipt {
            status: Status::Success,
            gas_used_execution: 2,
            gas_used_state: 0,
            logs_rlp: &log,
        },
        FrameReceipt {
            status: Status::Failure,
            gas_used_execution: 3,
            gas_used_state: 0,
            logs_rlp: &log,
        },
    ];
    unroll_receipts(&mut fr, 1);
    assert_eq!(fr[0].logs_rlp, [0xc0]);
    for f in &fr[1..] {
        assert_eq!(f.logs_rlp, [0xc0]);
        assert_eq!(f.gas_used_state, 0);
    }
    assert_eq!(
        (fr[1].status, fr[1].gas_used_execution),
        (Status::Success, 2)
    );
    assert_eq!(
        (fr[2].status, fr[2].gas_used_execution),
        (Status::Failure, 3)
    );
}

/// `HASCLAIM` answers as a scan of the claims does, for a full set of proof frames in which many keys share their last byte and some claims are repeated: every claim
/// is found, and a claim that differs from one in a single byte of its verifier, key or message is not.
#[test]
fn hasclaim_agrees_with_a_scan_of_the_claims() {
    let sig = [9u8; 32];
    let mut datas: Vec<Vec<u8>> = Vec::new();
    for i in 0..MAX_FRAMES - 1 {
        let mut key = [0u8; 32];
        key[0] = (i / 4) as u8;
        key[31] = (i % 4) as u8;
        let mut msg = [0u8; 32];
        if i % 3 == 0 {
            msg[31] = (i % 5) as u8 + 1;
        }
        let mut d = key.to_vec();
        d.extend_from_slice(&msg);
        datas.push(d);
    }
    let repeat = datas[5].clone();
    datas[6] = repeat;
    let mut frames: Vec<Frame<'_>> = datas
        .iter()
        .enumerate()
        .map(|(i, d)| frame(Mode::Proof, 0, Some([(i % 2) as u8 + 1; 20]), 3_000, d))
        .collect();
    frames.push(frame(Mode::Verify, 3, None, 40_000, &[]));
    let tx = tx_of(&frames);
    let set = claim_set(&tx, &sig);
    let claims: Vec<Claim> = frames[..MAX_FRAMES - 1]
        .iter()
        .map(|f| {
            let (key, msg, _) = resolve_claim(f, &sig);
            let mut verifier = [0u8; 32];
            verifier[12..].copy_from_slice(&f.target.unwrap());
            Claim { verifier, key, msg }
        })
        .collect();
    let mut asked = claims.clone();
    for c in &claims {
        for at in [0usize, 11, 12, 31] {
            let (mut v, mut k, mut m) = (*c, *c, *c);
            v.verifier[at] ^= 1;
            k.key[at] ^= 1;
            m.msg[at] ^= 1;
            asked.extend([v, k, m]);
        }
    }
    for c in &asked {
        assert_eq!(set.has(&c.verifier, &c.key, &c.msg), claims.contains(c));
    }
    assert!(claims.iter().all(|c| set.has(&c.verifier, &c.key, &c.msg)));
    assert!(
        !claim_set(&tx_of(&[frame(Mode::Verify, 3, None, 40_000, &[])]), &sig)
            .has(&[0; 32], &[0; 32], &[0; 32])
    );
}
