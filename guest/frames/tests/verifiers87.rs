// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! C16: the ML-DSA-87 protocol verifier at 0x7714, with real signatures. A proof frame is
//! evaluated by `eval_proof_frame`; `verify_claim` is the same check on `key || msg || proof`.
mod common;
use common::*;
use libcrux_ml_dsa::ml_dsa_87;
use ostia_frames::*;
use serde_json::Value;

/// The length of a proof of this row: its key and its signature.
const PROOF_LEN_87: usize = VERIFIERS[1].scheme.key_len + VERIFIERS[1].scheme.sig_len;

struct Signer {
    pk: Vec<u8>,
    sk: ml_dsa_87::MLDSA87SigningKey,
}

fn signer(seed: u8) -> Signer {
    let kp = ml_dsa_87::generate_key_pair([seed; 32]);
    Signer {
        pk: kp.verification_key.as_ref().to_vec(),
        sk: kp.signing_key,
    }
}

impl Signer {
    fn sign(&self, msg: &[u8]) -> Vec<u8> {
        ml_dsa_87::sign(&self.sk, msg, b"", [7u8; 32])
            .unwrap()
            .as_ref()
            .to_vec()
    }
    fn key_hash(&self) -> Word {
        keccak(&[&self.pk])
    }
}

/// A proof frame's data: `key || msg || pk || sig` over `msg` (zero stands for the signature hash).
fn data_for(s: &Signer, explicit_msg: Option<Word>, signed: &[u8]) -> Vec<u8> {
    let mut d = s.key_hash().to_vec();
    d.extend_from_slice(&explicit_msg.unwrap_or([0; 32]));
    d.extend_from_slice(&s.pk);
    d.extend_from_slice(&s.sign(signed));
    d
}

fn tx_with<'a>(proof_frame: Frame<'a>) -> FrameTx<'a> {
    tx_of(&[proof_frame, frame(Mode::Verify, 3, None, 40_000, &[])])
}

fn pf(target: Address, limit: u64, data: &[u8]) -> Frame<'_> {
    frame(Mode::Proof, 0, Some(target), limit, data)
}

/// The transaction whose signature hash the signer signs: placeholder proof bytes of the right
/// length (the hash does not cover them), then the real ones.
fn signed(s: &Signer, target: Address, limit: u64) -> (Vec<u8>, Word) {
    let mut d = s.key_hash().to_vec();
    d.extend_from_slice(&[0; 32]);
    d.extend_from_slice(&vec![0u8; PROOF_LEN_87]);
    let sig = sig_hash(&tx_with(pf(target, limit, &d)), keccak).unwrap();
    (data_for(s, None, &sig), sig)
}

fn eval(tx: &FrameTx<'_>) -> ProofEval {
    let sig = sig_hash(tx, keccak).unwrap();
    eval_proof_frame(&rules(), tx, 0, &sig, keccak)
}

#[test]
fn c16_87_valid() {
    let s = signer(1);
    let (d, _) = signed(&s, MLDSA87_VERIFIER, 112_700);
    assert_eq!(d.len(), 64 + PROOF_LEN_87);
    assert_eq!(
        eval(&tx_with(pf(MLDSA87_VERIFIER, 112_700, &d))),
        ProofEval::Holds
    );
}

#[test]
fn c16_87_gas_exact_and_one_short() {
    // The entry access (100) and the verifier's gas (112,600) come out of the frame's limit.
    let s = signer(1);
    let (d, _) = signed(&s, MLDSA87_VERIFIER, 112_700);
    assert_eq!(
        eval(&tx_with(pf(MLDSA87_VERIFIER, 112_700, &d))),
        ProofEval::Holds
    );
    // The limit is in the hash, so sign again for each limit.
    for limit in [112_699u64, 112_600, 100, 99, 0] {
        let (d, _) = signed(&s, MLDSA87_VERIFIER, limit);
        assert_eq!(
            eval(&tx_with(pf(MLDSA87_VERIFIER, limit, &d))),
            ProofEval::Fails,
            "{limit}"
        );
    }
    let (d, _) = signed(&s, MLDSA87_VERIFIER, 1_000_000);
    assert_eq!(
        eval(&tx_with(pf(MLDSA87_VERIFIER, 1_000_000, &d))),
        ProofEval::Holds
    );
}

