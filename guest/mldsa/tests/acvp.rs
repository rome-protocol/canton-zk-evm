// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// NIST's ACVP ML-DSA signature-check vectors for -44 and -65 (tests/data/acvp-sigver.json; its source commit and hashes are in the file and the README).
// The pure external vectors with an empty context are exactly the precompile's check and go through `run`. The ones with a context
// cannot (the precompile fixes the context to empty), so they go through libcrux's own `verify` with their context. The internal-interface
// vectors, where the message is already domain-separated, go through libcrux's `verify_internal` (feature `acvp`).
mod common;
use common::*;
use libcrux_ml_dsa::{ml_dsa_44, ml_dsa_65};
use ostia_mldsa::{run, Settings, ADDR_MLDSA44, ADDR_MLDSA65};
use serde_json::Value;

const S: Settings = Settings {
    time: 0,
    base44: 39_168,
    base65: 65_720,
    per_word: 42,
};

fn load() -> Value {
    serde_json::from_str(include_str!("data/acvp-sigver.json")).unwrap()
}

fn libcrux_verify(set: &str, pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> bool {
    if set == "ML-DSA-44" {
        let vk = ml_dsa_44::MLDSA44VerificationKey::new(pk.try_into().unwrap());
        ml_dsa_44::verify(
            &vk,
            msg,
            ctx,
            &ml_dsa_44::MLDSA44Signature::new(sig.try_into().unwrap()),
        )
        .is_ok()
    } else {
        let vk = ml_dsa_65::MLDSA65VerificationKey::new(pk.try_into().unwrap());
        ml_dsa_65::verify(
            &vk,
            msg,
            ctx,
            &ml_dsa_65::MLDSA65Signature::new(sig.try_into().unwrap()),
        )
        .is_ok()
    }
}

#[test]
fn the_file_is_the_pinned_one() {
    let d = load();
    assert_eq!(d["source"]["repo"], "usnistgov/ACVP-Server");
    assert_eq!(
        d["source"]["commit"],
        "c719d09ba78c58c8a2083f0967c23fafb2e088bc"
    );
    assert_eq!(d["external_pure"].as_array().unwrap().len(), 30);
    assert_eq!(d["internal"].as_array().unwrap().len(), 30);
}

#[test]
fn pure_external_vectors_in_libcrux_and_through_run_when_the_context_is_empty() {
    let d = load();
    let (mut through_run, mut valid) = (0, 0);
    for t in d["external_pure"].as_array().unwrap() {
        let set = t["set"].as_str().unwrap();
        let (pk, sig, msg, ctx) = (
            unhex(t["pk"].as_str().unwrap()),
            unhex(t["signature"].as_str().unwrap()),
            unhex(t["message"].as_str().unwrap()),
            unhex(t["context"].as_str().unwrap()),
        );
        let expected = t["expected"].as_bool().unwrap();
        valid += usize::from(expected);
        assert_eq!(
            libcrux_verify(set, &pk, &msg, &ctx, &sig),
            expected,
            "{set} tcId {}",
            t["tcId"]
        );
        if ctx.is_empty() {
            let addr = if set == "ML-DSA-44" {
                ADDR_MLDSA44
            } else {
                ADDR_MLDSA65
            };
            let input = [pk, sig, msg].concat();
            let (_, out) = run(addr, &S, &input, u64::MAX).unwrap();
            assert_eq!(out[31] == 1, expected, "run: {set} tcId {}", t["tcId"]);
            through_run += 1;
        }
    }
    assert_eq!(valid, 6, "ACVP's valid vectors in this set");
    assert_eq!(through_run, 3);
}

#[cfg(feature = "acvp")]
#[test]
fn internal_vectors_in_libcrux() {
    let d = load();
    let mut valid = 0;
    for t in d["internal"].as_array().unwrap() {
        let set = t["set"].as_str().unwrap();
        let (pk, sig, msg) = (
            unhex(t["pk"].as_str().unwrap()),
            unhex(t["signature"].as_str().unwrap()),
            unhex(t["message"].as_str().unwrap()),
        );
        let expected = t["expected"].as_bool().unwrap();
        valid += usize::from(expected);
        let got = if set == "ML-DSA-44" {
            let vk = ml_dsa_44::MLDSA44VerificationKey::new(pk.as_slice().try_into().unwrap());
            ml_dsa_44::verify_internal(
                &vk,
                &msg,
                &ml_dsa_44::MLDSA44Signature::new(sig.as_slice().try_into().unwrap()),
            )
            .is_ok()
        } else {
            let vk = ml_dsa_65::MLDSA65VerificationKey::new(pk.as_slice().try_into().unwrap());
            ml_dsa_65::verify_internal(
                &vk,
                &msg,
                &ml_dsa_65::MLDSA65Signature::new(sig.as_slice().try_into().unwrap()),
            )
            .is_ok()
        };
        assert_eq!(got, expected, "{set} tcId {}", t["tcId"]);
    }
    assert!(valid >= 4, "{valid} valid internal vectors");
}
