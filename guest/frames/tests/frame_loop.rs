// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! C24 (the frame loop's validity rules), AR6 and AR10 (the core's part): the approval context,
//! atomic batches, the skip set, statuses and usage.
mod common;
use common::*;
use ostia_frames::*;

const OK: FrameResult = FrameResult::Success;
const BAD: FrameResult = FrameResult::Failure;

fn grant_all() -> Approval {
    Approval {
        sender_approved: true,
        payer: Some(SENDER),
    }
}

/// What the adapter does: for each frame `begin_frame`, then the reported result. A VERIFY frame
/// listed in `approves` commits `grant_all` before it ends.
struct Run {
    lp: FrameLoop,
    begins: Vec<Begin>,
    ends: Vec<End>,
}

#[allow(clippy::needless_range_loop)]
fn run(tx: &FrameTx<'_>, results: &[(FrameResult, u64)], approves: &[usize]) -> Result<Run, Error> {
    let mut lp = FrameLoop::new();
    let mut begins = vec![];
    let mut ends = vec![];
    for i in 0..tx.n_frames {
        let b = lp.begin_frame(tx, i)?;
        begins.push(b);
        if b == Begin::Skip {
            continue;
        }
        if approves.contains(&i) {
            lp.set_approval(grant_all());
        }
        let (r, g) = results[i];
        ends.push(lp.end_frame(tx, i, r, g)?);
    }
    Ok(Run { lp, begins, ends })
}

fn proof_frame<'a>(d: &'a [u8]) -> Frame<'a> {
    frame(Mode::Proof, 0, Some(MLDSA65_VERIFIER), 66_300, d)
}

#[test]
fn a_normal_send() {
    let d = proof_data(5261);
    let tx = tx_of(&send_frames(&d, &[1]));
    let r = run(&tx, &[(OK, 0), (OK, 30_000), (OK, 70_000)], &[1]).unwrap();
    assert_eq!(r.lp.finish(), Ok(SENDER));
    assert_eq!(r.begins, vec![Begin::Run { open_batch: false }; 3]);
    assert_eq!(r.ends, vec![End::Continue; 3]);
    let used = r.lp.used();
    assert_eq!(used.len(), 3);
    assert_eq!(
        used[0],
        FrameUsed {
            status: Status::Success,
            gas_used: 66_300
        },
        "a proof frame: its whole limit"
    );
    assert_eq!(used[1].gas_used, 30_000);
    assert_eq!(r.lp.status(2), Some(Status::Success));
    assert_eq!(r.lp.gas_used(2), Some(70_000));
}

#[test]
fn c24_sender_first_no_approval() {
    let tx = tx_of(&[frame(Mode::Sender, 0, Some(APP), 1000, &[])]);
    assert_eq!(
        run(&tx, &[(OK, 0)], &[]).err(),
        Some(Error::SenderBeforeApproval)
    );
    let d = proof_data(0);
    let tx = tx_of(&[
        proof_frame(&d),
        frame(Mode::Sender, 0, Some(APP), 1000, &[]),
    ]);
    assert_eq!(
        run(&tx, &[(OK, 0), (OK, 0)], &[]).err(),
        Some(Error::SenderBeforeApproval)
    );
}

#[test]
fn c24_skipped_sender_before_approval_valid() {
    // [proof, DEFAULT with the batch flag that reverts, SENDER, VERIFY 0x3]: the SENDER frame
    // ends the batch that the failed frame unrolled, is skipped, and is never tested.
    let d = proof_data(0);
    let tx = tx_of(&[
        proof_frame(&d),
        frame(Mode::Default, 4, Some(APP), 5000, &[]),
        frame(Mode::Sender, 0, Some(APP), 5000, &[]),
        frame(Mode::Verify, 3, None, 40_000, &[]),
    ]);
    assert!(static_checks(&tx, &rules()).is_ok());
    let r = run(&tx, &[(OK, 0), (BAD, 5000), (OK, 0), (OK, 100)], &[3]).unwrap();
    assert_eq!(r.begins[2], Begin::Skip);
    assert_eq!(r.ends[1], End::Unroll { first_frame: 1 });
    let st: Vec<_> = (0..4).map(|i| r.lp.status(i).unwrap()).collect();
    assert_eq!(
        st,
        [
            Status::Success,
            Status::Failure,
            Status::Skipped,
            Status::Success
        ]
    );
    assert_eq!(r.lp.used()[2].gas_used, 0);
    assert_eq!(r.lp.finish(), Ok(SENDER));
}

