// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// NIST's ACVP ML-DSA signature-check vectors for -44, -65 and -87 (tests/data/acvp-sigver.json; its source commit and hashes are in the file and the README).
// The pure external vectors with an empty context are exactly the precompile's check and go through `run`. The ones with a context
// cannot (the precompile fixes the context to empty), so they go through libcrux's own `verify` with their context. The internal-interface
// vectors, where the message is already domain-separated, go through libcrux's `verify_internal` (feature `acvp`).
mod common;
use common::*;
use libcrux_ml_dsa::{ml_dsa_44, ml_dsa_65, ml_dsa_87};
use ostia_mldsa::{run, Level87, Settings, ADDR_MLDSA44, ADDR_MLDSA65, ADDR_MLDSA87};
use serde_json::Value;

const S: Settings = Settings {
    time: 0,
    base44: 39_168,
    base65: 65_720,
    per_word: 42,
    l87: Some(Level87 {
        time87: 0,
        base87: 112_000,
    }),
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
    } else if set == "ML-DSA-65" {
        let vk = ml_dsa_65::MLDSA65VerificationKey::new(pk.try_into().unwrap());
        ml_dsa_65::verify(
            &vk,
            msg,
            ctx,
            &ml_dsa_65::MLDSA65Signature::new(sig.try_into().unwrap()),
        )
        .is_ok()
    } else {
        assert_eq!(set, "ML-DSA-87");
        let vk = ml_dsa_87::MLDSA87VerificationKey::new(pk.try_into().unwrap());
        ml_dsa_87::verify(
            &vk,
            msg,
            ctx,
            &ml_dsa_87::MLDSA87Signature::new(sig.try_into().unwrap()),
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
    assert_eq!(d["external_pure"].as_array().unwrap().len(), 45);
    assert_eq!(d["internal"].as_array().unwrap().len(), 45);
    for k in ["external_pure", "internal"] {
        for set in ["ML-DSA-44", "ML-DSA-65", "ML-DSA-87"] {
            let n = d[k]
                .as_array()
                .unwrap()
                .iter()
                .filter(|t| t["set"] == set)
                .count();
            assert_eq!(n, 15, "{k} {set}");
        }
    }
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
            let addr = match set {
                "ML-DSA-44" => ADDR_MLDSA44,
                "ML-DSA-65" => ADDR_MLDSA65,
                _ => ADDR_MLDSA87,
            };
            let input = [pk, sig, msg].concat();
            let (_, out) = run(addr, &S, &input, u64::MAX).unwrap();
            assert_eq!(out[31] == 1, expected, "run: {set} tcId {}", t["tcId"]);
            through_run += 1;
        }
    }
    assert_eq!(valid, 9, "ACVP's valid vectors in this set");
    assert_eq!(through_run, 4);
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
        } else if set == "ML-DSA-65" {
            let vk = ml_dsa_65::MLDSA65VerificationKey::new(pk.as_slice().try_into().unwrap());
            ml_dsa_65::verify_internal(
                &vk,
                &msg,
                &ml_dsa_65::MLDSA65Signature::new(sig.as_slice().try_into().unwrap()),
            )
            .is_ok()
        } else {
            let vk = ml_dsa_87::MLDSA87VerificationKey::new(pk.as_slice().try_into().unwrap());
            ml_dsa_87::verify_internal(
                &vk,
                &msg,
                &ml_dsa_87::MLDSA87Signature::new(sig.as_slice().try_into().unwrap()),
            )
            .is_ok()
        };
        assert_eq!(got, expected, "{set} tcId {}", t["tcId"]);
    }
    assert_eq!(valid, 9, "{valid} valid internal vectors");
}
