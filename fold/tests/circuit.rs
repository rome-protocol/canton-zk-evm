// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The in-circuit hash against the reference (`SPEC.md` section 13): `circuit/step_blake3.circom`
//! computes one step of the accumulator with the circom library's own BLAKE3 `LinearHash`, and its
//! witness, computed by ZisK's witness code, must give the reference's step on every input.
//! `tests/circuit_check.sh` builds the circuit with a ZisK install and runs this test, which is
//! ignored otherwise (`ZK_FOLD_CIRCUIT` names the program that runs the circuit).

mod common;

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use common::*;
use zk_fold::family::FIXED;
use zk_fold::*;

#[test]
#[ignore = "needs a ZisK install: run fold/tests/circuit_check.sh"]
fn the_circuit_s_step_gives_the_reference_s() {
    let program = std::env::var("ZK_FOLD_CIRCUIT").expect("ZK_FOLD_CIRCUIT names the program");
    let f = FIXED;
    let mut child = Command::new(program)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the circuit program starts");
    let cases = circuit_inputs(f);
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
