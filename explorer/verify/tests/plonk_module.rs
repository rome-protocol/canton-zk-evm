// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The PLONK-only build, which is what the Verify button downloads for a block that is not in a STARK range: it answers the
//! PLONK check exactly as the sidecar's `verify` does, and it holds no STARK check (release byte 3 is refused by name, and
//! `verify_keys` and `verify_fold` are not in it: the loader tests on the built file check its exports and its size).
//! The STARK build's tests are `verify.rs`, which also holds the PLONK cases against the sidecar.
#![cfg(not(feature = "stark"))]

use zk_explorer_verify::{
    alloc, answer, answer_ptr, dealloc, verify_block, NO_STARK_CHECK, STARK_RELEASE,
};
use zk_sidecar::Release;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn pin(key: &str) -> [u8; 32] {
    let text =
        std::fs::read_to_string(format!("{ROOT}/../../prover/fixtures/session.txt")).unwrap();
    let value = text
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{key}=0x")))
        .unwrap();
    unhex(value).try_into().unwrap()
}

fn fixture(path: &str) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(format!("{ROOT}/../../{path}")).unwrap()).unwrap()
}

/// The release byte 2 line of the session's own block: `proofHex,headerHex,txsHex`.
fn session_line() -> String {
    let proof =
        std::fs::read_to_string(format!("{ROOT}/../../prover/fixtures/wrapped-proof.hex")).unwrap();
    let block = fixture("prover/fixtures/block1.json");
    format!(
        "{},{},{}",
        proof.trim(),
        block["header"].as_str().unwrap(),
        block["txs"].as_str().unwrap()
    )
}

fn pins(code: u8) -> Vec<u8> {
    [
        pin("programVK").as_slice(),
        pin("rootC").as_slice(),
        &[code],
    ]
    .concat()
}

/// Calls the exported check the way the browser does.
fn exported(pins: &[u8], line: &str, proof: &[u8]) -> String {
    let (pins_at, line_at, proof_at) = (alloc(pins.len()), alloc(line.len()), alloc(proof.len()));
    unsafe {
        std::ptr::copy_nonoverlapping(pins.as_ptr(), pins_at, pins.len());
        std::ptr::copy_nonoverlapping(line.as_ptr(), line_at, line.len());
        std::ptr::copy_nonoverlapping(proof.as_ptr(), proof_at, proof.len());
        let len = verify_block(pins_at, line_at, line.len(), proof_at, proof.len());
        let text = std::slice::from_raw_parts(answer_ptr(), len).to_vec();
        dealloc(pins_at, pins.len());
        dealloc(line_at, line.len());
        dealloc(proof_at, proof.len());
        String::from_utf8(text).unwrap()
    }
}

#[test]
fn the_plonk_check_answers_as_the_sidecar_does_through_the_export() {
    let line = session_line();
    let expected = zk_sidecar::verify(
        &zk_sidecar::Config::for_release(pin("programVK"), pin("rootC"), Release::V1_4_0),
        &line,
    );
    assert!(expected.starts_with("ok "), "{expected}");
    assert_eq!(exported(&pins(2), &line, &[]), expected);
    assert_eq!(
        answer(
            pin("programVK"),
            pin("rootC"),
            Release::V1_4_0,
            line.as_bytes()
        ),
        expected
    );
    // A block that is not the proof's, a flipped proof byte and the other releases' keys are refused as the sidecar refuses them.
    let other = fixture("sidecar/tests/fixtures/block.json");
    let proof_hex = line.split(',').next().unwrap();
    let wrong_block = format!(
        "{proof_hex},{},{}",
        other["header"].as_str().unwrap(),
        other["txs"].as_str().unwrap()
    );
    assert_eq!(
        exported(&pins(2), &wrong_block, &[]),
        "no the header does not hash to the proven block hash"
    );
    let mut proof = unhex(proof_hex);
    proof[10] ^= 1;
    let rest = line.split_once(',').unwrap().1;
    assert_eq!(
        exported(&pins(2), &format!("{},{rest}", hex(&proof)), &[]),
        "no the proof does not verify"
    );
    for code in [0, 1] {
        assert_eq!(
            exported(&pins(code), &line, &[]),
            "no the proof does not verify"
        );
    }
    assert_eq!(exported(&pins(255), &line, &[]), "no unknown ZisK release");
    assert_eq!(exported(&pins(2), "nonsense", &[]), "no malformed input");
}

#[test]
fn release_byte_3_and_a_proof_apart_are_not_for_this_build() {
    assert_eq!(STARK_RELEASE, 3);
    let line = session_line();
    // The plain STARK is in the other build of the module, named so, whatever it is given.
    assert_eq!(exported(&pins(3), &line, &[]), NO_STARK_CHECK);
    assert_eq!(exported(&pins(3), "00,00", &[7u8; 64]), NO_STARK_CHECK);
    // A PLONK release takes its proof in the line: a proof apart is not one.
    assert_eq!(exported(&pins(2), &line, &[7u8; 64]), "no malformed input");
}