#[test]
fn c24_sender_before_approval_default_succeeds_invalid() {
    let d = proof_data(0);
    let tx = tx_of(&[
        proof_frame(&d),
        frame(Mode::Default, 4, Some(APP), 5000, &[]),
        frame(Mode::Sender, 0, Some(APP), 5000, &[]),
        frame(Mode::Verify, 3, None, 40_000, &[]),
    ]);
    assert_eq!(
        run(&tx, &[(OK, 0), (OK, 5000), (OK, 0), (OK, 100)], &[3]).err(),
        Some(Error::SenderBeforeApproval)
    );
}

#[test]
fn c24_verify_halt_invalid() {
    let tx = tx_of(&[frame(Mode::Verify, 3, None, 40_000, &[])]);
    assert_eq!(
        run(&tx, &[(BAD, 40_000)], &[]).err(),
        Some(Error::VerifyFailed)
    );
}

#[test]
fn c24_verify_revert_after_approve_unrolled() {
    let tx = tx_of(&[frame(Mode::Verify, 3, None, 40_000, &[])]);
    let mut lp = FrameLoop::new();
    lp.begin_frame(&tx, 0).unwrap();
    lp.set_approval(grant_all());
    assert_eq!(lp.end_frame(&tx, 0, BAD, 40_000), Err(Error::VerifyFailed));
    assert_eq!(lp.approval(), Approval::default());
    assert_eq!(lp.finish(), Err(Error::NoPayer));
}

#[test]
fn c24_claim_fails() {
    let d = proof_data(0);
    let tx = tx_of(&[proof_frame(&d), frame(Mode::Verify, 3, None, 1, &[])]);
    assert_eq!(
        run(&tx, &[(BAD, 0), (OK, 0)], &[1]).err(),
        Some(Error::ClaimFailed)
    );
}

#[test]
fn c24_no_payer() {
    // A VERIFY frame that approves execution only: no payer at the end.
    let tx = tx_of(&[frame(Mode::Verify, 2, None, 1, &[])]);
    let mut lp = FrameLoop::new();
    lp.begin_frame(&tx, 0).unwrap();
    lp.set_approval(Approval {
        sender_approved: true,
        payer: None,
    });
    lp.end_frame(&tx, 0, OK, 1).unwrap();
    assert_eq!(lp.finish(), Err(Error::NoPayer));
}

#[test]
fn c24_no_payer_after_batch_skip() {
    // The frame that would pay is skipped by a failed batch (a shape the static rules refuse,
    // so the loop is driven on its own): no payer.
    let tx = tx_of(&[
        frame(Mode::Default, 4, Some(APP), 5000, &[]),
        frame(Mode::Verify, 3, None, 40_000, &[]),
    ]);
    let r = run(&tx, &[(BAD, 5000), (OK, 0)], &[1]).unwrap();
    assert_eq!(r.begins[1], Begin::Skip);
    assert_eq!(r.lp.finish(), Err(Error::NoPayer));
}

fn batch_tx() -> FrameTx<'static> {
    // [VERIFY, a(flag), b, c(flag), d, e]
    tx_of(&[
        frame(Mode::Verify, 3, None, 40_000, &[]),
        frame(Mode::Sender, 4, Some(APP), 1000, &[]),
        frame(Mode::Sender, 0, Some(APP), 1000, &[]),
        frame(Mode::Sender, 4, Some(APP), 1000, &[]),
        frame(Mode::Sender, 0, Some(APP), 1000, &[]),
        frame(Mode::Sender, 0, Some(APP), 1000, &[]),
    ])
}

