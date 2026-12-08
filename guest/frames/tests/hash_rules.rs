// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! C19 and C20: what the signature hash covers and how the transaction hash binds the proofs,
//! checked against an independent RLP writer.
mod common;
use common::*;
use ostia_frames::*;

fn u(v: u64) -> U256 {
    U256::from_u64(v)
}

fn sig_of(tx: &FrameTx<'_>) -> Word {
    sig_hash(tx, keccak).unwrap()
}

/// The signature hash written from the EIP's text with the test's own RLP writer: the proof of
/// every proof frame replaced by `[claim, len(proof)]`.
fn independent_sig_hash(r: &Raw) -> Word {
    let mut r = r.clone();
    for f in r.frames.iter_mut() {
        if f.mode == item_int(3) {
            // The data item is `item_str(data)`: strip its header to get the data.
            let d = decode_str(&f.data);
            f.data = item_list(&[item_str(&d[..64]), item_int((d.len() - 64) as u64)]);
        }
    }
    keccak(&[&r.bytes()])
}

fn decode_str(item: &[u8]) -> Vec<u8> {
    let b = item[0];
    if b < 0x80 {
        vec![b]
    } else if b <= 0xb7 {
        item[1..].to_vec()
    } else {
        item[1 + (b - 0xb7) as usize..].to_vec()
    }
}

#[test]
fn c19_matches_an_independent_writer() {
    let r = Raw::good();
    let raw = r.bytes();
    let tx = decode(&raw).unwrap();
    assert_eq!(sig_of(&tx), independent_sig_hash(&r));
    // Two proof frames and a blob list.
    let mut r2 = Raw::good();
    r2.frames.insert(
        1,
        RawFrame::new(3, 0, Some(MLDSA87_VERIFIER), 112_700, &proof_data(7219)),
    );
    r2.blobs = item_list(&[item_str(&[1u8; 32])]);
    let raw2 = r2.bytes();
    assert_eq!(sig_of(&decode(&raw2).unwrap()), independent_sig_hash(&r2));
}

fn base_data() -> (Vec<u8>, Vec<u8>) {
    (proof_data(5261), vec![1, 2, 3, 4])
}

#[test]
fn c19_covers_each_field() {
    let (p, call) = base_data();
    let base = tx_of(&send_frames(&p, &call));
    let h0 = sig_of(&base);
    let mut seen = vec![h0];
    let mut check = |label: &str, tx: FrameTx<'_>| {
        let h = sig_of(&tx);
        assert!(!seen.contains(&h), "{label}: the hash did not change");
        seen.push(h);
    };
    let mut t = tx_of(&send_frames(&p, &call));
    t.chain_id = u(1);
    check("chain_id", t);
    let mut t = tx_of(&send_frames(&p, &call));
    t.nonce += 1;
    check("nonce", t);
    let mut t = tx_of(&send_frames(&p, &call));
    t.sender = [0x12; 20];
    check("sender", t);
    let mut t = tx_of(&send_frames(&p, &call));
    t.max_fee = u(2);
    check("max_fee", t);
    let mut t = tx_of(&send_frames(&p, &call));
    t.max_priority_fee_per_gas = u(2);
    check("tip", t);
    let blob = item_str(&[1u8; 32]);
    let mut t = tx_of(&send_frames(&p, &call));
    t.blob_raw = &blob;
    t.blob_count = 1;
    check("blob list", t);
    for fi in 0..3 {
        let mut f = send_frames(&p, &call);
        f[fi].mode = Mode::Default;
        // a proof frame as DEFAULT keeps its data, so the mode alone changes
        check(&format!("frame {fi} mode"), tx_of(&f));
        let mut f = send_frames(&p, &call);
        f[fi].flags ^= 4;
        check(&format!("frame {fi} flags"), tx_of(&f));
        let mut f = send_frames(&p, &call);
        f[fi].target = Some([0x99; 20]);
        check(&format!("frame {fi} target"), tx_of(&f));
        let mut f = send_frames(&p, &call);
        f[fi].exec_limit += 1;
        check(&format!("frame {fi} exec limit"), tx_of(&f));
        let mut f = send_frames(&p, &call);
        f[fi].state_limit = 1;
        check(&format!("frame {fi} state limit"), tx_of(&f));
        let mut f = send_frames(&p, &call);
        f[fi].value = u(1);
        check(&format!("frame {fi} value"), tx_of(&f));
    }
    // data: the call's, and the claim's key and msg
    let call2 = vec![1, 2, 3, 5];
    check("call data", tx_of(&send_frames(&p, &call2)));
    let mut p2 = p.clone();
    p2[0] ^= 1;
    check("claim key", tx_of(&send_frames(&p2, &call)));
    let mut p3 = p.clone();
    p3[40] ^= 1;
    check("claim msg", tx_of(&send_frames(&p3, &call)));
    // a frame added
    let mut f = send_frames(&p, &call).to_vec();
    f.push(frame(Mode::Sender, 0, Some(APP), 1, &[]));
    check("one frame more", tx_of(&f));
}

