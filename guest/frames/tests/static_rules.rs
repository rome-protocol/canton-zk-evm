// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! C5 to C15, C21 and C22: the static rules, the profile and the start checks.
mod common;
use common::*;
use ostia_frames::*;

fn chk(tx: &FrameTx<'_>) -> Result<Anchors, Error> {
    static_checks(tx, &rules())
}

/// proof frame, VERIFY, SENDER: valid.
fn ok_frames<'a>(proof: &'a [u8]) -> Vec<Frame<'a>> {
    send_frames(proof, &[1, 2, 3, 4]).to_vec()
}

#[test]
fn a_valid_send_passes() {
    let p = proof_data(5261);
    let tx = tx_of(&ok_frames(&p));
    let a = chk(&tx).unwrap();
    assert_eq!(a.max_gas, a.execution_reservation);
    assert!(a.max_gas >= a.standard_gas_limit && a.max_gas >= a.calldata_floor);
}

#[test]
fn c5_nonce_max() {
    let p = proof_data(5261);
    let mut tx = tx_of(&ok_frames(&p));
    tx.nonce = u64::MAX;
    assert_eq!(chk(&tx).err(), Some(Error::NonceTooHigh));
}

#[test]
fn c5_nonce_max_minus_1() {
    let p = proof_data(5261);
    let mut tx = tx_of(&ok_frames(&p));
    tx.nonce = u64::MAX - 1;
    assert!(chk(&tx).is_ok());
}

#[test]
fn c5_frame_counts() {
    let mut tx = tx_of(&[]);
    assert_eq!(chk(&tx).err(), Some(Error::FrameCount));
    tx.n_frames = 65;
    assert_eq!(chk(&tx).err(), Some(Error::FrameCount));
    let call = frame(Mode::Sender, 0, Some(APP), 1, &[]);
    let v = frame(Mode::Verify, 3, None, 1, &[]);
    let mut frames = vec![v];
    frames.extend((0..63).map(|_| call));
    let tx = tx_of(&frames);
    assert_eq!(tx.n_frames, 64);
    assert!(chk(&tx).is_ok());
}

#[test]
fn c6_nonce_keys_nonempty() {
    let p = proof_data(5261);
    let mut tx = tx_of(&ok_frames(&p));
    tx.nonce_keys_len = 1;
    assert_eq!(chk(&tx).err(), Some(Error::NonceKeysNotEmpty));
}

#[test]
fn c7_blob_hashes() {
    let p = proof_data(5261);
    let bad_version = item_str(&[0x02; 32]);
    let bad_len = item_str(&[0x01; 31]);
    let good = item_str(&[&[0x01u8][..], &[7u8; 31]].concat());
    for (raw, want) in [
        (&bad_version, Error::BadBlobHash),
        (&bad_len, Error::BadBlobHash),
        (&good, Error::BlobsNotEmpty),
    ] {
        let mut tx = tx_of(&ok_frames(&p));
        tx.blob_raw = raw;
        tx.blob_count = 1;
        assert_eq!(chk(&tx).err(), Some(want));
    }
}

#[test]
fn c8_value_only_in_sender_frames() {
    let p = proof_data(5261);
    for mode in [Mode::Default, Mode::Verify, Mode::Proof] {
        let mut frames = ok_frames(&p);
        let mut f = if mode == Mode::Proof {
            frames[0]
        } else {
            frame(mode, 0, None, 1000, &[])
        };
        f.value = U256::from_u64(1);
        if mode == Mode::Proof {
            frames[0] = f;
        } else {
            frames.insert(1, f);
        }
        let tx = tx_of(&frames);
        assert_eq!(chk(&tx).err(), Some(Error::ValueOnNonSender), "{mode:?}");
    }
    let mut frames = ok_frames(&p);
    frames[2].value = U256::from_u64(1);
    assert!(chk(&tx_of(&frames)).is_ok());
}

#[test]
fn c8_gas_sum_2_64() {
    let call = frame(Mode::Sender, 0, Some(APP), u64::MAX, &[]);
    let v = frame(Mode::Verify, 3, None, 1, &[]);
    assert_eq!(
        chk(&tx_of(&[v, call])).err(),
        Some(Error::TotalFrameGasOverflow)
    );
    let v = frame(Mode::Verify, 3, None, 0, &[]);
    // 2^64 - 1 in all passes this rule and meets the cap.
    assert_eq!(chk(&tx_of(&[v, call])).err(), Some(Error::GasCapExceeded));
}

