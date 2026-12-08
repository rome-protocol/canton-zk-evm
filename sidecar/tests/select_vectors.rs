// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Replays vectors/select.json, which formal/OstiaSelect/Vectors.lean writes from the Lean spec: which key lists are accepted, the
//! key a proof's pins take and what the block's number says of it, the key a window of blocks takes, and what a proof's first public
//! value makes of it. The same file is checked by `formal/check.sh` against the spec, so the code, the proof and these rows agree.

use serde_json::Value;
use zk_sidecar::select::{
    check_keys, covered_by, fold_gate, leaf_gate, pinned, range_check, select_fold, Class,
    FoldRefusal, Gate, Key, Kind, RangeVerdict, Release,
};
use zk_sidecar::Config;

fn doc() -> Value {
    serde_json::from_str(include_str!("../vectors/select.json")).unwrap()
}

fn num(v: &Value) -> i64 {
    v.as_i64().unwrap()
}

fn big(v: &Value) -> u64 {
    v.as_u64().unwrap()
}

fn key(row: &Value) -> Key {
    let r = row.as_array().unwrap();
    let byte = |i: usize| [big(&r[i]) as u8; 32];
    Key {
        program_vk: byte(0),
        root_c: byte(1),
        release: match big(&r[2]) {
            0 => Release::V1_3_1,
            1 => Release::V1_3_2,
            _ => Release::V1_4_0,
        },
        kind: match big(&r[3]) {
            0 => Kind::Plonk,
            1 => Kind::Stark,
            _ => Kind::Fold { fold_root: byte(4) },
        },
        first_block: big(&r[5]),
        until_block: r[6].as_u64(),
    }
}

fn lists(d: &Value) -> Vec<(Vec<Key>, bool)> {
    d["lists"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            (
                l["keys"].as_array().unwrap().iter().map(key).collect(),
                l["valid"].as_bool().unwrap(),
            )
        })
        .collect()
}

fn class(n: i64) -> Class {
    if n == 0 {
        Class::Plonk
    } else {
        Class::Stark
    }
}

#[test]
fn lists_are_accepted_as_the_spec_says() {
    let d = doc();
    let all = lists(&d);
    assert!(all.len() >= 100);
    let valid = all.iter().filter(|l| l.1).count();
    assert!(
        valid >= 20 && valid < all.len(),
        "valid {valid} of {}",
        all.len()
    );
    for (i, (keys, valid)) in all.iter().enumerate() {
        assert_eq!(check_keys(keys).is_ok(), *valid, "list {i}: {keys:?}");
        assert_eq!(
            Config::with_keys(keys.clone()).is_ok(),
            *valid,
            "list {i} through with_keys: {keys:?}"
        );
    }
}

#[test]
fn the_key_a_proof_is_accepted_under_is_the_one_the_spec_says() {
    let d = doc();
    let all = lists(&d);
    let rows = d["select"].as_array().unwrap();
    assert!(rows.len() >= 500);
    for r in rows {
        let r = r.as_array().unwrap();
        let (keys, valid) = &all[num(&r[0]) as usize];
        assert!(*valid);
        let (c, vk, root, n) = (
            class(num(&r[1])),
            [big(&r[2]) as u8; 32],
            [big(&r[3]) as u8; 32],
            big(&r[4]),
        );
        let got = pinned(keys, c, &vk, &root);
        assert_eq!(got.map_or(-1, |i| i as i64), num(&r[5]), "{r:?}");
        assert_eq!(covered_by(keys, Class::Stark, n), num(&r[6]) == 1, "{r:?}");
        assert_eq!(covered_by(keys, Class::Plonk, n), num(&r[7]) == 1, "{r:?}");
        let verdict = got.map_or(-1, |i| {
            let other = if c == Class::Plonk {
                Class::Stark
            } else {
                Class::Plonk
            };
            match range_check(keys, &keys[i], other, n) {
                RangeVerdict::Covered => 0,
                RangeVerdict::InOther => 1,
                RangeVerdict::NotValid => 2,
            }
        });
        assert_eq!(verdict, num(&r[8]), "{r:?}");
    }
}

#[test]
fn the_key_a_window_of_blocks_takes_is_the_one_the_spec_says() {
    let d = doc();
    let all = lists(&d);
    let rows = d["fold"].as_array().unwrap();
    assert!(rows.len() >= 300);
    let mut seen = [0usize; 3];
    for r in rows {
        let r = r.as_array().unwrap();
        let (keys, valid) = &all[num(&r[0]) as usize];
        assert!(*valid);
        let (fr, vk, root) = (
            [big(&r[1]) as u8; 32],
            [big(&r[2]) as u8; 32],
            [big(&r[3]) as u8; 32],
        );
        let got = match select_fold(keys, &fr, &vk, &root, big(&r[4]), big(&r[5])) {
            Ok(i) => i as i64,
            Err(FoldRefusal::NoKey) => -1,
            Err(FoldRefusal::CrossesSwitch) => -2,
        };
        assert_eq!(got, num(&r[6]), "{r:?}");
        seen[if got >= 0 { 0 } else { (-got) as usize }] += 1;
    }
    // A window that is taken, one with no key and one that crosses a switch are each in the file.
    assert!(seen.iter().all(|&n| n > 0), "{seen:?}");
}

#[test]
fn a_fold_and_a_block_proof_are_told_apart_as_the_spec_says() {
    let d = doc();
    let rows = d["gates"].as_array().unwrap();
    assert!(rows.len() >= 20);
    let code = |g: Gate| match g {
        Gate::Go => 0,
        Gate::WrongKind => 1,
        Gate::NotVerified => 2,
    };
    for r in rows {
        let r = r.as_array().unwrap();
        let first = r[2]
            .as_i64()
            .filter(|&n| n >= 0)
            .map(|n| n as u64)
            .or_else(|| r[2].as_u64());
        // ZisK's flag of a block proof (`IS_VADCOP_FINAL_PROOF`) is 1.
        assert_eq!(
            code(leaf_gate(num(&r[0]) == 1, num(&r[1]) == 1, first, 1)),
            num(&r[3]),
            "{r:?}"
        );
        assert_eq!(
            code(fold_gate(num(&r[0]) == 1, num(&r[1]) == 1, first, 1)),
            num(&r[4]),
            "{r:?}"
        );
    }
}