#[test]
fn c19_proof_bytes_not_covered() {
    let (p, call) = base_data();
    let h0 = sig_hash(&tx_of(&send_frames(&p, &call)), keccak).unwrap();
    let mut p2 = p.clone();
    p2[64] ^= 0xff;
    p2[5000] ^= 1;
    let h1 = sig_hash(&tx_of(&send_frames(&p2, &call)), keccak).unwrap();
    assert_eq!(h0, h1);
    // The transaction hash binds them.
    let t0 = tx_hash(&tx_of(&send_frames(&p, &call)), keccak).unwrap();
    let t1 = tx_hash(&tx_of(&send_frames(&p2, &call)), keccak).unwrap();
    assert_ne!(t0, t1);
}

#[test]
fn c19_proof_length_covered() {
    let (p, call) = base_data();
    let p2 = proof_data(5262);
    assert_ne!(
        sig_of(&tx_of(&send_frames(&p, &call))),
        sig_of(&tx_of(&send_frames(&p2, &call)))
    );
    let p3 = proof_data(5260);
    assert_ne!(
        sig_of(&tx_of(&send_frames(&p3, &call))),
        sig_of(&tx_of(&send_frames(&p2, &call)))
    );
}

#[test]
fn c20_matches_an_independent_writer() {
    let r = Raw::good();
    let raw = r.bytes();
    let tx = decode(&raw).unwrap();
    let sig = independent_sig_hash(&r);
    let proof = &decode_str(&r.frames[0].data)[64..].to_vec();
    let witness = keccak(&[&keccak(&[proof])]);
    let want = keccak(&[&[
        &[0x06u8][..],
        &item_list(&[item_str(&sig), item_str(&witness)]),
    ]
    .concat()]);
    assert_eq!(tx_hash(&tx, keccak).unwrap(), want);
}

#[test]
fn c20_no_proof_frames() {
    let tx = tx_of(&[
        frame(Mode::Verify, 3, None, 1, &[]),
        frame(Mode::Sender, 0, Some(APP), 1, &[]),
    ]);
    let sig = sig_of(&tx);
    let empty = keccak(&[]);
    let want = keccak(&[&[
        &[0x06u8][..],
        &item_list(&[item_str(&sig), item_str(&empty)]),
    ]
    .concat()]);
    assert_eq!(tx_hash(&tx, keccak).unwrap(), want);
    assert_eq!(tx_hash_from_digests(&sig, &[], keccak), want);
}

#[test]
fn c20_duplicate_proofs_count_twice() {
    let d = proof_data(10);
    let one = tx_of(&[
        frame(Mode::Proof, 0, Some(MLDSA65_VERIFIER), 1, &d),
        frame(Mode::Verify, 3, None, 1, &[]),
    ]);
    let two = tx_of(&[
        frame(Mode::Proof, 0, Some(MLDSA65_VERIFIER), 1, &d),
        frame(Mode::Proof, 0, Some(MLDSA65_VERIFIER), 1, &d),
        frame(Mode::Verify, 3, None, 1, &[]),
    ]);
    let dg = keccak(&[&d[64..]]);
    let sig2 = sig_of(&two);
    assert_eq!(
        tx_hash(&two, keccak).unwrap(),
        tx_hash_from_digests(&sig2, &[dg, dg], keccak)
    );
    assert_ne!(
        tx_hash(&two, keccak).unwrap(),
        tx_hash_from_digests(&sig2, &[dg], keccak)
    );
    let _ = one;
}

#[test]
fn c20_an_empty_proof_contributes_keccak_of_nothing() {
    let d = proof_data(0);
    let tx = tx_of(&[
        frame(Mode::Proof, 0, Some(MLDSA65_VERIFIER), 1, &d),
        frame(Mode::Verify, 3, None, 1, &[]),
    ]);
    let sig = sig_of(&tx);
    assert_eq!(
        tx_hash(&tx, keccak).unwrap(),
        tx_hash_from_digests(&sig, &[keccak(&[])], keccak)
    );
}

#[test]
fn c20_digests_only() {
    // A stripped transaction keeps its hash: the digests alone give the same one.
    let (p, call) = base_data();
    let tx = tx_of(&send_frames(&p, &call));
    let sig = sig_of(&tx);
    assert_eq!(
        tx_hash(&tx, keccak).unwrap(),
        tx_hash_from_digests(&sig, &[keccak(&[&p[64..]])], keccak)
    );
}

#[test]
fn the_hash_is_fed_pieces_not_one_buffer() {
    // The core hands the keccak at most MAX_PARTS pieces, even for 64 frames with data.
    use std::cell::Cell;
    thread_local!(static MAX: Cell<usize> = const { Cell::new(0) });
    fn spy(parts: &[&[u8]]) -> Word {
        MAX.with(|m| m.set(m.get().max(parts.len())));
        keccak(parts)
    }
    let datas: Vec<Vec<u8>> = (0..64).map(|i| vec![i as u8 + 1; 40]).collect();
    let mut frames: Vec<Frame<'_>> = Vec::new();
    frames.push(frame(Mode::Verify, 3, None, 1, &[]));
    for d in datas.iter().take(63) {
        frames.push(frame(Mode::Sender, 0, Some(APP), 1, d));
    }
    let tx = tx_of(&frames);
    let h = sig_hash(&tx, spy).unwrap();
    assert_eq!(h, sig_hash(&tx, keccak).unwrap());
    assert!(MAX.with(|m| m.get()) <= MAX_PARTS);
    assert!(MAX.with(|m| m.get()) > 60);
    let _ = tx_hash(&tx, spy).unwrap();
}
