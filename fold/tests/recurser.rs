// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! ZisK's recurser circuit with the fold's two templates (`SPEC.md` section 8), on the CPU.
//!
//! The circuit is the recurser's own, rendered from its template at the pinned commit as its setup
//! renders it (`tests/circuit/render`), with the fold's `circuits/` and allow-list, and a stand-in
//! for its two STARK verifiers, as ZisK's own compile test has them: each stand-in takes only the
//! proof's 69 public values and the root it would check the proof under, so everything the
//! recurser and the fold's templates add around the verifiers is checked here, and the verifiers
//! themselves on a GPU with real proofs (`tests/real_fold.rs`). It is compiled with ZisK's circom
//! and run by ZisK's witness code. `tests/recurser_check.sh` builds it and runs these tests, which
//! are ignored otherwise (`ZK_FOLD_RECURSER` names the program that runs it).
//!
//! A case is refused when the witness fails a constraint whose values the inputs fix, so no
//! witness satisfies it: every refusal here is of that kind, and each test names the constraint
//! (`ZK_FOLD_RECURSER_CIRCUIT` is the circuit, so the line the witness code names can be read).

mod common;

use std::io::Write;
use std::process::{Command, Stdio};

use common::*;
use zk_fold::family::FIXED;
use zk_fold::*;

const FOLD_PINS: &str = include_str!("../PINS");
const VECTORS: &str = include_str!("../vectors/acc-v1.json");

fn pin(key: &str) -> Words {
    let value = FOLD_PINS
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{key}=")))
        .unwrap_or_else(|| panic!("{key} is in fold/PINS"));
    key_words(&bytes32(value)).unwrap_or_else(|| panic!("{key} has a field form"))
}

/// The key on the circuit's allow-list and the root it checks a leaf under.
fn program() -> Words {
    pin("FOLD_PROGRAM_VK")
}

fn root() -> Words {
    pin("FOLD_LEAF_ROOT_C")
}

/// The vectors' outputs of the fold of test leaves 1 to `n` (`SPEC.md` section 12), with the
/// circuit's program key in place of the vectors' test value, which the accumulator does not use.
fn vector_outputs(n: usize) -> Outputs {
    let v: serde_json::Value = serde_json::from_str(VECTORS).unwrap();
    let w = v["windows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["count"] == n)
        .unwrap_or_else(|| panic!("the vectors hold a window of {n}"));
    let mut out: Outputs =
        core::array::from_fn(|i| w["outputs"][i].as_str().unwrap().parse().unwrap());
    out[PROGRAM_VK].copy_from_slice(&program());
    out
}

/// The recursion domain the prover gives a fold of two leaves (`rootCRecurserAgg`). The circuit
/// takes it as an input; the verifier checks it against the fold root (`SPEC.md` section 9).
const DOMAIN: Words = [11, 22, 33, 44];

/// One proof as the circuit takes it: the public values its verifier gives the circuit (the flag,
/// the key, the 64 outputs) and its four free inputs.
#[derive(Clone, Debug)]
struct Proof {
    flag: u64,
    vk: Words,
    outputs: Outputs,
    free: Words,
}

/// Leaf `i` (from 1) of the window `hs`, given the accumulator before it.
fn leaf_of(hs: &[[u8; 32]], acc: &[Words], i: usize) -> Proof {
    Proof {
        flag: 1,
        vk: program(),
        outputs: leaf_slots(&hs[i - 1]),
        free: acc[i - 1],
    }
}

/// A fold with these outputs, of the domain `DOMAIN`, with zero free inputs.
fn fold_of(outputs: Outputs) -> Proof {
    Proof {
        flag: 0,
        vk: DOMAIN,
        outputs,
        free: [0; 4],
    }
}

/// What a proof's outputs are to `AggregatePublics`: a leaf's normalized, a fold's as they are.
fn seen(p: &Proof) -> Outputs {
    if p.flag == 1 {
        normalize(FIXED, &p.outputs, &p.free, &program(), &root())
    } else {
        p.outputs
    }
}

/// The 69 public values of the fold of `a` and `b`, as the reference has them: flag 0, the domain
/// the recurser gives it, then `aggregate` of the two (`SPEC.md` sections 7 and 8).
fn expected(a: &Proof, b: &Proof) -> Vec<u64> {
    let vk = match (a.flag, b.flag) {
        (1, 1) => DOMAIN,
        (0, _) => a.vk,
        _ => b.vk,
    };
    let out = aggregate(&seen(a), &seen(b)).expect("the reference folds them");
    let mut v = vec![0];
    v.extend(vk);
    v.extend(out);
    v
}

/// The circuit's inputs in its declaration order: A's 69 public values, B's, A's free inputs, B's,
/// then the domain.
fn line(a: &Proof, b: &Proof) -> String {
    let mut v: Vec<u64> = Vec::with_capacity(150);
    for p in [a, b] {
        v.push(p.flag);
        v.extend(p.vk);
        v.extend(p.outputs);
    }
    v.extend(a.free);
    v.extend(b.free);
    v.extend(DOMAIN);
    v.iter().map(u64::to_string).collect::<Vec<_>>().join(" ")
}

/// The circuit's 69 public values for `a` then `b`, or `Err` with what the witness code said when
/// it refused them.
fn fold(a: &Proof, b: &Proof) -> Result<Vec<u64>, String> {
    let program = std::env::var("ZK_FOLD_RECURSER").expect("ZK_FOLD_RECURSER names the program");
    let mut child = Command::new(program)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the circuit program starts");
    writeln!(child.stdin.take().unwrap(), "{}", line(a, b)).unwrap();
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "the circuit program failed: {stderr}");
    // The last line is the result; the witness code may print what it found before it.
    let lines: Vec<&str> = stdout.lines().filter(|l| !l.trim().is_empty()).collect();
    let (last, said) = lines.split_last().expect("a line out");
    if last.trim() == "refused" {
        return Err(format!("{}\n{stderr}", said.join("\n")));
    }
    let v: Vec<u64> = last
        .split_whitespace()
        .map(|x| x.parse().unwrap())
        .collect();
    assert_eq!(v.len(), 69, "69 public values");
    Ok(v)
}

