// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// NIST's ACVP SLH-DSA signature-check vectors for SHA2-128s, -192s and -256s (tests/data/acvp-sigver.json; its source commit and hashes are in the file and the README).
// The pure external vectors with an empty context are exactly the precompile's check and go through `run`. All 42 pure external vectors go through slh-dsa's
// `try_verify_with_context` with their own context (the precompile fixes the context to empty). The internal-interface vectors, where the message is already
// domain-separated, go through slh-dsa's `slh_verify_internal`.
mod common;
use common::*;
use ostia_slhdsa::{run, ADDR_SLHDSA128S, ADDR_SLHDSA192S, ADDR_SLHDSA256S};
use serde_json::Value;
use slh_dsa::{Sha2_128s, Sha2_192s, Sha2_256s, Signature, VerifyingKey};

const SETS: [&str; 3] = [
    "SLH-DSA-SHA2-128s",
    "SLH-DSA-SHA2-192s",
    "SLH-DSA-SHA2-256s",
];

fn load() -> Value {
    serde_json::from_str(include_str!("data/acvp-sigver.json")).unwrap()
}

fn fields(t: &Value) -> (&str, Vec<u8>, Vec<u8>, Vec<u8>, bool) {
    (
        t["set"].as_str().unwrap(),
        unhex(t["pk"].as_str().unwrap()),
        unhex(t["signature"].as_str().unwrap()),
        unhex(t["message"].as_str().unwrap()),
        t["expected"].as_bool().unwrap(),
    )
}

macro_rules! per_set {
    ($set:expr, |$p:ident| $body:expr) => {
        match $set {
            "SLH-DSA-SHA2-128s" => {
                type $p = Sha2_128s;
                $body
            }
            "SLH-DSA-SHA2-192s" => {
                type $p = Sha2_192s;
                $body
            }
            s => {
                assert_eq!(s, "SLH-DSA-SHA2-256s");
                type $p = Sha2_256s;
                $body
            }
        }
    };
}

// A key or signature of the wrong length (ACVP has such cases, all invalid) is refused by slh-dsa when it is parsed.
fn external(set: &str, pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> bool {
    per_set!(set, |P| {
        let (Ok(vk), Ok(sig)) = (
            VerifyingKey::<P>::try_from(pk),
            Signature::<P>::try_from(sig),
        ) else {
            return false;
        };
        vk.try_verify_with_context(msg, ctx, &sig).is_ok()
    })
}

fn internal(set: &str, pk: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    per_set!(set, |P| {
        let (Ok(vk), Ok(sig)) = (
            VerifyingKey::<P>::try_from(pk),
            Signature::<P>::try_from(sig),
        ) else {
            return false;
        };
        vk.slh_verify_internal(&[msg], &sig).is_ok()
    })
}

#[test]
fn the_file_is_the_pinned_one() {
    let d = load();
    assert_eq!(d["source"]["repo"], "usnistgov/ACVP-Server");
    assert_eq!(
        d["source"]["commit"],
        "c719d09ba78c58c8a2083f0967c23fafb2e088bc"
    );
    assert_eq!(
        d["source"]["sha256"]["prompt.json"],
        "42c00dcb860901b310ab6b3b3e25c6cb18d473306cb6a173a8675e93c88245ad"
    );
    assert_eq!(
        d["source"]["sha256"]["expectedResults.json"],
        "f7a5744806df55bd603fbefc637f438756246f963cd5160c5596ec3c7919d3fe"
    );
    for k in ["external_pure", "internal"] {
        assert_eq!(d[k].as_array().unwrap().len(), 42, "{k}");
        for set in SETS {
            let n = d[k]
                .as_array()
                .unwrap()
                .iter()
                .filter(|t| t["set"] == set)
                .count();
            assert_eq!(n, 14, "{k} {set}");
        }
    }
}

#[test]
fn pure_external_vectors_in_slh_dsa_and_through_run_when_the_context_is_empty() {
    let d = load();
    let (mut through_run, mut valid) = (0, 0);
    for t in d["external_pure"].as_array().unwrap() {
        let (set, pk, sig, msg, expected) = fields(t);
        let ctx = unhex(t["context"].as_str().unwrap());
        valid += usize::from(expected);
        assert_eq!(
            external(set, &pk, &msg, &ctx, &sig),
            expected,
            "{set} tcId {}",
            t["tcId"]
        );
        if ctx.is_empty() {
            let addr = match set {
                "SLH-DSA-SHA2-128s" => ADDR_SLHDSA128S,
                "SLH-DSA-SHA2-192s" => ADDR_SLHDSA192S,
                _ => ADDR_SLHDSA256S,
            };
            let input = [pk, sig, msg].concat();
            let (_, out) = run(addr, &A, &input, u64::MAX).unwrap();
            assert_eq!(out[31] == 1, expected, "run: {set} tcId {}", t["tcId"]);
            through_run += 1;
        }
    }
    assert_eq!(valid, 6, "ACVP's valid pure vectors in these sets");
    assert_eq!(through_run, 3, "128s invalid, 192s valid, 256s invalid");
}

#[test]
fn internal_vectors_in_slh_dsa() {
    let d = load();
    let mut valid = 0;
    for t in d["internal"].as_array().unwrap() {
        let (set, pk, sig, msg, expected) = fields(t);
        valid += usize::from(expected);
        assert_eq!(
            internal(set, &pk, &msg, &sig),
            expected,
            "{set} tcId {}",
            t["tcId"]
        );
    }
    assert_eq!(valid, 6, "ACVP's valid internal vectors in these sets");
}