#[test]
fn ar10_batch_maximal_run() {
    let tx = batch_tx();
    assert!(static_checks(&tx, &rules()).is_ok());
    // Two batches in a row: b fails (it ends the first), then d fails (it ends the second).
    let r = run(
        &tx,
        &[
            (OK, 1),
            (OK, 100),
            (BAD, 1000),
            (OK, 200),
            (BAD, 1000),
            (OK, 300),
        ],
        &[0],
    )
    .unwrap();
    assert_eq!(
        r.begins,
        [
            Begin::Run { open_batch: false },
            Begin::Run { open_batch: true },
            Begin::Run { open_batch: false },
            Begin::Run { open_batch: true },
            Begin::Run { open_batch: false },
            Begin::Run { open_batch: false },
        ]
    );
    assert_eq!(r.ends[2], End::Unroll { first_frame: 1 });
    assert_eq!(r.ends[4], End::Unroll { first_frame: 3 });
    assert_eq!(r.ends[5], End::Continue);
}

#[test]
fn ar10_skipped_status_2() {
    // a(flag) fails: b (the terminator) is skipped; c opens the next batch.
    let tx = batch_tx();
    let r = run(
        &tx,
        &[(OK, 1), (BAD, 700), (OK, 0), (OK, 200), (OK, 300), (OK, 1)],
        &[0],
    )
    .unwrap();
    assert_eq!(r.ends[1], End::Unroll { first_frame: 1 });
    assert_eq!(r.begins[2], Begin::Skip);
    assert_eq!(r.lp.status(2), Some(Status::Skipped));
    assert_eq!(r.begins[3], Begin::Run { open_batch: true });
    // The skipped frame's limit counts as unused.
    assert_eq!(
        r.lp.used()[2],
        FrameUsed {
            status: Status::Skipped,
            gas_used: 0
        }
    );
}

#[test]
fn ar10_skip_runs_through_the_whole_batch() {
    // a(flag), b(flag), c: a fails, b and c are skipped.
    let tx = tx_of(&[
        frame(Mode::Verify, 3, None, 40_000, &[]),
        frame(Mode::Sender, 4, Some(APP), 1000, &[]),
        frame(Mode::Sender, 4, Some(APP), 1000, &[]),
        frame(Mode::Sender, 0, Some(APP), 1000, &[]),
        frame(Mode::Sender, 0, Some(APP), 1000, &[]),
    ]);
    let r = run(
        &tx,
        &[(OK, 1), (BAD, 1000), (OK, 0), (OK, 0), (OK, 50)],
        &[0],
    )
    .unwrap();
    assert_eq!(r.begins[2], Begin::Skip);
    assert_eq!(r.begins[3], Begin::Skip);
    assert_eq!(r.begins[4], Begin::Run { open_batch: false });
    assert_eq!(
        r.ends,
        [End::Continue, End::Unroll { first_frame: 1 }, End::Continue]
    );
}

#[test]
fn ar10_terminal_frame_fails() {
    // The frame that ends a batch fails: the batch is unrolled, nothing is skipped.
    let tx = tx_of(&[
        frame(Mode::Verify, 3, None, 40_000, &[]),
        frame(Mode::Sender, 4, Some(APP), 1000, &[]),
        frame(Mode::Sender, 0, Some(APP), 1000, &[]),
        frame(Mode::Sender, 0, Some(APP), 1000, &[]),
    ]);
    let r = run(&tx, &[(OK, 1), (OK, 800), (BAD, 1000), (OK, 7)], &[0]).unwrap();
    assert_eq!(r.ends[2], End::Unroll { first_frame: 1 });
    assert_eq!(r.begins[3], Begin::Run { open_batch: false });
    assert_eq!(
        r.lp.status(1),
        Some(Status::Success),
        "the executed frame keeps its status"
    );
    assert_eq!(r.lp.gas_used(1), Some(800), "and its gas");
    assert_eq!(r.lp.status(2), Some(Status::Failure));
}