/// The constraints a refusal can name, by the text of their line in the circuit.
const FLAG_A: &str = "isFinalA * (1 - isFinalA) === 0;";
const FLAG_B: &str = "isFinalB * (1 - isFinalB) === 0;";
const LISTED_A: &str = "isFinalA * (1 - isRegisteredProgramA) === 0;";
const LISTED_B: &str = "isFinalB * (1 - isRegisteredProgramB) === 0;";
const ONE_DOMAIN: &str = "bothAggregated * (programVK_A[i] - programVK_B[i]) === 0;";
const JOINS: &str = "a_publics[4 + i] === b_publics[i];";
const SAME_PROGRAM: &str = "a_publics[9 + i] === b_publics[9 + i];";
const SAME_ROOT: &str = "a_publics[13 + i] === b_publics[13 + i];";

/// `a` then `b` is refused by the constraint whose line reads `constraint`: the witness code names
/// the line it failed at, and `ZK_FOLD_RECURSER_CIRCUIT` is the circuit it was compiled from.
fn refused(a: &Proof, b: &Proof, what: &str, constraint: &str) {
    let why = match fold(a, b) {
        Ok(_) => panic!("{what}: the circuit took it"),
        Err(why) => why,
    };
    let line: usize = why
        .split("line ")
        .nth(1)
        .and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next())
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("{what}: the refusal names no line: {why}"));
    let circuit = std::env::var("ZK_FOLD_RECURSER_CIRCUIT")
        .expect("ZK_FOLD_RECURSER_CIRCUIT names the circuit");
    let text = std::fs::read_to_string(circuit).unwrap();
    let at = text.lines().nth(line - 1).unwrap_or_default().trim();
    assert_eq!(at, constraint, "{what}: refused at line {line}");
    eprintln!("{what}: refused by {constraint}");
}

fn outputs_of(v: &[u64]) -> Outputs {
    core::array::from_fn(|i| v[5 + i])
}

#[test]
#[ignore = "needs ZisK's circom and witness code: run fold/tests/recurser_check.sh"]
fn windows_of_2_3_and_8_leaves_fold_to_the_reference_in_both_shapes() {
    for n in [2, 3, 8] {
        let hs = window(n);
        let acc = prefixes(FIXED, &hs);
        for shape in [Shape::Chain, Shape::Balanced] {
            let folds = plan(shape, n).unwrap();
            let mut made: Vec<Proof> = Vec::new();
            for (k, f) in folds.iter().enumerate() {
                let op = |o: Operand| match o {
                    Operand::Leaf(i) => leaf_of(&hs, &acc, i),
                    Operand::Fold(j) => made[j - 1].clone(),
                };
                let (a, b) = (op(f.a), op(f.b));
                let got =
                    fold(&a, &b).unwrap_or_else(|e| panic!("{shape:?} {n} fold {}: {e}", k + 1));
                assert_eq!(got, expected(&a, &b), "{shape:?} {n} fold {}", k + 1);
                // Each fold covers its range, at least two leaves: two non-null children.
                assert_eq!(got[5 + COUNT], (f.last - f.first + 1) as u64);
                assert!(got[5 + COUNT] >= 2);
                assert_eq!(got[0], 0, "a fold's flag");
                let mut p = fold_of(outputs_of(&got));
                p.vk = [got[1], got[2], got[3], got[4]];
                made.push(p);
            }
            let last = &made[folds.len() - 1];
            assert_eq!(last.vk, DOMAIN, "{shape:?} {n}: the domain");
            assert_eq!(
                Some(last.outputs),
                window_outputs(FIXED, &hs, &program(), &root()),
                "{shape:?} {n}"
            );
            assert_eq!(
                check_window(FIXED, &last.outputs, &hs, &program(), &root()),
                Ok(()),
                "{shape:?} {n}"
            );
            assert_eq!(
                last.outputs,
                vector_outputs(n),
                "{shape:?} {n}: the vectors"
            );
        }
    }
}