#[test]
fn c16_87_verify_claim_gas_after_access() {
    let s = signer(2);
    let (d, sig) = signed(&s, MLDSA87_VERIFIER, 112_700);
    let mut input = d[..32].to_vec();
    input.extend_from_slice(&sig);
    input.extend_from_slice(&d[64..]);
    let r = rules();
    assert!(verify_claim(&r, &MLDSA87_VERIFIER, &input, 112_600, keccak));
    assert!(!verify_claim(
        &r,
        &MLDSA87_VERIFIER,
        &input,
        112_599,
        keccak
    ));
    assert!(verify_claim(
        &r,
        &MLDSA87_VERIFIER,
        &input,
        u64::MAX,
        keccak
    ));
}

#[test]
fn c16_87_wrong_key_hash() {
    let s = signer(1);
    let (mut d, _) = signed(&s, MLDSA87_VERIFIER, 112_700);
    d[0] ^= 1;
    assert_eq!(
        eval(&tx_with(pf(MLDSA87_VERIFIER, 112_700, &d))),
        ProofEval::Fails
    );
    // The key of another signer over the first's signature.
    let other = signer(2);
    let (mut d, _) = signed(&s, MLDSA87_VERIFIER, 112_700);
    d[..32].copy_from_slice(&other.key_hash());
    assert_eq!(
        eval(&tx_with(pf(MLDSA87_VERIFIER, 112_700, &d))),
        ProofEval::Fails
    );
}

#[test]
fn c16_87_short_and_long_proof() {
    let s = signer(1);
    let (d, _) = signed(&s, MLDSA87_VERIFIER, 112_700);
    let short = &d[..d.len() - 1];
    assert_eq!(
        eval(&tx_with(pf(MLDSA87_VERIFIER, 112_700, short))),
        ProofEval::Fails
    );
    let mut long = d.clone();
    long.push(0);
    assert_eq!(
        eval(&tx_with(pf(MLDSA87_VERIFIER, 112_700, &long))),
        ProofEval::Fails
    );
    // No proof at all, and a claim of 64 bytes.
    assert_eq!(
        eval(&tx_with(pf(MLDSA87_VERIFIER, 112_700, &d[..64]))),
        ProofEval::Fails
    );
    let r = rules();
    assert!(!verify_claim(
        &r,
        &MLDSA87_VERIFIER,
        &d[..63],
        u64::MAX,
        keccak
    ));
    assert!(!verify_claim(&r, &MLDSA87_VERIFIER, &[], u64::MAX, keccak));
}

#[test]
fn c16_87_other_message() {
    // An explicit message that the signature is not over; and one that it is over.
    let s = signer(1);
    let signed_over = [0x5au8; 32];
    let d = data_for(&s, Some([0x6b; 32]), &signed_over);
    assert_eq!(
        eval(&tx_with(pf(MLDSA87_VERIFIER, 112_700, &d))),
        ProofEval::Fails
    );
    let d = data_for(&s, Some(signed_over), &signed_over);
    assert_eq!(
        eval(&tx_with(pf(MLDSA87_VERIFIER, 112_700, &d))),
        ProofEval::Holds
    );
    // A signature over the signature hash with an explicit message that differs from it.
    let (d0, sig) = signed(&s, MLDSA87_VERIFIER, 112_700);
    let mut d = d0.clone();
    d[32..64].copy_from_slice(&[1; 32]);
    assert_ne!(sig, [1; 32]);
    assert_eq!(
        eval(&tx_with(pf(MLDSA87_VERIFIER, 112_700, &d))),
        ProofEval::Fails
    );
}