#[test]
fn ar10_failure_outside_batch() {
    let tx = tx_of(&[
        frame(Mode::Verify, 3, None, 40_000, &[]),
        frame(Mode::Sender, 0, Some(APP), 1000, &[]),
        frame(Mode::Sender, 0, Some(APP), 1000, &[]),
    ]);
    let r = run(&tx, &[(OK, 1), (BAD, 1000), (OK, 5)], &[0]).unwrap();
    assert_eq!(r.ends[1], End::Continue);
    assert_eq!(r.begins[2], Begin::Run { open_batch: false });
}

#[test]
fn ar6_a_failed_frame_takes_its_approval_with_it() {
    let tx = tx_of(&[
        frame(Mode::Verify, 3, None, 40_000, &[]),
        frame(Mode::Sender, 0, Some(APP), 1000, &[]),
    ]);
    let mut lp = FrameLoop::new();
    lp.begin_frame(&tx, 0).unwrap();
    lp.set_approval(Approval {
        sender_approved: true,
        payer: None,
    });
    lp.end_frame(&tx, 0, OK, 1).unwrap();
    // A SENDER frame grants a payer inside a nested call that then reverts, and the frame fails.
    lp.begin_frame(&tx, 1).unwrap();
    lp.set_approval(grant_all());
    lp.end_frame(&tx, 1, BAD, 1000).unwrap();
    assert_eq!(
        lp.approval(),
        Approval {
            sender_approved: true,
            payer: None
        }
    );
}

#[test]
fn ar6_the_adapter_restores_a_journaled_value() {
    let mut lp = FrameLoop::new();
    let before = lp.approval();
    lp.set_approval(grant_all());
    lp.set_approval(before);
    assert_eq!(lp.approval(), Approval::default());
}

#[test]
fn status_is_none_for_the_current_or_a_later_frame() {
    let tx = tx_of(&[
        frame(Mode::Verify, 3, None, 40_000, &[]),
        frame(Mode::Sender, 0, Some(APP), 1000, &[]),
    ]);
    let mut lp = FrameLoop::new();
    assert_eq!(lp.status(0), None);
    lp.begin_frame(&tx, 0).unwrap();
    assert_eq!(lp.status(0), None);
    lp.end_frame(&tx, 0, OK, 5).unwrap();
    assert_eq!(lp.status(0), Some(Status::Success));
    assert_eq!(lp.status(1), None);
    assert_eq!(lp.gas_used(1), None);
}

#[test]
fn frames_are_taken_in_order() {
    let tx = tx_of(&[
        frame(Mode::Verify, 3, None, 1, &[]),
        frame(Mode::Verify, 3, None, 1, &[]),
    ]);
    let mut lp = FrameLoop::new();
    assert_eq!(lp.begin_frame(&tx, 1).err(), Some(Error::FrameCount));
    lp.begin_frame(&tx, 0).unwrap();
    assert_eq!(lp.end_frame(&tx, 1, OK, 0).err(), Some(Error::FrameCount));
    assert_eq!(lp.begin_frame(&tx, 5).err(), Some(Error::FrameCount));
}

#[test]
fn halted_frame_records_whole_limit_as_given() {
    let tx = tx_of(&[
        frame(Mode::Verify, 3, None, 40_000, &[]),
        frame(Mode::Sender, 0, Some(APP), 1000, &[]),
    ]);
    let r = run(&tx, &[(OK, 1), (BAD, 1000)], &[0]).unwrap();
    assert_eq!(r.lp.gas_used(1), Some(1000));
}