#[test]
#[ignore = "needs ZisK's circom and witness code: run fold/tests/recurser_check.sh"]
fn a_leaf_whose_program_key_is_not_on_the_allow_list_is_refused() {
    let hs = window(2);
    let acc = prefixes(FIXED, &hs);
    let (a, b) = (leaf_of(&hs, &acc, 1), leaf_of(&hs, &acc, 2));
    assert!(fold(&a, &b).is_ok());
    for w in 0..4 {
        let mut x = a.clone();
        x.vk[w] ^= 1;
        refused(&x, &b, &format!("A's program key, word {w}"), LISTED_A);
        let mut y = b.clone();
        y.vk[w] ^= 1;
        refused(&a, &y, &format!("B's program key, word {w}"), LISTED_B);
    }
}

#[test]
#[ignore = "needs ZisK's circom and witness code: run fold/tests/recurser_check.sh"]
fn a_fold_does_not_pass_for_a_leaf() {
    let hs = window(3);
    let acc = prefixes(FIXED, &hs);
    let f12 = fold_of(window_outputs(FIXED, &hs[..2], &program(), &root()).unwrap());
    let l3 = leaf_of(&hs, &acc, 3);
    assert!(fold(&f12, &l3).is_ok());
    // The same fold with the leaf's flag: its key, the domain, is not on the allow-list.
    let mut as_leaf = f12.clone();
    as_leaf.flag = 1;
    refused(&as_leaf, &l3, "a fold flagged as a leaf, as A", LISTED_A);
    let l1 = leaf_of(&hs, &acc, 1);
    refused(&l1, &as_leaf, "a fold flagged as a leaf, as B", LISTED_B);
    // Even with the program key as its key, its outputs would be normalized as a leaf's, so the
    // fold's statement would not reach the result: and it is checked as a leaf, under the
    // release's root, which a fold does not verify under (tests/real_fold.rs).
}

#[test]
#[ignore = "needs ZisK's circom and witness code: run fold/tests/recurser_check.sh"]
fn a_leaf_does_not_pass_for_a_fold() {
    let hs = window(3);
    let acc = prefixes(FIXED, &hs);
    let mut l1 = leaf_of(&hs, &acc, 1);
    l1.flag = 0;
    let end: Words = l1.outputs[ACC_OUT].try_into().unwrap();
    // Beside a leaf: its raw slots are not a fold's outputs, so it does not join the next leaf,
    // and where a fold has its program key and root it has zeros.
    let l2 = leaf_of(&hs, &acc, 2);
    refused(&l1, &l2, "a leaf flagged as a fold, beside a leaf", JOINS);
    let mut joined = l2.clone();
    joined.free = end;
    refused(
        &l1,
        &joined,
        "the same, the next leaf joined to it",
        SAME_PROGRAM,
    );
    // Beside a fold that joins it: the two must declare one domain, and the leaf's key is the
    // program key, not a fold's domain.
    let mut f = fold_of([0; 64]);
    f.outputs[ACC_IN].copy_from_slice(&end);
    refused(
        &l1,
        &f,
        "a leaf flagged as a fold, beside a fold",
        ONE_DOMAIN,
    );
    // Two leaves flagged as folds whose slots happen to join: the result declares the program key
    // as its domain, which is not the fold root, so the verifier refuses it (SPEC.md section 9,
    // check 1), and each is checked under the program key as a root, which a leaf does not
    // verify under (tests/real_fold.rs).
    let mut y = leaf_of(&hs, &acc, 2);
    y.flag = 0;
    y.outputs[ACC_IN].copy_from_slice(&end);
    let got = fold(&l1, &y).expect("the circuit alone takes it");
    assert_eq!(&got[1..5], &program()[..], "it declares the program key");
    assert_ne!(&got[1..5], &DOMAIN[..]);
}

#[test]
#[ignore = "needs ZisK's circom and witness code: run fold/tests/recurser_check.sh"]
fn a_flag_other_than_0_or_1_is_refused() {
    let hs = window(2);
    let acc = prefixes(FIXED, &hs);
    let (a, b) = (leaf_of(&hs, &acc, 1), leaf_of(&hs, &acc, 2));
    for flag in [2, P - 1] {
        let mut x = a.clone();
        x.flag = flag;
        refused(&x, &b, &format!("A's flag {flag}"), FLAG_A);
        let mut y = b.clone();
        y.flag = flag;
        refused(&a, &y, &format!("B's flag {flag}"), FLAG_B);
    }
}

