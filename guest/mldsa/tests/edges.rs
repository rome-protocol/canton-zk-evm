// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// Replays vectors/mldsa-edges.json, which formal/OstiaMldsa/Vectors.lean writes from the Lean spec: the gas at
// edge lengths and settings, unknown addresses, gas limits one short, exact and u64::MAX, and short inputs.
mod common;
use common::*;
use ostia_mldsa::{gas, run, Error, Level87, Settings};
use serde_json::Value;

fn n(v: &Value) -> u64 {
    v.as_str().unwrap().parse().unwrap()
}

fn row(v: &Value) -> (u8, Settings, u64) {
    let a = v["addr"].as_str().unwrap();
    let addr = u8::from_str_radix(a.trim_start_matches("0x"), 16).unwrap();
    let st = &v["settings"];
    let s = Settings {
        time: 0,
        base44: n(&st["base44"]),
        base65: n(&st["base65"]),
        per_word: n(&st["perWord"]),
        // "base87": null is a setting with no ML-DSA-87
        l87: st["base87"].as_str().map(|b| Level87 {
            time87: 0,
            base87: b.parse().unwrap(),
        }),
    };
    (addr, s, n(&v["len"]))
}

fn edges() -> Value {
    serde_json::from_str(include_str!("../vectors/mldsa-edges.json")).unwrap()
}

#[test]
fn gas_at_every_edge_row() {
    let doc = edges();
    let rows = doc["gas"].as_array().unwrap();
    assert!(rows.len() >= 350);
    for (i, v) in rows.iter().enumerate() {
        let (addr, s, len) = row(v);
        let len = usize::try_from(len).unwrap();
        assert_eq!(gas(addr, &s, len), n(&v["gas"]), "gas row {i}: {v}");
    }
}

#[test]
fn run_at_every_edge_row() {
    let doc = edges();
    let rows = doc["run"].as_array().unwrap();
    assert!(rows.len() >= 150);
    for (i, v) in rows.iter().enumerate() {
        let (addr, s, len) = row(v);
        let input = vec![0u8; usize::try_from(len).unwrap()];
        let got = run(addr, &s, &input, n(&v["gasLimit"]));
        match v["result"].as_str().unwrap() {
            "UnknownAddress" => assert_eq!(got, Err(Error::UnknownAddress), "run row {i}: {v}"),
            "OutOfGas" => assert_eq!(got, Err(Error::OutOfGas), "run row {i}: {v}"),
            "ok" => {
                let (used, out) = got.unwrap_or_else(|e| panic!("run row {i}: {e:?} {v}"));
                assert_eq!(used, n(&v["gas"]), "run row {i}: {v}");
                match v["output"].as_str().unwrap() {
                    "word0or1" => assert!(out[..31] == [0; 31] && out[31] <= 1, "run row {i}: {v}"),
                    w => assert_eq!(hex(&out), w, "run row {i}: {v}"),
                }
            }
            r => panic!("run row {i}: unknown result {r}"),
        }
    }
}
