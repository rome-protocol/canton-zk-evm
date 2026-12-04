// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! A candidate family's in-circuit hash against the reference (`SPEC.md` section 13):
//! `circuit/step_<family>.circom` computes one step of the accumulator with the circom library's
//! own `LinearHash` of that family, and its witness, computed by ZisK's witness code, must give the
//! reference's step with the same family on every input. `tests/circuit_check.sh` builds the
//! circuit with a ZisK install and runs this test, which is ignored otherwise (`ZK_FOLD_CIRCUIT`
//! names the program that runs the circuit, `ZK_FOLD_FAMILY` the family).

mod common;

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use common::*;
use zk_fold::*;

/// Every step of the test windows, and steps over values a leaf never carries (a fold's
/// outputs, elements near p), which the circuit hashes as well (`SPEC.md` section 7).
fn inputs(f: &dyn Family) -> Vec<(Words, Outputs)> {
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
#[ignore = "needs a ZisK install: run fold/tests/circuit_check.sh"]
fn the_circuit_s_step_gives_the_reference_s() {
    let program = std::env::var("ZK_FOLD_CIRCUIT").expect("ZK_FOLD_CIRCUIT names the program");
    let f = candidate(&std::env::var("ZK_FOLD_FAMILY").expect("ZK_FOLD_FAMILY names the family"));
    let mut child = Command::new(program)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the circuit program starts");
    let cases = inputs(f);
    {
        let mut stdin = child.stdin.take().unwrap();
        for (prev, slots) in &cases {
            let line: Vec<String> = prev
                .iter()
                .chain(slots.iter())
                .map(u64::to_string)
                .collect();
            writeln!(stdin, "{}", line.join(" ")).unwrap();
        }
    }
    let lines: Vec<String> = BufReader::new(child.stdout.take().unwrap())
        .lines()
        .map(Result::unwrap)
        .collect();
    assert!(
        child.wait().unwrap().success(),
        "the circuit program failed"
    );
    assert_eq!(lines.len(), cases.len(), "one line out for each line in");
    for (k, ((prev, slots), line)) in cases.iter().zip(&lines).enumerate() {
        let got: Vec<u64> = line
            .split_whitespace()
            .map(|x| x.parse().unwrap())
            .collect();
        assert_eq!(got, step(f, prev, slots), "case {k}");
    }
    eprintln!(
        "the {} circuit agreed with the reference on {} cases",
        f.name(),
        cases.len()
    );
}