#[test]
fn c16_87_other_level_proof() {
    // The proof of one level sent to the other level's address, in both directions.
    let s = signer(1);
    let (d, _) = signed(&s, MLDSA87_VERIFIER, 112_700);
    assert_eq!(
        eval(&tx_with(pf(MLDSA65_VERIFIER, 120_000, &d))),
        ProofEval::Fails
    );
    use libcrux_ml_dsa::ml_dsa_65;
    let kp = ml_dsa_65::generate_key_pair([1; 32]);
    let pk = kp.verification_key.as_ref().to_vec();
    let mut d = keccak(&[&pk]).to_vec();
    d.extend_from_slice(&[0; 32]);
    d.extend_from_slice(&pk);
    d.extend_from_slice(&[0; 3309]);
    let sig = sig_hash(&tx_with(pf(MLDSA65_VERIFIER, 66_300, &d)), keccak).unwrap();
    let s65 = ml_dsa_65::sign(&kp.signing_key, &sig, b"", [7u8; 32]).unwrap();
    let n = d.len() - 3309;
    d[n..].copy_from_slice(s65.as_ref());
    assert_eq!(
        eval(&tx_with(pf(MLDSA65_VERIFIER, 66_300, &d))),
        ProofEval::Holds
    );
    assert_eq!(
        eval(&tx_with(pf(MLDSA87_VERIFIER, 112_700, &d))),
        ProofEval::Fails
    );
}

#[test]
fn c16_87_flipped_bit_sig() {
    let s = signer(1);
    let (d, _) = signed(&s, MLDSA87_VERIFIER, 112_700);
    for at in [64 + 2592, 64 + 2592 + 2300, d.len() - 1] {
        let mut b = d.clone();
        b[at] ^= 1;
        assert_eq!(
            eval(&tx_with(pf(MLDSA87_VERIFIER, 112_700, &b))),
            ProofEval::Fails,
            "{at}"
        );
    }
}

#[test]
fn c16_87_flipped_bit_key() {
    let s = signer(1);
    let (d, _) = signed(&s, MLDSA87_VERIFIER, 112_700);
    for at in [64, 64 + 1296, 64 + 2591] {
        let mut b = d.clone();
        b[at] ^= 1;
        assert_eq!(
            eval(&tx_with(pf(MLDSA87_VERIFIER, 112_700, &b))),
            ProofEval::Fails,
            "{at}"
        );
    }
}

#[test]
fn c16_a_signature_over_another_transaction() {
    // The hash covers the nonce: a proof signed for nonce 5 does not hold for nonce 6.
    let s = signer(1);
    let (d, _) = signed(&s, MLDSA87_VERIFIER, 112_700);
    let mut tx = tx_with(pf(MLDSA87_VERIFIER, 112_700, &d));
    assert_eq!(eval(&tx), ProofEval::Holds);
    tx.nonce += 1;
    assert_eq!(eval(&tx), ProofEval::Fails);
}

#[test]
fn c16_a_proof_for_a_second_key_in_one_transaction() {
    let a = signer(1);
    let b = signer(2);
    let mut pa = a.key_hash().to_vec();
    pa.extend_from_slice(&[0; 32]);
    pa.extend_from_slice(&vec![0u8; PROOF_LEN_87]);
    let mut pb = b.key_hash().to_vec();
    pb.extend_from_slice(&[0; 32]);
    pb.extend_from_slice(&vec![0u8; PROOF_LEN_87]);
    let v = frame(Mode::Verify, 3, None, 40_000, &[]);
    let sig = sig_hash(
        &tx_of(&[
            pf(MLDSA87_VERIFIER, 112_700, &pa),
            pf(MLDSA87_VERIFIER, 112_700, &pb),
            v,
        ]),
        keccak,
    )
    .unwrap();
    let da = data_for(&a, None, &sig);
    let db = data_for(&b, None, &sig);
    let tx = tx_of(&[
        pf(MLDSA87_VERIFIER, 112_700, &da),
        pf(MLDSA87_VERIFIER, 112_700, &db),
        v,
    ]);
    assert_eq!(sig_hash(&tx, keccak).unwrap(), sig);
    for i in 0..2 {
        assert_eq!(
            eval_proof_frame(&rules(), &tx, i, &sig, keccak),
            ProofEval::Holds
        );
    }
    let cs = claim_set(&tx, &sig);
    let mut v87 = [0u8; 32];
    v87[12..].copy_from_slice(&MLDSA87_VERIFIER);
    assert!(cs.has(&v87, &a.key_hash(), &sig) && cs.has(&v87, &b.key_hash(), &sig));
}

