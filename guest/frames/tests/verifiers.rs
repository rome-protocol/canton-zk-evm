// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! C16: the ML-DSA-65 protocol verifier at 0x7713, with real signatures. A proof frame is
//! evaluated by `eval_proof_frame`; `verify_claim` is the same check on `key || msg || proof`.
mod common;
use common::*;
use libcrux_ml_dsa::ml_dsa_65;
use ostia_frames::*;
use serde_json::Value;

/// The length of a proof of this row: its key and its signature.
const PROOF_LEN_65: usize = VERIFIERS[0].scheme.key_len + VERIFIERS[0].scheme.sig_len;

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
    assert!(verify_claim(&r, &MLDSA65_VERIFIER, &input, 66_200, keccak));
    assert!(!verify_claim(&r, &MLDSA65_VERIFIER, &input, 66_199, keccak));
    assert!(verify_claim(
        &r,
        &MLDSA65_VERIFIER,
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
        &MLDSA65_VERIFIER,
        &d[..63],
        u64::MAX,
        keccak
    ));
    assert!(!verify_claim(&r, &MLDSA65_VERIFIER, &[], u64::MAX, keccak));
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
            verify_claim(&r, &MLDSA65_VERIFIER, &vin, u64::MAX, keccak),
            want
        );
        // With a wrong key hash the claim never holds.
        let mut wrong = vin.clone();
        wrong[0] ^= 1;
        assert!(!verify_claim(
            &r,
            &MLDSA65_VERIFIER,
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

// ---- the table of verifiers: its rows, the rule set that holds them, and what a row costs at least ----

fn a16(n: u16) -> Address {
    let mut a = [0u8; 20];
    a[18..].copy_from_slice(&n.to_be_bytes());
    a
}

fn entry_of(rev: u32, time: u64, gas: [Option<u64>; VERIFIERS.len()]) -> RuleEntry {
    RuleEntry { rev, time, gas }
}

#[test]
fn the_table_is_the_three_rows_of_the_file_and_of_the_precompile_crates_sizes() {
    // The rows as the design writes them: address, precompile, key and signature lengths (`guest/mldsa/README.md` and `guest/slhdsa/README.md`, "Input").
    let want = [
        ("0x7713", 0x13u8, 1952usize, 3309usize),
        ("0x7714", 0x14, 2592, 4627),
        ("0x7715", 0x15, 32, 7856),
    ];
    let file: Value = serde_json::from_str(include_str!("../vectors/verifiers.json")).unwrap();
    let rows = file.as_array().unwrap();
    assert_eq!((rows.len(), VERIFIERS.len()), (want.len(), want.len()));
    for ((row, (address, precompile, key_len, sig_len)), table) in
        rows.iter().zip(want).zip(VERIFIERS)
    {
        assert_eq!(row["address"], address);
        assert_eq!(row["precompile"], format!("0x{precompile:x}"));
        assert_eq!(
            (&row["keyLen"], &row["sigLen"]),
            (&Value::from(key_len), &Value::from(sig_len))
        );
        let scheme = Scheme {
            id: table.scheme.id,
            key_len,
            sig_len,
        };
        assert_eq!(
            (table.scheme, table.scheme.id.precompile()),
            (scheme, Some(precompile))
        );
        assert_eq!(
            ostia_mldsa::sizes(precompile).or(ostia_slhdsa::sizes(precompile)),
            Some((key_len, sig_len))
        );
        assert_eq!(
            format!("0x{}", hex(&table.address).trim_start_matches('0')),
            address
        );
    }
    assert_eq!(
        VERIFIERS.map(|row| row.address),
        [MLDSA65_VERIFIER, MLDSA87_VERIFIER, a16(0x7715)]
    );
    assert!(VERIFIERS[0].address < VERIFIERS[1].address);
    assert!(VERIFIERS[1].address < VERIFIERS[2].address);
}

#[test]
fn protocol_verifier_is_the_row_and_its_gas_under_the_entry_in_force() {
    let rules_of = |gas| Rules {
        entry: entry_of(1, 0, gas),
        mldsa: mldsa(),
        slhdsa: None,
    };
    // Rule set 1 of the release: both rows, with the release's gas.
    let both = rules_of([Some(37_800), Some(57_300), None]);
    assert_eq!(
        protocol_verifier(&both, &a16(0x7713)),
        Some((VERIFIERS[0], 37_800))
    );
    assert_eq!(
        protocol_verifier(&both, &a16(0x7714)),
        Some((VERIFIERS[1], 57_300))
    );
    // A rule set that holds `0x7713` only: `0x7714` is an ordinary address.
    let first = rules_of([Some(37_800), None, None]);
    assert_eq!(
        protocol_verifier(&first, &a16(0x7713)),
        Some((VERIFIERS[0], 37_800))
    );
    assert_eq!(protocol_verifier(&first, &a16(0x7714)), None);
    // A rule set that holds `0x7715` too (rule set 2 of the release): its row and its gas. The two rule sets above leave it an ordinary address.
    let all = rules_of([Some(37_800), Some(57_300), Some(31_200)]);
    assert_eq!(
        protocol_verifier(&all, &a16(0x7715)),
        Some((VERIFIERS[2], 31_200))
    );
    assert_eq!(protocol_verifier(&both, &a16(0x7715)), None);
    assert_eq!(protocol_verifier(&first, &a16(0x7715)), None);
    // No other address is a row under any rule set: the later rows' addresses, the EIP's three, and zero.
    for rules in [&both, &first, &all] {
        for other in [0x7712, 0x7716, 0x7717, 0x81a1, 0x81a2, 0x81a3, 0x0000] {
            assert_eq!(protocol_verifier(rules, &a16(other)), None, "{other:#x}");
        }
    }
}

#[test]
fn the_claim_only_addresses_of_a_block_are_the_rows_of_the_rule_set_in_force_at_its_time() {
    let mut s = Settings {
        len: 2,
        entries: [entry(); MAX_RULE_SETS],
    };
    s.entries[0] = entry_of(1, 100, [Some(66_200), Some(112_600), None]);
    s.entries[1] = entry_of(2, 200, [Some(66_200), None, Some(31_200)]);
    let m = mldsa();
    let held = |t: u64| -> Option<[bool; 3]> {
        let rules = rules_at(Some(&s), Some(&m), Some(&slhdsa()), t)?;
        Some(
            [MLDSA65_VERIFIER, MLDSA87_VERIFIER, a16(0x7715)]
                .map(|a| protocol_verifier(&rules, &a).is_some()),
        )
    };
    assert_eq!(held(99), None, "none before the first rule set");
    assert_eq!(held(100), Some([true, true, false]));
    assert_eq!(held(199), Some([true, true, false]));
    assert_eq!(
        held(200),
        Some([true, false, true]),
        "a row the later rule set drops is an ordinary address from its time, and a row it adds is a claim-only one"
    );
    assert_eq!(held(u64::MAX), Some([true, false, true]));
}

#[test]
fn a_proof_frame_to_a_dropped_row_is_for_the_adapter() {
    let s = signer(1);
    let (d, _) = signed(&s, MLDSA65_VERIFIER, 66_300);
    let tx = tx_with(pf(MLDSA87_VERIFIER, 112_700, &d));
    let sig = sig_hash(&tx, keccak).unwrap();
    let held = Rules {
        entry: entry_of(2, 0, [Some(66_200), None, None]),
        mldsa: mldsa(),
        slhdsa: None,
    };
    assert_eq!(
        eval_proof_frame(&held, &tx, 0, &sig, keccak),
        ProofEval::ContractVerifier
    );
    // Under rule set 1 the same frame is a claim, and this proof does not hold under the other level's key.
    assert_eq!(
        eval_proof_frame(&rules(), &tx, 0, &sig, keccak),
        ProofEval::Fails
    );
}

#[test]
fn the_floors_of_the_three_rows() {
    // The first `ostiaMlDsa` entry: 66,158 and 112,558.
    assert_eq!(min_verifier_gas(&VERIFIERS[0], &mldsa(), None), 66_158);
    assert_eq!(min_verifier_gas(&VERIFIERS[1], &mldsa(), None), 112_558);
    // The prices of the release: 37,380 + 6 + (30 + 6 * 61) and 56,743 + 6 + (30 + 6 * 81).
    let release = ostia_mldsa::Settings {
        base44: 24_057,
        base65: 37_380,
        per_word: 6,
        l87: Some(ostia_mldsa::Level87 {
            time87: 0,
            base87: 56_743,
        }),
        ..mldsa()
    };
    assert_eq!(min_verifier_gas(&VERIFIERS[0], &release, None), 37_782);
    assert_eq!(min_verifier_gas(&VERIFIERS[1], &release, None), 57_265);
    // SLH-DSA-SHA2-128s on the release's figures: 31,113 + 30 + (30 + 6 * 1); with no SLH-DSA settings no gas covers it.
    assert_eq!(
        min_verifier_gas(&VERIFIERS[2], &mldsa(), Some(&slhdsa())),
        31_179
    );
    assert_eq!(min_verifier_gas(&VERIFIERS[2], &mldsa(), None), u64::MAX);
}
