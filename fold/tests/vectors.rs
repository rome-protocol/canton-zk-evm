// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! `vectors/acc-v1.json` (`SPEC.md` section 12): the file is exactly what the reference makes, the
//! reference gives every value in it, and its hashed values are `SPEC.md` section 5's BLAKE3
//! computed apart from ZisK's code. `ZK_FOLD_WRITE_VECTORS=1 cargo test --test vectors` writes the
//! file again.

mod common;

use common::{bytes32, hex, leaf, spec_h, window, PVK, ROOT};
use serde_json::{json, Value};
use zk_fold::family::FIXED;
use zk_fold::*;

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/acc-v1.json");
const SESSION: &str = include_str!("../../prover/fixtures/session.txt");

/// The window sizes whose fold outputs the file gives.
const WINDOWS: [usize; 4] = [2, 3, 8, 600];

fn session(key: &str) -> String {
    let value = SESSION
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{key}=")))
        .unwrap_or_else(|| panic!("{key} is in session.txt"));
    value.trim_start_matches("0x").to_owned()
}

fn nums(xs: &[u64]) -> Value {
    Value::Array(xs.iter().map(|x| Value::String(x.to_string())).collect())
}

fn range(r: core::ops::Range<usize>) -> Value {
    json!([r.start, r.end])
}

/// The five leaves of the file: block 1 of this chain, all zeros, all 0xff, the bytes 0 to 31,
/// and test leaf 1.
fn five_leaves() -> Vec<[u8; 32]> {
    vec![
        bytes32(&session("block_hash")),
        [0u8; 32],
        [0xffu8; 32],
        core::array::from_fn(|i| i as u8),
        leaf(1),
    ]
}

fn make() -> Value {
    let f = FIXED;
    let key = |w: &Words| json!({"hex": hex(&key_bytes(w)), "words": nums(w)});
    let leaves: Vec<Value> = five_leaves()
        .iter()
        .map(|h| {
            let slots = leaf_slots(h);
            json!({"blockHash": hex(h), "slots": nums(&slots), "stepFromStart": nums(&step(f, &ACC_0, &slots))})
        })
        .collect();
    let accumulators =
        |hs: &[[u8; 32]]| Value::Array(prefixes(f, hs).iter().map(|a| nums(a)).collect());
    let windows: Vec<Value> = WINDOWS
        .iter()
        .map(|&n| json!({"count": n, "outputs": nums(&window_outputs(f, &window(n), &PVK, &ROOT).unwrap())}))
        .collect();
    let mut plans = Vec::new();
    for shape in ["chain", "balanced"] {
        for count in [2, 3, 5, 8] {
            let acc = prefixes(f, &window(count));
            let folds: Vec<Value> = plan(Shape::parse(shape).unwrap(), count)
                .unwrap()
                .iter()
                .map(|fold| {
                    json!({
                        "a": fold.a.to_string(),
                        "b": fold.b.to_string(),
                        "freeInputsA": nums(&free_inputs(&acc, fold.a)),
                        "freeInputsB": nums(&free_inputs(&acc, fold.b)),
                        "first": fold.first,
                        "last": fold.last,
                        "accIn": nums(&acc[fold.first - 1]),
                        "accOut": nums(&acc[fold.last]),
                    })
                })
                .collect();
            plans.push(json!({"shape": shape, "count": count, "folds": folds}));
        }
    }
    json!({
        "layout": "acc-v1",
        "spec": "fold/SPEC.md",
        "family": f.name(),
        "hash": "H(x_1 .. x_m): each element's canonical value as 8 little-endian bytes; BLAKE3-256 of those 8m bytes; the digest as four little-endian u64 words; each word at or above p less p (SPEC.md section 5)",
        "field": "Goldilocks, p = 2^64 - 2^32 + 1 = 18446744069414584321; every value is a canonical element written in decimal",
        "testLeaves": "leaf(i) is the SHA-256 of the ASCII text 'ostia-fold-acc-v1 leaf <i>', i in decimal",
        "keys": {
            "programVK": key(&PVK),
            "programVKIs": "a test value: the SHA-256 of the ASCII text 'ostia-fold-acc-v1 programVK', not the guest's program key",
            "rootC": key(&ROOT),
            "rootCIs": "the root of the release's BLAKE3 final circuit, VADCOP_FINAL_VK_BLAKE3 of ZisK's verifier at the pinned commit",
        },
        "outputs": {
            "accIn": range(ACC_IN),
            "accOut": range(ACC_OUT),
            "count": COUNT,
            "programVK": range(PROGRAM_VK),
            "rootC": range(ROOT_C),
            "nPublicsAgg": N_PUBLICS_AGG,
        },
        "freeInputs": FREE_INPUTS,
        "stepInput": STEP_INPUT,
        "minLeaves": MIN_LEAVES,
        "leaves": leaves,
        "accumulators": {
            "theFiveLeaves": accumulators(&five_leaves()),
            "testLeaves1To8": accumulators(&window(8)),
        },
        "windows": windows,
        "windowsAre": "the fold of test leaves 1 to count under the keys above: its 64 outputs",
        "plans": plans,
        "plansAre": "the folds of a window of test leaves 1 to count: each fold's operands and their free inputs, and the accumulators before and after its range",
    })
}