#[test]
fn c8_gas_sum_2_64_minus_1_is_a_cap_error_not_an_overflow() {
    let call = frame(Mode::Sender, 0, Some(APP), u64::MAX - 1, &[]);
    let v = frame(Mode::Verify, 3, None, 1, &[]);
    assert_eq!(chk(&tx_of(&[v, call])).err(), Some(Error::GasCapExceeded));
}

#[test]
fn c9_proof_not_leading() {
    let p = proof_data(5261);
    let pf = frame(Mode::Proof, 0, Some(MLDSA65_VERIFIER), 66_300, &p);
    let v = frame(Mode::Verify, 3, None, 40_000, &[]);
    let s = frame(Mode::Sender, 0, Some(APP), 1000, &[]);
    assert_eq!(chk(&tx_of(&[v, pf])).err(), Some(Error::ProofNotLeading));
    assert_eq!(
        chk(&tx_of(&[pf, v, s, pf])).err(),
        Some(Error::ProofNotLeading)
    );
    assert!(chk(&tx_of(&[pf, pf, v, s])).is_ok());
}

#[test]
fn c9_proof_data_lengths_and_key() {
    let v = frame(Mode::Verify, 3, None, 40_000, &[]);
    let mut d = proof_data(0);
    d.truncate(63);
    let pf = frame(Mode::Proof, 0, Some(MLDSA65_VERIFIER), 66_300, &d);
    assert_eq!(chk(&tx_of(&[pf, v])).err(), Some(Error::ProofDataShort));
    let d = proof_data(0);
    assert_eq!(d.len(), 64);
    let pf = frame(Mode::Proof, 0, Some(MLDSA65_VERIFIER), 66_300, &d);
    assert!(chk(&tx_of(&[pf, v])).is_ok());
    let mut z = d.clone();
    z[0] = 0;
    let pf = frame(Mode::Proof, 0, Some(MLDSA65_VERIFIER), 66_300, &z);
    assert_eq!(chk(&tx_of(&[pf, v])).err(), Some(Error::ProofKeyZero));
}

#[test]
fn c9_proof_flags_and_state() {
    let v = frame(Mode::Verify, 3, None, 40_000, &[]);
    let d = proof_data(0);
    for flags in [1u8, 2, 4, 8] {
        let pf = frame(Mode::Proof, flags, Some(MLDSA65_VERIFIER), 66_300, &d);
        assert_eq!(chk(&tx_of(&[pf, v])).err(), Some(Error::ProofFlags));
    }
    let mut pf = frame(Mode::Proof, 0, Some(MLDSA65_VERIFIER), 66_300, &d);
    pf.state_limit = 1;
    assert_eq!(chk(&tx_of(&[pf, v])).err(), Some(Error::ProofStateGas));
}

#[test]
fn c9_nonproof_flag_bit3() {
    let p = proof_data(5261);
    let mut frames = ok_frames(&p);
    frames[2].flags = 8;
    assert_eq!(chk(&tx_of(&frames)).err(), Some(Error::FlagsReserved));
}

#[test]
fn c10_execution_scope_targets_the_sender() {
    let v = |flags, target| frame(Mode::Verify, flags, target, 40_000, &[]);
    for flags in [2u8, 3] {
        assert_eq!(
            chk(&tx_of(&[v(flags, Some(APP))])).err(),
            Some(Error::ApproveExecutionTarget)
        );
        assert!(chk(&tx_of(&[v(flags, None)])).is_ok());
        assert!(chk(&tx_of(&[v(flags, Some(SENDER))])).is_ok());
    }
    // Payment alone may name another account: a sponsor.
    assert!(chk(&tx_of(&[v(1, Some(APP))])).is_ok());
}

