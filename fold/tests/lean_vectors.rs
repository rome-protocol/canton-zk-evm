// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! `vectors/acc-lean.json`, which `formal/OstiaFold/Vectors.lean` writes from the Lean spec that the
//! proofs are about (and from the Lean transcription of the circuit's two templates, whose outputs the
//! writer requires to be the spec's), with its own BLAKE3: every case is replayed here against the code
//! in use, over ZisK's BLAKE3. The cases of `circuit_steps` are the 13 inputs that
//! `tests/circuit_check.sh` runs through the circuit's hash (`tests/circuit.rs`).

mod common;

use common::*;
use serde_json::Value;
use zk_fold::family::FIXED;
use zk_fold::*;

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/acc-lean.json");

fn file() -> Value {
    serde_json::from_str(&std::fs::read_to_string(FILE).expect("vectors/acc-lean.json")).unwrap()
}

fn list(v: &Value) -> &Vec<Value> {
    v.as_array().expect("an array")
}

fn nums(v: &Value) -> Vec<u64> {
    list(v)
        .iter()
        .map(|x| x.as_str().expect("a decimal string").parse().unwrap())
        .collect()
}

fn words(v: &Value) -> Words {
    nums(v).try_into().expect("four words")
}

fn outs(v: &Value) -> Outputs {
    nums(v).try_into().expect("64 outputs")
}

fn hashes(v: &Value) -> Vec<[u8; 32]> {
    list(v)
        .iter()
        .map(|h| bytes32(h.as_str().unwrap()))
        .collect()
}

fn refusal(name: &str) -> Option<Refusal> {
    Some(match name {
        "Ok" => return None,
        "TooFewLeaves" => Refusal::TooFewLeaves,
        "NotConsecutive" => Refusal::NotConsecutive,
        "OtherKeys" => Refusal::OtherKeys,
        "OtherCount" => Refusal::OtherCount,
        "NotFromStart" => Refusal::NotFromStart,
        "OtherBlocks" => Refusal::OtherBlocks,
        "OutsideLayout" => Refusal::OutsideLayout,
        other => panic!("a refusal the code does not have: {other}"),
    })
}

fn verdict(r: Result<(), Refusal>) -> Option<Refusal> {
    r.err()
}

#[test]
fn the_file_is_blake3_and_holds_every_kind_of_case() {
    let f = file();
    assert_eq!(f["family"], "blake3");
    for k in [
        "leaf_slots",
        "circuit_steps",
        "windows",
        "normalize",
        "aggregate",
        "check_window",
    ] {
        assert!(!list(&f[k]).is_empty(), "no {k} cases");
    }
}

#[test]
fn the_leaf_slots_are_the_spec_s() {
    for c in list(&file()["leaf_slots"]) {
        let h = bytes32(c["hash"].as_str().unwrap());
        assert_eq!(leaf_slots(&h), outs(&c["slots"]), "{}", c["hash"]);
    }
}

/// The 13 inputs of `tests/circuit.rs`, as that test builds them.
fn circuit_inputs() -> Vec<(Words, Outputs)> {
    let f = FIXED;
    let mut out = Vec::new();
    let windows: Vec<Vec<[u8; 32]>> = vec![
        vec![[0u8; 32], [0xffu8; 32], core::array::from_fn(|i| i as u8)],
        window(8),
    ];
    for hs in &windows {
        let acc = prefixes(f, hs);
        for (i, h) in hs.iter().enumerate() {
            out.push((acc[i], leaf_slots(h)));
        }
    }
    let keys = [P - 1, P - 2, 1, 0];
    let fold = window_outputs(f, &window(5), &keys, &keys).unwrap();
    out.push(([P - 1; 4], fold));
    out.push(([1, 2, 3, 4], core::array::from_fn(|i| P - 1 - i as u64)));
    out
}

#[test]
fn the_circuit_check_s_steps_are_the_spec_s_and_the_codes() {
    let cases = list(&file()["circuit_steps"]).clone();
    let inputs = circuit_inputs();
    assert_eq!(cases.len(), 13);
    assert_eq!(cases.len(), inputs.len());
    for (k, (c, (acc, slots))) in cases.iter().zip(&inputs).enumerate() {
        assert_eq!(words(&c["acc"]), *acc, "case {k}: the input");
        assert_eq!(outs(&c["slots"]), *slots, "case {k}: the input");
        assert_eq!(step(FIXED, acc, slots), words(&c["out"]), "case {k}");
    }
}

#[test]
fn the_accumulators_and_the_fold_of_a_window_are_the_spec_s() {
    for c in list(&file()["windows"]) {
        let hs = hashes(&c["hashes"]);
        let accs: Vec<Words> = list(&c["accs"]).iter().map(words).collect();
        assert_eq!(prefixes(FIXED, &hs), accs);
        assert_eq!(accumulator(FIXED, &hs), *accs.last().unwrap());
        let (vk, root) = (words(&c["program_vk"]), words(&c["root_c"]));
        let want = if c["outputs"].is_null() {
            None
        } else {
            Some(outs(&c["outputs"]))
        };
        assert_eq!(window_outputs(FIXED, &hs, &vk, &root), want);
    }
}

#[test]
fn normalize_is_the_spec_s_and_the_circuit_template_s() {
    for c in list(&file()["normalize"]) {
        let got = normalize(
            FIXED,
            &outs(&c["publics"]),
            &words(&c["free"]),
            &words(&c["program_vk"]),
            &words(&c["root_c"]),
        );
        assert_eq!(got, outs(&c["out"]));
    }
}

#[test]
fn aggregate_is_the_spec_s_and_the_circuit_template_s() {
    for c in list(&file()["aggregate"]) {
        let got = aggregate(&outs(&c["a"]), &outs(&c["b"]));
        let want = c["result"].as_str().unwrap();
        if want == "ok" {
            assert_eq!(got, Ok(outs(&c["out"])));
        } else {
            assert_eq!(got, Err(refusal(want).expect("a refusal")));
        }
    }
}

#[test]
fn check_window_is_the_spec_s() {
    for c in list(&file()["check_window"]) {
        let got = verdict(check_window(
            FIXED,
            &outs(&c["outputs"]),
            &hashes(&c["hashes"]),
            &words(&c["program_vk"]),
            &words(&c["root_c"]),
        ));
        assert_eq!(got, refusal(c["result"].as_str().unwrap()), "{}", c["name"]);
    }
}
