// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! C16: the ML-DSA-65 protocol verifier at 0x7713, with real signatures. A proof frame is
//! evaluated by `eval_proof_frame`; `verify_claim` is the same check on `key || msg || proof`.
mod common;
use common::*;
use libcrux_ml_dsa::ml_dsa_65;
use ostia_frames::*;
use serde_json::Value;

struct Signer {
    pk: Vec<u8>,
    sk: ml_dsa_65::MLDSA65SigningKey,
}

fn signer(seed: u8) -> Signer {
    let kp = ml_dsa_65::generate_key_pair([seed; 32]);
    Signer {
        pk: kp.verification_key.as_ref().to_vec(),
        sk: kp.signing_key,
    }
}

impl Signer {
    fn sign(&self, msg: &[u8]) -> Vec<u8> {
        ml_dsa_65::sign(&self.sk, msg, b"", [7u8; 32])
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
    d.extend_from_slice(&vec![0u8; PROOF_LEN_65]);
    let sig = sig_hash(&tx_with(pf(target, limit, &d)), keccak).unwrap();
    (data_for(s, None, &sig), sig)
}

fn eval(tx: &FrameTx<'_>) -> ProofEval {
    let sig = sig_hash(tx, keccak).unwrap();
    eval_proof_frame(&rules(), tx, 0, &sig, keccak)
}

#[test]
fn c16_65_valid() {
    let s = signer(1);
    let (d, _) = signed(&s, MLDSA65_VERIFIER, 66_300);
    assert_eq!(d.len(), 64 + PROOF_LEN_65);
    assert_eq!(
        eval(&tx_with(pf(MLDSA65_VERIFIER, 66_300, &d))),
        ProofEval::Holds
    );
}

#[test]
fn c16_65_gas_exact_and_one_short() {
    // The entry access (100) and the verifier's gas (66,200) come out of the frame's limit.
    let s = signer(1);
    let (d, _) = signed(&s, MLDSA65_VERIFIER, 66_300);
    assert_eq!(
        eval(&tx_with(pf(MLDSA65_VERIFIER, 66_300, &d))),
        ProofEval::Holds
    );
    // The limit is in the hash, so sign again for each limit.
    for limit in [66_299u64, 66_200, 100, 99, 0] {
        let (d, _) = signed(&s, MLDSA65_VERIFIER, limit);
        assert_eq!(
            eval(&tx_with(pf(MLDSA65_VERIFIER, limit, &d))),
            ProofEval::Fails,
            "{limit}"
        );
    }
    let (d, _) = signed(&s, MLDSA65_VERIFIER, 1_000_000);
    assert_eq!(
        eval(&tx_with(pf(MLDSA65_VERIFIER, 1_000_000, &d))),
        ProofEval::Holds
    );
}

#[test]
fn c16_65_verify_claim_gas_after_access() {
    let s = signer(2);
    let (d, sig) = signed(&s, MLDSA65_VERIFIER, 66_300);
    let mut input = d[..32].to_vec();
    input.extend_from_slice(&sig);
    input.extend_from_slice(&d[64..]);
    let r = rules();
    assert!(verify_claim(&r, Verifier::MlDsa65, &input, 66_200, keccak));
    assert!(!verify_claim(&r, Verifier::MlDsa65, &input, 66_199, keccak));
    assert!(verify_claim(
        &r,
        Verifier::MlDsa65,
        &input,
        u64::MAX,
        keccak
    ));
}

#[test]
fn c16_65_wrong_key_hash() {
    let s = signer(1);
    let (mut d, _) = signed(&s, MLDSA65_VERIFIER, 66_300);
    d[0] ^= 1;
    assert_eq!(
        eval(&tx_with(pf(MLDSA65_VERIFIER, 66_300, &d))),
        ProofEval::Fails
    );
    // The key of another signer over the first's signature.
    let other = signer(2);
    let (mut d, _) = signed(&s, MLDSA65_VERIFIER, 66_300);
    d[..32].copy_from_slice(&other.key_hash());
    assert_eq!(
        eval(&tx_with(pf(MLDSA65_VERIFIER, 66_300, &d))),
        ProofEval::Fails
    );
}

#[test]
fn c16_65_short_and_long_proof() {
    let s = signer(1);
    let (d, _) = signed(&s, MLDSA65_VERIFIER, 66_300);
    let short = &d[..d.len() - 1];
    assert_eq!(
        eval(&tx_with(pf(MLDSA65_VERIFIER, 66_300, short))),
        ProofEval::Fails
    );
    let mut long = d.clone();
    long.push(0);
    assert_eq!(
        eval(&tx_with(pf(MLDSA65_VERIFIER, 66_300, &long))),
        ProofEval::Fails
    );
    // No proof at all, and a claim of 64 bytes.
    assert_eq!(
        eval(&tx_with(pf(MLDSA65_VERIFIER, 66_300, &d[..64]))),
        ProofEval::Fails
    );
    let r = rules();
    assert!(!verify_claim(
        &r,
        Verifier::MlDsa65,
        &d[..63],
        u64::MAX,
        keccak
    ));
    assert!(!verify_claim(&r, Verifier::MlDsa65, &[], u64::MAX, keccak));
}

#[test]
fn c16_65_other_message() {
    // An explicit message that the signature is not over; and one that it is over.
    let s = signer(1);
    let signed_over = [0x5au8; 32];
    let d = data_for(&s, Some([0x6b; 32]), &signed_over);
    assert_eq!(
        eval(&tx_with(pf(MLDSA65_VERIFIER, 66_300, &d))),
        ProofEval::Fails
    );
    let d = data_for(&s, Some(signed_over), &signed_over);
    assert_eq!(
        eval(&tx_with(pf(MLDSA65_VERIFIER, 66_300, &d))),
        ProofEval::Holds
    );
    // A signature over the signature hash with an explicit message that differs from it.
    let (d0, sig) = signed(&s, MLDSA65_VERIFIER, 66_300);
    let mut d = d0.clone();
    d[32..64].copy_from_slice(&[1; 32]);
    assert_ne!(sig, [1; 32]);
    assert_eq!(
        eval(&tx_with(pf(MLDSA65_VERIFIER, 66_300, &d))),
        ProofEval::Fails
    );
}

#[test]
fn c16_65_other_level_proof() {
    // The proof of one level sent to the other level's address.
    let s = signer(1);
    let (d, _) = signed(&s, MLDSA65_VERIFIER, 66_300);
    assert_eq!(
        eval(&tx_with(pf(MLDSA87_VERIFIER, 120_000, &d))),
        ProofEval::Fails
    );
}

#[test]
fn c16_65_flipped_bit_sig() {
    let s = signer(1);
    let (d, _) = signed(&s, MLDSA65_VERIFIER, 66_300);
    for at in [64 + 1952, 64 + 1952 + 1654, d.len() - 1] {
        let mut b = d.clone();
        b[at] ^= 1;
        assert_eq!(
            eval(&tx_with(pf(MLDSA65_VERIFIER, 66_300, &b))),
            ProofEval::Fails,
            "{at}"
        );
    }
}

#[test]
fn c16_65_flipped_bit_key() {
    let s = signer(1);
    let (d, _) = signed(&s, MLDSA65_VERIFIER, 66_300);
    for at in [64, 64 + 976, 64 + 1951] {
        let mut b = d.clone();
        b[at] ^= 1;
        assert_eq!(
            eval(&tx_with(pf(MLDSA65_VERIFIER, 66_300, &b))),
            ProofEval::Fails,
            "{at}"
        );
    }
}

#[test]
fn c16_a_signature_over_another_transaction() {
    // The hash covers the nonce: a proof signed for nonce 5 does not hold for nonce 6.
    let s = signer(1);
    let (d, _) = signed(&s, MLDSA65_VERIFIER, 66_300);
    let mut tx = tx_with(pf(MLDSA65_VERIFIER, 66_300, &d));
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
    pa.extend_from_slice(&vec![0u8; PROOF_LEN_65]);
    let mut pb = b.key_hash().to_vec();
    pb.extend_from_slice(&[0; 32]);
    pb.extend_from_slice(&vec![0u8; PROOF_LEN_65]);
    let v = frame(Mode::Verify, 3, None, 40_000, &[]);
    let sig = sig_hash(
        &tx_of(&[
            pf(MLDSA65_VERIFIER, 66_300, &pa),
            pf(MLDSA65_VERIFIER, 66_300, &pb),
            v,
        ]),
        keccak,
    )
    .unwrap();
    let da = data_for(&a, None, &sig);
    let db = data_for(&b, None, &sig);
    let tx = tx_of(&[
        pf(MLDSA65_VERIFIER, 66_300, &da),
        pf(MLDSA65_VERIFIER, 66_300, &db),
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
    let mut v65 = [0u8; 32];
    v65[12..].copy_from_slice(&MLDSA65_VERIFIER);
    assert!(cs.has(&v65, &a.key_hash(), &sig) && cs.has(&v65, &b.key_hash(), &sig));
}

#[test]
fn c16_a_target_that_is_no_protocol_verifier_is_for_the_adapter() {
    let s = signer(1);
    let (d, _) = signed(&s, MLDSA65_VERIFIER, 66_300);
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
            eval(&tx_with(pf(target, 66_300, &d))),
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
        if v["addr"] != "0x13" {
            continue;
        }
        let input = unhex(v["input"].as_str().unwrap());
        // The verifier's message is always 32 bytes: only the vectors whose message is 32 bytes.
        if input.len() != PROOF_LEN_65 + 32 {
            continue;
        }
        let want = unhex(v["output"].as_str().unwrap())[31] == 1;
        let (proof, msg) = input.split_at(PROOF_LEN_65);
        let mut vin = keccak(&[&proof[..1952]]).to_vec();
        vin.extend_from_slice(msg);
        vin.extend_from_slice(proof);
        assert_eq!(
            verify_claim(&r, Verifier::MlDsa65, &vin, u64::MAX, keccak),
            want
        );
        // With a wrong key hash the claim never holds.
        let mut wrong = vin.clone();
        wrong[0] ^= 1;
        assert!(!verify_claim(
            &r,
            Verifier::MlDsa65,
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