#[test]
fn c16_a_target_that_is_no_protocol_verifier_is_for_the_adapter() {
    let s = signer(1);
    let (d, _) = signed(&s, MLDSA87_VERIFIER, 112_700);
    for target in [
        APP,
        [0u8; 20],
        {
            let mut a = [0u8; 20];
            a[18] = 0x81;
            a[19] = 0xa1;
            a
        },
        {
            let mut a = [0u8; 20];
            a[19] = 0x13;
            a
        },
    ] {
        assert_eq!(
            eval(&tx_with(pf(target, 112_700, &d))),
            ProofEval::ContractVerifier
        );
    }
}

#[test]
fn c16_every_32_byte_message_vector_of_mldsa_json_through_the_verifier() {
    let doc: Value = serde_json::from_str(include_str!("../../mldsa/vectors/mldsa.json")).unwrap();
    let r = rules();
    let (mut seen, mut valid) = (0, 0);
    for v in doc["vectors"].as_array().unwrap() {
        if v["addr"] != "0x14" {
            continue;
        }
        let input = unhex(v["input"].as_str().unwrap());
        // The verifier's message is always 32 bytes: only the vectors whose message is 32 bytes.
        if input.len() != PROOF_LEN_87 + 32 {
            continue;
        }
        let want = unhex(v["output"].as_str().unwrap())[31] == 1;
        let (proof, msg) = input.split_at(PROOF_LEN_87);
        let mut vin = keccak(&[&proof[..2592]]).to_vec();
        vin.extend_from_slice(msg);
        vin.extend_from_slice(proof);
        assert_eq!(
            verify_claim(&r, &MLDSA87_VERIFIER, &vin, u64::MAX, keccak),
            want
        );
        // With a wrong key hash the claim never holds.
        let mut wrong = vin.clone();
        wrong[0] ^= 1;
        assert!(!verify_claim(
            &r,
            &MLDSA87_VERIFIER,
            &wrong,
            u64::MAX,
            keccak
        ));
        seen += 1;
        valid += want as usize;
    }
    assert_eq!(seen, 7);
    assert!(valid >= 1);
}

#[test]
fn c16_87_the_nist_acvp_keys_and_signatures_through_the_verifier() {
    // The verifier's message is a 32-byte word, so a NIST vector with another message length cannot be
    // asked as it is. Its public key and signature are real: with the key's hash right and any 32-byte
    // message, the signature is over another message and the claim must not hold.
    let doc: Value =
        serde_json::from_str(include_str!("../../mldsa/tests/data/acvp-sigver.json")).unwrap();
    let r = rules();
    let mut n = 0;
    for t in doc["external_pure"].as_array().unwrap() {
        if t["set"] != "ML-DSA-87" {
            continue;
        }
        let (pk, sig) = (
            unhex(t["pk"].as_str().unwrap()),
            unhex(t["signature"].as_str().unwrap()),
        );
        let msg = unhex(t["message"].as_str().unwrap());
        if pk.len() != 2592 || sig.len() != 4627 {
            continue;
        }
        let mut vin = keccak(&[&pk]).to_vec();
        vin.extend_from_slice(&[0x42; 32]);
        vin.extend_from_slice(&pk);
        vin.extend_from_slice(&sig);
        assert_ne!(msg, vec![0x42; 32]);
        assert!(!verify_claim(&r, &MLDSA87_VERIFIER, &vin, u64::MAX, keccak));
        n += 1;
    }
    assert_eq!(n, 15);
}

#[test]
fn c16_87_unserved_without_the_level_fails_closed() {
    // Settings that carry no ML-DSA-87: `0x14` is not served, so no claim to `0x7714` holds, whatever it is.
    let s = signer(1);
    let (d, _) = signed(&s, MLDSA87_VERIFIER, 112_700);
    let tx = tx_with(pf(MLDSA87_VERIFIER, 112_700, &d));
    let sig = sig_hash(&tx, keccak).unwrap();
    let mut r = rules();
    assert_eq!(eval_proof_frame(&r, &tx, 0, &sig, keccak), ProofEval::Holds);
    r.mldsa.l87 = None;
    assert_eq!(eval_proof_frame(&r, &tx, 0, &sig, keccak), ProofEval::Fails);
}