#[test]
fn c11_atomic_batches() {
    let v = frame(Mode::Verify, 3, None, 40_000, &[]);
    let s = |flags| frame(Mode::Sender, flags, Some(APP), 1000, &[]);
    assert_eq!(chk(&tx_of(&[v, s(4)])).err(), Some(Error::AtomicLast));
    assert_eq!(
        chk(&tx_of(&[s(4), v])).err(),
        Some(Error::AtomicBeforeVerify)
    );
    let vb = frame(Mode::Verify, 4, None, 40_000, &[]);
    assert_eq!(chk(&tx_of(&[vb, s(0)])).err(), Some(Error::AtomicOnVerify));
    assert!(chk(&tx_of(&[v, s(4), s(0)])).is_ok());
    // A scope in a flagged frame, and on the frame that ends the batch.
    assert_eq!(
        chk(&tx_of(&[v, s(5), s(0)])).err(),
        Some(Error::ApproveScopeInBatch)
    );
    assert_eq!(
        chk(&tx_of(&[v, s(4), s(1)])).err(),
        Some(Error::ApproveScopeInBatch)
    );
    // After the batch a scope is fine again: here a second VERIFY.
    assert!(chk(&tx_of(&[
        v,
        s(4),
        s(0),
        frame(Mode::Verify, 1, Some(APP), 1000, &[])
    ]))
    .is_ok());
}

#[test]
fn c12_cap() {
    let v = frame(Mode::Verify, 3, None, 0, &[]);
    let call = |exec| frame(Mode::Sender, 0, Some(APP), exec, &[]);
    let base = chk(&tx_of(&[v, call(0)])).unwrap().intrinsic;
    let exact = TX_MAX_GAS_LIMIT - base;
    assert!(chk(&tx_of(&[v, call(exact)])).is_ok());
    assert_eq!(
        chk(&tx_of(&[v, call(exact + 1)])).err(),
        Some(Error::GasCapExceeded)
    );
    // The data floor alone over the cap.
    let big = vec![1u8; 500_000];
    let f = frame(Mode::Sender, 0, Some(APP), 0, &big);
    assert_eq!(chk(&tx_of(&[v, f])).err(), Some(Error::GasCapExceeded));
    let tx = tx_of(&[v, f]);
    let a = anchors(&tx, &rules()).unwrap();
    assert!(a.calldata_floor > TX_MAX_GAS_LIMIT);
}

#[test]
fn c12_sum_near_2_64() {
    let v = frame(Mode::Verify, 3, None, 0, &[]);
    let call = frame(Mode::Sender, 0, Some(APP), u64::MAX - 1000, &[]);
    let tx = tx_of(&[v, call]);
    assert_eq!(chk(&tx).err(), Some(Error::GasCapExceeded));
    // Without the checks the sum does not fit in 64 bits: an error, never a wrap.
    assert_eq!(anchors(&tx, &rules()).err(), Some(Error::Overflow));
}

#[test]
fn c13_state_limit_1_in_each_mode() {
    for mode in [Mode::Default, Mode::Verify, Mode::Sender] {
        let p = proof_data(5261);
        let mut frames = ok_frames(&p);
        let mut f = frame(
            mode,
            0,
            if mode == Mode::Verify {
                None
            } else {
                Some(APP)
            },
            1000,
            &[],
        );
        f.state_limit = 1;
        frames.insert(2, f);
        assert_eq!(
            chk(&tx_of(&frames)).err(),
            Some(Error::StateLimitNotZero),
            "{mode:?}"
        );
    }
    let d = proof_data(0);
    let v = frame(Mode::Verify, 3, None, 1, &[]);
    let mut pf = frame(Mode::Proof, 0, Some(MLDSA65_VERIFIER), 66_300, &d);
    pf.state_limit = 1;
    assert_eq!(chk(&tx_of(&[pf, v])).err(), Some(Error::ProofStateGas));
}

#[test]
fn c14_expiry_frames() {
    static EIGHT: [u8; 8] = [0u8; 8];
    let eight = &EIGHT;
    let ex =
        |flags, data: &'static [u8]| frame(Mode::Verify, flags, Some(EXPIRY_VERIFIER), 1000, data);
    let v = frame(Mode::Verify, 3, None, 40_000, &[]);
    assert!(chk(&tx_of(&[ex(0, eight), v])).is_ok());
    assert_eq!(
        chk(&tx_of(&[ex(1, eight), v])).err(),
        Some(Error::ExpiryFlags)
    );
    assert_eq!(
        chk(&tx_of(&[ex(0, &eight[..7]), v])).err(),
        Some(Error::ExpiryDataLength)
    );
    assert_eq!(
        chk(&tx_of(&[ex(0, &[0u8; 9]), v])).err(),
        Some(Error::ExpiryDataLength)
    );
    assert_eq!(
        chk(&tx_of(&[ex(0, eight), ex(0, eight), v])).err(),
        Some(Error::ExpiryMultiple)
    );
    let mut s = ex(0, eight);
    s.state_limit = 1;
    assert_eq!(chk(&tx_of(&[s, v])).err(), Some(Error::ExpiryState));
}