#[test]
#[ignore = "needs ZisK's circom and witness code: run fold/tests/recurser_check.sh"]
fn two_folds_of_different_domains_are_refused() {
    let hs = window(4);
    let acc = prefixes(FIXED, &hs);
    let part = |i: usize, j: usize| {
        fold_of(aggregate(&seen(&leaf_of(&hs, &acc, i)), &seen(&leaf_of(&hs, &acc, j))).unwrap())
    };
    let (a, b) = (part(1, 2), part(3, 4));
    assert_eq!(fold(&a, &b), Ok(expected(&a, &b)));
    for w in 0..4 {
        let mut y = b.clone();
        y.vk[w] ^= 1;
        refused(&a, &y, &format!("B's domain, word {w}"), ONE_DOMAIN);
    }
}

#[test]
#[ignore = "needs ZisK's circom and witness code: run fold/tests/recurser_check.sh"]
fn parts_that_do_not_join_are_refused() {
    let hs = window(5);
    let acc = prefixes(FIXED, &hs);
    let (l1, l2) = (leaf_of(&hs, &acc, 1), leaf_of(&hs, &acc, 2));
    // A leaf given another accumulator than the one before it.
    for w in 0..4 {
        let mut y = l2.clone();
        y.free[w] ^= 1;
        refused(&l1, &y, &format!("leaf 2's free input, word {w}"), JOINS);
    }
    // A skipped leaf, and the parts in the wrong order.
    refused(&l1, &leaf_of(&hs, &acc, 3), "leaf 1 then leaf 3", JOINS);
    refused(&l2, &l1, "leaf 2 then leaf 1", JOINS);
    let part = |i: usize, j: usize| {
        fold_of(aggregate(&seen(&leaf_of(&hs, &acc, i)), &seen(&leaf_of(&hs, &acc, j))).unwrap())
    };
    refused(&part(1, 2), &part(4, 5), "leaves 1-2 then 4-5", JOINS);
    // Two parts that join but name another program key or root, any word.
    let (a, b) = (part(1, 2), part(3, 4));
    for w in 0..4 {
        for (at, constraint) in [
            (PROGRAM_VK.start + w, SAME_PROGRAM),
            (ROOT_C.start + w, SAME_ROOT),
        ] {
            let mut y = b.clone();
            y.outputs[at] ^= 1;
            refused(&a, &y, &format!("B's output {at}"), constraint);
            let mut x = a.clone();
            x.outputs[at] ^= 1;
            refused(&x, &b, &format!("A's output {at}"), constraint);
        }
    }
}

#[test]
#[ignore = "needs ZisK's circom and witness code: run fold/tests/recurser_check.sh"]
fn a_fold_s_outputs_and_free_inputs_pass_through_whatever_they_are() {
    let hs = window(3);
    let acc = prefixes(FIXED, &hs);
    // A fold's outputs reach AggregatePublics as they are, whatever NormalizePublics would make of
    // them: here values near p.
    let mut odd: Outputs = core::array::from_fn(|i| P - 1 - i as u64);
    odd[PROGRAM_VK].copy_from_slice(&program());
    odd[ROOT_C].copy_from_slice(&root());
    let a = fold_of(odd);
    let mut b = leaf_of(&hs, &acc, 1);
    b.free = odd[ACC_OUT].try_into().unwrap();
    assert_eq!(fold(&a, &b), Ok(expected(&a, &b)));
    // A fold's free inputs change nothing: AggregatePublics uses no free value.
    let mut a2 = a.clone();
    a2.free = [5, 6, 7, 8];
    assert_eq!(fold(&a2, &b), Ok(expected(&a, &b)));
}

#[test]
#[ignore = "needs ZisK's circom and witness code: run fold/tests/recurser_check.sh"]
fn the_first_leaf_s_free_input_is_the_fold_s_start_which_the_verifier_checks() {
    let hs = window(2);
    let acc = prefixes(FIXED, &hs);
    let mut a = leaf_of(&hs, &acc, 1);
    a.free = [1, 2, 3, 4];
    let mut b = leaf_of(&hs, &acc, 2);
    b.free = step(FIXED, &a.free, &a.outputs);
    let got = fold(&a, &b).expect("the circuit takes any start");
    assert_eq!(got, expected(&a, &b));
    let out = outputs_of(&got);
    assert_eq!(out[ACC_IN], [1, 2, 3, 4]);
    assert_eq!(
        check_window(FIXED, &out, &hs, &program(), &root()),
        Err(Refusal::NotFromStart)
    );
}