/// JSON with two-space indents and every array of plain values on one line.
fn format(v: &Value, indent: usize) -> String {
    let pad = "  ".repeat(indent + 1);
    let end = "  ".repeat(indent);
    match v {
        Value::Array(xs) if xs.iter().all(|x| !x.is_array() && !x.is_object()) => {
            format!(
                "[{}]",
                xs.iter()
                    .map(|x| x.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
        Value::Array(xs) => {
            let items: Vec<String> = xs
                .iter()
                .map(|x| format!("{pad}{}", format(x, indent + 1)))
                .collect();
            format!("[\n{}\n{end}]", items.join(",\n"))
        }
        Value::Object(m) => {
            let items: Vec<String> = m
                .iter()
                .map(|(k, x)| {
                    format!(
                        "{pad}{}: {}",
                        Value::String(k.clone()),
                        format(x, indent + 1)
                    )
                })
                .collect();
            format!("{{\n{}\n{end}}}", items.join(",\n"))
        }
        _ => v.to_string(),
    }
}

fn file() -> Value {
    serde_json::from_str(&std::fs::read_to_string(FILE).unwrap()).unwrap()
}

#[test]
fn the_vectors_file_is_what_the_reference_makes() {
    let made = format(&make(), 0) + "\n";
    if std::env::var_os("ZK_FOLD_WRITE_VECTORS").is_some() {
        std::fs::write(FILE, &made).unwrap();
    }
    let file = std::fs::read_to_string(FILE).expect("vectors/acc-v1.json exists");
    assert!(
        file == made,
        "vectors/acc-v1.json differs from what the reference makes"
    );
}

fn words<const N: usize>(v: &Value) -> [u64; N] {
    let xs: Vec<u64> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().parse().unwrap())
        .collect();
    xs.try_into().unwrap()
}

fn chain_of(v: &Value) -> Vec<Words> {
    v.as_array().unwrap().iter().map(words::<4>).collect()
}

#[test]
fn the_reference_gives_every_value_in_the_file() {
    let v = file();
    let f = FIXED;
    assert_eq!(v["family"], "blake3");
    let at = |name: &str| {
        v["outputs"][name]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_u64().unwrap() as usize)
            .collect::<Vec<_>>()
    };
    assert_eq!(at("accIn"), [ACC_IN.start, ACC_IN.end]);
    assert_eq!(at("accOut"), [ACC_OUT.start, ACC_OUT.end]);
    assert_eq!(at("programVK"), [PROGRAM_VK.start, PROGRAM_VK.end]);
    assert_eq!(at("rootC"), [ROOT_C.start, ROOT_C.end]);
    assert_eq!(v["outputs"]["count"], COUNT);
    assert_eq!(v["outputs"]["nPublicsAgg"], N_PUBLICS_AGG);
    assert_eq!(v["freeInputs"], FREE_INPUTS);
    assert_eq!(v["stepInput"], STEP_INPUT);
    let key = |name: &str| {
        let k = &v["keys"][name];
        let w = words::<4>(&k["words"]);
        assert_eq!(
            key_words(&bytes32(k["hex"].as_str().unwrap())),
            Some(w),
            "{name}"
        );
        w
    };
    let (pvk, root) = (key("programVK"), key("rootC"));
    let mut hs = Vec::new();
    for l in v["leaves"].as_array().unwrap() {
        let h = bytes32(l["blockHash"].as_str().unwrap());
        assert_eq!(leaf_slots(&h), words::<64>(&l["slots"]));
        assert_eq!(
            step(f, &ACC_0, &leaf_slots(&h)),
            words::<4>(&l["stepFromStart"])
        );
        hs.push(h);
    }
    assert_eq!(
        prefixes(f, &hs),
        chain_of(&v["accumulators"]["theFiveLeaves"])
    );
    assert_eq!(
        prefixes(f, &window(8)),
        chain_of(&v["accumulators"]["testLeaves1To8"])
    );
    for w in v["windows"].as_array().unwrap() {
        let n = w["count"].as_u64().unwrap() as usize;
        let out = words::<64>(&w["outputs"]);
        assert_eq!(Some(out), window_outputs(f, &window(n), &pvk, &root), "{n}");
        assert_eq!(
            check_window(f, &out, &window(n), &pvk, &root),
            Ok(()),
            "{n}"
        );
    }
    for p in v["plans"].as_array().unwrap() {
        let shape = Shape::parse(p["shape"].as_str().unwrap()).unwrap();
        let count = p["count"].as_u64().unwrap() as usize;
        let acc = prefixes(f, &window(count));
        let folds = plan(shape, count).unwrap();
        let file = p["folds"].as_array().unwrap();
        assert_eq!(folds.len(), file.len());
        for (fold, x) in folds.iter().zip(file) {
            assert_eq!(fold.a.to_string(), x["a"]);
            assert_eq!(fold.b.to_string(), x["b"]);
            assert_eq!(free_inputs(&acc, fold.a), words::<4>(&x["freeInputsA"]));
            assert_eq!(free_inputs(&acc, fold.b), words::<4>(&x["freeInputsB"]));
            assert_eq!(fold.first, x["first"].as_u64().unwrap() as usize);
            assert_eq!(fold.last, x["last"].as_u64().unwrap() as usize);
            assert_eq!(acc[fold.first - 1], words::<4>(&x["accIn"]));
            assert_eq!(acc[fold.last], words::<4>(&x["accOut"]));
        }
    }
}

/// Every hashed value in the file, recomputed from the file's own inputs with `SPEC.md` section
/// 5's definition and BLAKE3's own crate, none of ZisK's code and none of this crate's hashing.
#[test]
fn the_file_s_hashes_are_the_spec_s_blake3() {
    let v = file();
    let step = |acc: &Words, slots: &[u64; 64]| {
        let mut input = acc.to_vec();
        input.extend_from_slice(slots);
        spec_h(&input)
    };
    let chain = |slots: &[[u64; 64]]| {
        let mut acc = vec![[0u64; 4]];
        for s in slots {
            acc.push(step(acc.last().unwrap(), s));
        }
        acc
    };
    let mut five = Vec::new();
    for l in v["leaves"].as_array().unwrap() {
        let slots = words::<64>(&l["slots"]);
        assert_eq!(step(&[0; 4], &slots), words::<4>(&l["stepFromStart"]));
        five.push(slots);
    }
    assert_eq!(chain(&five), chain_of(&v["accumulators"]["theFiveLeaves"]));
    let test_slots: Vec<[u64; 64]> = window(600).iter().map(leaf_slots).collect();
    let acc600 = chain(&test_slots);
    assert_eq!(
        acc600[..=8].to_vec(),
        chain_of(&v["accumulators"]["testLeaves1To8"])
    );
    for w in v["windows"].as_array().unwrap() {
        let n = w["count"].as_u64().unwrap() as usize;
        let out = words::<64>(&w["outputs"]);
        assert_eq!(out[ACC_OUT], acc600[n], "{n}");
    }
    for p in v["plans"].as_array().unwrap() {
        for x in p["folds"].as_array().unwrap() {
            let (first, last) = (
                x["first"].as_u64().unwrap() as usize,
                x["last"].as_u64().unwrap() as usize,
            );
            assert_eq!(words::<4>(&x["accIn"]), acc600[first - 1]);
            assert_eq!(words::<4>(&x["accOut"]), acc600[last]);
        }
    }
}