#[test]
fn c14_expiry_value_is_stopped_by_the_value_rule_first() {
    let mut e = frame(Mode::Verify, 0, Some(EXPIRY_VERIFIER), 1000, &[0u8; 8]);
    e.value = U256::from_u64(1);
    let v = frame(Mode::Verify, 3, None, 40_000, &[]);
    assert_eq!(chk(&tx_of(&[e, v])).err(), Some(Error::ValueOnNonSender));
}

#[test]
fn c14_null_target_is_not_expiry() {
    let mut tx = tx_of(&[frame(Mode::Verify, 3, None, 40_000, &[1, 2, 3])]);
    tx.sender = EXPIRY_VERIFIER;
    assert!(chk(&tx).is_ok());
}

#[test]
fn c14_sender_frame_to_expiry_address_ok() {
    let v = frame(Mode::Verify, 3, None, 40_000, &[]);
    let s = frame(Mode::Sender, 0, Some(EXPIRY_VERIFIER), 1000, &[1, 2, 3]);
    assert!(chk(&tx_of(&[v, s])).is_ok());
}

#[test]
fn c15_claim_resolution() {
    let sig = [9u8; 32];
    let mut d = vec![0u8; 64 + 3];
    d[0] = 7;
    d[64..].copy_from_slice(&[1, 2, 3]);
    let f = frame(Mode::Proof, 0, Some(MLDSA65_VERIFIER), 1, &d);
    let (key, msg, proof) = resolve_claim(&f, &sig);
    assert_eq!(key[0], 7);
    assert_eq!(msg, sig, "a zero msg stands for the signature hash");
    assert_eq!(proof, [1, 2, 3]);
    // An explicit msg is kept.
    d[32] = 5;
    let f = frame(Mode::Proof, 0, Some(MLDSA65_VERIFIER), 1, &d);
    let (_, msg, _) = resolve_claim(&f, &sig);
    assert_eq!(msg[0], 5);
    assert_eq!(msg[1..], [0u8; 31]);
    // An empty proof.
    let f = frame(Mode::Proof, 0, Some(MLDSA65_VERIFIER), 1, &d[..64]);
    assert!(resolve_claim(&f, &sig).2.is_empty());
}

#[test]
fn c21_start_checks() {
    let p = proof_data(5261);
    let tx = tx_of(&ok_frames(&p));
    assert_eq!(check_start(&tx, CHAIN_ID, 5), Ok(()));
    assert_eq!(check_start(&tx, CHAIN_ID + 1, 5), Err(Error::WrongChainId));
    assert_eq!(check_start(&tx, CHAIN_ID, 6), Err(Error::WrongNonce));
    assert_eq!(check_start(&tx, CHAIN_ID, 4), Err(Error::WrongNonce));
    let mut wide = tx_of(&ok_frames(&p));
    wide.chain_id = U256([CHAIN_ID, 1, 0, 0]);
    assert_eq!(check_start(&wide, CHAIN_ID, 5), Err(Error::WrongChainId));
}

#[test]
fn c21_deploy_nonce_0() {
    // An account created by its own transaction is signed at nonce 0: the sender does not exist yet.
    let p = proof_data(5261);
    let mut tx = tx_of(&ok_frames(&p));
    tx.nonce = 0;
    assert_eq!(check_start(&tx, CHAIN_ID, 0), Ok(()));
    assert_eq!(check_start(&tx, CHAIN_ID, 1), Err(Error::WrongNonce));
}

#[test]
fn c22_null_target_resolves_to_the_sender_in_every_mode() {
    let frames = [
        frame(Mode::Default, 0, None, 1, &[]),
        frame(Mode::Verify, 0, None, 1, &[]),
        frame(Mode::Sender, 0, None, 1, &[]),
        frame(Mode::Proof, 0, None, 1, &[]),
        frame(Mode::Sender, 0, Some(APP), 1, &[]),
    ];
    let tx = tx_of(&frames);
    for i in 0..4 {
        assert_eq!(tx.resolved_target(i), SENDER);
    }
    assert_eq!(tx.resolved_target(4), APP);
}
