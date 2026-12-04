// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! `vectors/acc-v1.json` (`SPEC.md` section 12): the file is exactly what the reference makes,
//! and the reference gives every value in it. It holds what does not depend on the hash family;
//! the family's values are added when it is fixed. `ZK_FOLD_WRITE_VECTORS=1 cargo test --test
//! vectors` writes the file again.

mod common;

use common::{bytes32, hex, leaf};
use serde_json::{json, Value};
use zk_fold::*;

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/acc-v1.json");
const SESSION: &str = include_str!("../../prover/fixtures/session.txt");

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

fn make() -> Value {
    let leaves: Vec<[u8; 32]> = vec![
        bytes32(&session("block_hash")),
        [0u8; 32],
        [0xffu8; 32],
        core::array::from_fn(|i| i as u8),
        leaf(1),
    ];
    let key = |name: &str| {
        let hex = session(name);
        json!({"hex": hex, "words": nums(&key_words(&bytes32(&hex)).unwrap())})
    };
    let mut plans = Vec::new();
    for shape in ["chain", "balanced"] {
        for count in [2, 3, 5, 8] {
            let folds = plan(Shape::parse(shape).unwrap(), count).unwrap();
            let folds: Vec<Value> = folds
                .iter()
                .map(|f| json!([f.a.to_string(), f.b.to_string()]))
                .collect();
            plans.push(json!({"shape": shape, "count": count, "folds": folds}));
        }
    }
    json!({
        "layout": "acc-v1",
        "spec": "fold/SPEC.md",
        "family": null,
        "held": "the values that depend on the hash family (accumulators, a fold's outputs, free inputs) are added when the family is fixed (SPEC.md section 5)",
        "field": "Goldilocks, p = 2^64 - 2^32 + 1 = 18446744069414584321; every value is a canonical element written in decimal",
        "testLeaves": "leaf(i) is the SHA-256 of the ASCII text 'ostia-fold-acc-v1 leaf <i>', i in decimal",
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
        "keys": {"programVK": key("programVK"), "rootC": key("rootC")},
        "leaves": leaves.iter().map(|h| json!({"blockHash": hex(h), "slots": nums(&leaf_slots(h))})).collect::<Vec<_>>(),
        "plans": plans,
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

#[test]
fn the_reference_gives_every_value_in_the_file() {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(FILE).unwrap()).unwrap();
    assert_eq!(v["family"], Value::Null, "the family is held");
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
    for name in ["programVK", "rootC"] {
        let k = &v["keys"][name];
        assert_eq!(
            key_words(&bytes32(k["hex"].as_str().unwrap())),
            Some(words(&k["words"])),
            "{name}"
        );
    }
    for l in v["leaves"].as_array().unwrap() {
        let h = bytes32(l["blockHash"].as_str().unwrap());
        assert_eq!(leaf_slots(&h), words::<64>(&l["slots"]));
    }
    for p in v["plans"].as_array().unwrap() {
        let shape = Shape::parse(p["shape"].as_str().unwrap()).unwrap();
        let folds = plan(shape, p["count"].as_u64().unwrap() as usize).unwrap();
        let named: Vec<[String; 2]> = folds
            .iter()
            .map(|f| [f.a.to_string(), f.b.to_string()])
            .collect();
        let file: Vec<[String; 2]> = p["folds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                [
                    f[0].as_str().unwrap().to_owned(),
                    f[1].as_str().unwrap().to_owned(),
                ]
            })
            .collect();
        assert_eq!(named, file);
    }
}
