// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The crate answers exactly as the sidecar's `verify` does, on the recorded session proof (a real
//! proof of block 1 of a throwaway copy of the chain) and on blocks that do not belong to it. The
//! last test goes through the exported functions the browser calls.

use zk_explorer_verify::{
    alloc, answer, answer_fold, answer_keys, answer_ptr, answer_stark_pins, dealloc, verify_block,
    verify_fold, verify_keys, KEY_BYTES,
};
use zk_sidecar::fold::BLOCK_AS_FOLD;
use zk_sidecar::Release;

/// The release the recorded session was made with.
const RELEASE: Release = Release::V1_4_0;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

fn unhex(s: &str) -> Vec<u8> {
    assert!(s.len().is_multiple_of(2), "odd hex");
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The two pins from the recorded session, and its proof.
struct Session {
    program_vk: [u8; 32],
    root_c: [u8; 32],
    proof: Vec<u8>,
}

fn session() -> Session {
    let text =
        std::fs::read_to_string(format!("{ROOT}/../../prover/fixtures/session.txt")).unwrap();
    let pin = |key: &str| -> [u8; 32] {
        let value = text
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{key}=0x")))
            .unwrap_or_else(|| panic!("session.txt has no {key}"));
        unhex(value).try_into().unwrap()
    };
    let proof =
        std::fs::read_to_string(format!("{ROOT}/../../prover/fixtures/wrapped-proof.hex")).unwrap();
    Session {
        program_vk: pin("programVK"),
        root_c: pin("rootC"),
        proof: unhex(proof.trim()),
    }
}

/// The block the session proof is for, as `prover/fixtures/block1.json` records it: its header and its transactions.
fn session_block() -> (Vec<u8>, Vec<u8>) {
    let text = std::fs::read(format!("{ROOT}/../../prover/fixtures/block1.json")).unwrap();
    let j: serde_json::Value = serde_json::from_slice(&text).unwrap();
    let field = |k: &str| unhex(j[k].as_str().unwrap());
    (field("header"), field("txs"))
}

/// A real block, but not the one the session proof is for: the sidecar's own test block.
fn other_block() -> (Vec<u8>, Vec<u8>) {
    let text = std::fs::read(format!("{ROOT}/../../sidecar/tests/fixtures/block.json")).unwrap();
    let j: serde_json::Value = serde_json::from_slice(&text).unwrap();
    let field = |k: &str| unhex(j[k].as_str().unwrap());
    (field("header"), field("txs"))
}

fn line(proof: &[u8], header: &[u8], txs: &[u8]) -> String {
    format!("{},{},{}", hex(proof), hex(header), hex(txs))
}

/// What the sidecar answers, asked the way the sidecar asks.
fn sidecar(s: &Session, line: &str) -> String {
    zk_sidecar::verify(
        &zk_sidecar::Config::for_release(s.program_vk, s.root_c, RELEASE),
        line,
    )
}

fn check(s: &Session, line: &str, expected: &str) {
    assert_eq!(
        answer(s.program_vk, s.root_c, RELEASE, line.as_bytes()),
        expected
    );
    assert_eq!(
        sidecar(s, line),
        expected,
        "the sidecar answers differently"
    );
}

#[test]
fn the_session_proof_with_a_header_that_is_not_its_block_passes_the_proof_half_only() {
    let s = session();
    let (header, txs) = other_block();
    check(
        &s,
        &line(&s.proof, &header, &txs),
        "no the header does not hash to the proven block hash",
    );
}

#[test]
fn one_flipped_proof_byte_does_not_verify() {
    let s = session();
    let (header, txs) = other_block();
    let mut proof = s.proof.clone();
    proof[10] ^= 1;
    check(
        &s,
        &line(&proof, &header, &txs),
        "no the proof does not verify",
    );
}

#[test]
fn other_pins_refuse_a_proof_that_verifies() {
    let s = session();
    let (header, txs) = other_block();
    let line = line(&s.proof, &header, &txs);
    let mut other = session();
    other.program_vk[0] ^= 1;
    assert_eq!(
        answer(other.program_vk, other.root_c, RELEASE, line.as_bytes()),
        "no the proof was made by another program or ZisK release"
    );
    assert_eq!(
        sidecar(&other, &line),
        answer(other.program_vk, other.root_c, RELEASE, line.as_bytes())
    );
}

#[test]
fn a_proof_of_the_wrong_length_is_refused() {
    let s = session();
    let (header, txs) = other_block();
    check(
        &s,
        &line(&s.proof[1..], &header, &txs),
        "no the proof is not 1,344 bytes",
    );
}

#[test]
fn lines_that_are_not_well_formed_are_malformed_input() {
    let s = session();
    let proof = hex(&s.proof);
    for bad in [
        String::new(),
        "zz,00,00".to_string(),
        format!("{proof},00"),
        format!("{proof},00,00,00"),
        format!("{},00,", proof.to_uppercase()),
        format!("{proof},0,"),
    ] {
        check(&s, &bad, "no malformed input");
    }
    // Bytes that are not text at all get the same answer.
    assert_eq!(
        answer(s.program_vk, s.root_c, RELEASE, &[0xff, 0xfe]),
        "no malformed input"
    );
}

#[test]
fn the_session_proof_with_its_own_block_passes_in_the_browser_build_too() {
    let s = session();
    let (header, txs) = session_block();
    let l = line(&s.proof, &header, &txs);
    let expected = answer(s.program_vk, s.root_c, RELEASE, l.as_bytes());
    assert!(expected.starts_with("ok "), "{expected}");
    // Through the exported functions with the release byte 2 (ZisK 1.4.0), as the page calls them.
    let pins = [s.program_vk.as_slice(), s.root_c.as_slice(), &[2]].concat();
    assert_eq!(exported(&pins, &l), expected);
    assert_eq!(sidecar(&s, &l), expected);
}

#[test]
fn the_exported_functions_answer_the_same() {
    let s = session();
    let (header, txs) = other_block();
    // The release byte 2 is ZisK 1.4.0, the release the session was made with.
    let pins = [s.program_vk.as_slice(), s.root_c.as_slice(), &[2]].concat();
    for line in [
        line(&s.proof, &header, &txs),
        "nonsense".to_string(),
        String::new(),
    ] {
        let expected = answer(s.program_vk, s.root_c, RELEASE, line.as_bytes());
        // Copy the input in the way the browser does.
        let (pins_at, line_at) = (alloc(pins.len()), alloc(line.len()));
        let got = unsafe {
            std::ptr::copy_nonoverlapping(pins.as_ptr(), pins_at, pins.len());
            std::ptr::copy_nonoverlapping(line.as_ptr(), line_at, line.len());
            let len = verify_block(pins_at, line_at, line.len(), std::ptr::null(), 0);
            let text = std::slice::from_raw_parts(answer_ptr(), len).to_vec();
            dealloc(pins_at, pins.len());
            dealloc(line_at, line.len());
            String::from_utf8(text).unwrap()
        };
        assert_eq!(got, expected);
    }
}

/// Calls the exported check with `pins` (65 bytes) and `line`, the way the browser does, with no proof apart.
fn exported(pins: &[u8], line: &str) -> String {
    exported_with(pins, line, &[])
}

/// Calls the exported check with `pins` (65 bytes), `line` and `proof` passed apart from it, copied in the way the browser does (an empty one included).
fn exported_with(pins: &[u8], line: &str, proof: &[u8]) -> String {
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
fn the_release_byte_picks_the_release_and_an_unknown_one_is_refused() {
    let s = session();
    let (header, txs) = other_block();
    let l = line(&s.proof, &header, &txs);
    let with = |code: u8| {
        exported(
            &[s.program_vk.as_slice(), s.root_c.as_slice(), &[code]].concat(),
            &l,
        )
    };
    // ZisK 1.4.0 has its own wrapping key: the session proof is good under code 2 only, and the other
    // two releases' key refuses it.
    assert_eq!(
        with(2),
        answer(s.program_vk, s.root_c, Release::V1_4_0, l.as_bytes())
    );
    assert_eq!(
        with(2),
        "no the header does not hash to the proven block hash"
    );
    for code in [0, 1] {
        assert_eq!(with(code), "no the proof does not verify", "code {code}");
    }
    assert_eq!(
        with(1),
        answer(s.program_vk, s.root_c, Release::V1_3_2, l.as_bytes())
    );
    assert_eq!(
        with(0),
        answer(s.program_vk, s.root_c, Release::V1_3_1, l.as_bytes())
    );
    // Release byte 3 is the plain STARK: a line with a PLONK proof in it has no STARK apart, so it is not checked.
    assert!(with(3).starts_with("no "), "{}", with(3));
    assert_eq!(with(255), "no unknown ZisK release");
}

// ---- The key list: the kinds, and the sidecar's own refusals by kind ----

/// One key of the list `verify_keys` takes. `kind` is the byte: 2 is PLONK on ZisK 1.4.0, 3 the plain STARK.
fn key(s: &Session, kind: u8, first: u64, until: Option<u64>) -> Vec<u8> {
    [
        s.program_vk.as_slice(),
        s.root_c.as_slice(),
        &[kind],
        &first.to_le_bytes(),
        &until.unwrap_or(u64::MAX).to_le_bytes(),
    ]
    .concat()
}

/// The sidecar, started with the same key list, asked the PLONK line.
fn sidecar_with(keys: Vec<zk_sidecar::Key>, line: &str) -> String {
    zk_sidecar::verify(&zk_sidecar::Config::with_keys(keys).unwrap(), line)
}

const PLONK_IN_STARK: &str = "no a PLONK proof is not accepted for a block in a STARK range";

#[test]
fn a_plonk_key_with_no_range_answers_as_verify_block_does() {
    let s = session();
    let (header, txs) = session_block();
    let l = line(&s.proof, &header, &txs);
    let expected = answer(s.program_vk, s.root_c, RELEASE, l.as_bytes());
    assert!(expected.starts_with("ok "), "{expected}");
    assert_eq!(
        answer_keys(&key(&s, 2, 0, None), &[], l.as_bytes()),
        expected
    );
    // Another block's header is the same refusal, and another release's key the same one.
    let (other_header, other_txs) = other_block();
    let l = line(&s.proof, &other_header, &other_txs);
    assert_eq!(
        answer_keys(&key(&s, 2, 0, None), &[], l.as_bytes()),
        answer(s.program_vk, s.root_c, RELEASE, l.as_bytes())
    );
}

#[test]
fn the_downgrade_a_real_plonk_proof_of_a_block_in_a_stark_range_is_refused() {
    // The same program key and root on both sides, as a switch that changes no program has them: block 1 is the first block of the STARK range.
    let s = session();
    let (header, txs) = session_block();
    let l = line(&s.proof, &header, &txs);
    // The PLONK range ends before block 1 and the STARK range starts at it; or the STARK range is the only one listed.
    let both = [key(&s, 2, 0, Some(1)), key(&s, 3, 1, None)].concat();
    let only_stark = key(&s, 3, 1, None);
    for keys in [&both, &only_stark] {
        assert_eq!(answer_keys(keys, &[], l.as_bytes()), PLONK_IN_STARK);
    }
    // It is the sidecar's own answer for the same list.
    let listed = vec![
        zk_sidecar::Key::new(s.program_vk, s.root_c, RELEASE).before_block(1),
        zk_sidecar::Key::stark(s.program_vk, s.root_c).from_block(1),
    ];
    assert_eq!(sidecar_with(listed, &l), PLONK_IN_STARK);
    // The PLONK range that covers the block passes it, with the STARK range after it.
    let later = [key(&s, 2, 0, Some(2)), key(&s, 3, 2, None)].concat();
    let expected = answer(s.program_vk, s.root_c, RELEASE, l.as_bytes());
    assert!(expected.starts_with("ok "), "{expected}");
    assert_eq!(answer_keys(&later, &[], l.as_bytes()), expected);
}

#[test]
fn a_wrapped_proof_is_not_a_block_stark_whatever_range_the_block_is_in() {
    let s = session();
    let (header, txs) = session_block();
    let hl = format!("{},{}", hex(&header), hex(&txs));
    let stark_range = key(&s, 3, 1, None);
    // The 1,344-byte wrapped proof, raw, and as the hex text the record holds, passed where a STARK is.
    let wrapped_hex = hex(&s.proof).into_bytes();
    for proof in [s.proof.as_slice(), wrapped_hex.as_slice()] {
        assert_eq!(
            answer_keys(&stark_range, proof, hl.as_bytes()),
            "no a wrapped proof is not accepted as a block's STARK"
        );
    }
    // The same through a list with a PLONK range too.
    let both = [key(&s, 2, 0, Some(1)), key(&s, 3, 1, None)].concat();
    assert_eq!(
        answer_keys(&both, &s.proof, hl.as_bytes()),
        "no a wrapped proof is not accepted as a block's STARK"
    );
}

#[test]
fn bytes_that_are_not_a_stark_do_not_verify() {
    let s = session();
    let (header, txs) = session_block();
    let hl = format!("{},{}", hex(&header), hex(&txs));
    let stark_range = key(&s, 3, 1, None);
    for proof in [
        vec![0u8; 100],
        vec![7u8; 4096],
        b"ZISKSTRK-not-a-proof".to_vec(),
    ] {
        assert_eq!(
            answer_keys(&stark_range, &proof, hl.as_bytes()),
            "no the proof does not verify"
        );
    }
    // Longer than a proof may be: refused before the check, as the sidecar refuses a longer object.
    assert_eq!(
        answer_keys(&stark_range, &vec![1u8; (1 << 20) + 1], hl.as_bytes()),
        "no the proof does not match its hash"
    );
}

#[test]
fn a_stark_line_that_is_not_well_formed_is_malformed_input() {
    let s = session();
    let stark_range = key(&s, 3, 1, None);
    // No comma, a field that is not hex, an odd length: refused as the sidecar refuses them, before the proof is looked at.
    for bad in ["", "00", "zz,00", "00,zz", "00,0"] {
        assert_eq!(
            answer_keys(&stark_range, &[0u8; 8], bad.as_bytes()),
            "no malformed input",
            "{bad:?}"
        );
    }
    assert_eq!(
        answer_keys(&stark_range, &[0u8; 8], &[0xff, 0xfe]),
        "no malformed input"
    );
    assert_eq!(
        answer_keys(&stark_range, &[0u8; 8], b"no comma"),
        "no malformed input"
    );
}

#[test]
fn a_key_list_that_the_sidecar_would_refuse_is_refused_with_its_reason() {
    let s = session();
    let (header, txs) = session_block();
    let l = line(&s.proof, &header, &txs);
    let say = |keys: Vec<u8>| answer_keys(&keys, &[], l.as_bytes());
    // Nothing, a partial key, a release that does not exist.
    assert_eq!(say(vec![]), "no malformed keys");
    assert_eq!(say(key(&s, 2, 0, None)[..80].to_vec()), "no malformed keys");
    assert_eq!(say(key(&s, 4, 0, None)), "no unknown ZisK release");
    assert_eq!(say(key(&s, 255, 0, None)), "no unknown ZisK release");
    // Two leaf ranges that overlap, a mixed list with a key that has no range, the same key twice in one kind.
    assert!(say([key(&s, 2, 0, Some(10)), key(&s, 3, 5, None)].concat()).contains("overlap"));
    assert!(say([key(&s, 2, 0, None), key(&s, 3, 5, None)].concat()).contains("no block range"));
    assert!(say([key(&s, 3, 5, None), key(&s, 3, 9, None)].concat()).contains("listed twice"));
}

#[test]
fn the_exported_function_answers_as_the_plain_call() {
    let s = session();
    let (header, txs) = session_block();
    let hl = format!("{},{}", hex(&header), hex(&txs));
    let l = line(&s.proof, &header, &txs);
    let both = [key(&s, 2, 0, Some(1)), key(&s, 3, 1, None)].concat();
    let only_plonk = key(&s, 2, 0, None);
    assert_eq!(KEY_BYTES, 81);
    // (keys, proof, line): a PLONK block, the downgrade, a wrapped proof as a STARK, and a malformed list.
    let cases: Vec<(Vec<u8>, Vec<u8>, String)> = vec![
        (only_plonk.clone(), vec![], l.clone()),
        (both.clone(), vec![], l.clone()),
        (both.clone(), s.proof.clone(), hl),
        (vec![1, 2, 3], vec![], l.clone()),
    ];
    for (keys, proof, line) in &cases {
        let expected = answer_keys(keys, proof, line.as_bytes());
        let got = unsafe {
            // Copy the three inputs in as the browser does, an empty one included.
            let at = [alloc(keys.len()), alloc(proof.len()), alloc(line.len())];
            std::ptr::copy_nonoverlapping(keys.as_ptr(), at[0], keys.len());
            std::ptr::copy_nonoverlapping(proof.as_ptr(), at[1], proof.len());
            std::ptr::copy_nonoverlapping(line.as_ptr(), at[2], line.len());
            let len = verify_keys(at[0], keys.len(), at[1], proof.len(), at[2], line.len());
            let text = std::slice::from_raw_parts(answer_ptr(), len).to_vec();
            dealloc(at[0], keys.len());
            dealloc(at[1], proof.len());
            dealloc(at[2], line.len());
            String::from_utf8(text).unwrap()
        };
        assert_eq!(got, expected);
    }
    assert!(answer_keys(&only_plonk, &[], l.as_bytes()).starts_with("ok "));
    assert_eq!(answer_keys(&both, &[], l.as_bytes()), PLONK_IN_STARK);
}

/// The 65 bytes `verify_block` takes with release byte 3 (the plain STARK on ZisK 1.4.0).
fn stark_pins(s: &Session) -> Vec<u8> {
    [s.program_vk.as_slice(), s.root_c.as_slice(), &[3]].concat()
}

#[test]
fn release_byte_3_is_the_plain_stark_with_the_proof_apart_from_the_line() {
    // I6: the release byte of `pins` gains 3 and the proof is passed apart from the line. The answer is the sidecar's `verify3` for one STARK key valid for every block.
    let s = session();
    let (header, txs) = session_block();
    let hl = format!("{},{}", hex(&header), hex(&txs));
    let pins = stark_pins(&s);
    // The same inputs through the key list's one STARK key with no range give the same answer, whatever the proof is.
    let one_key = key(&s, 3, 0, None);
    for proof in [
        vec![0u8; 100],
        vec![7u8; 4096],
        b"ZISKSTRK-not-a-proof".to_vec(),
        s.proof.clone(),
        vec![1u8; (1 << 20) + 1],
    ] {
        let got = exported_with(&pins, &hl, &proof);
        assert_eq!(got, answer_keys(&one_key, &proof, hl.as_bytes()));
        assert!(got.starts_with("no "), "{got}");
    }
    // A wrapped PLONK proof is not a STARK, and the answer says so as the key list's does.
    assert_eq!(
        exported_with(&pins, &hl, &s.proof),
        "no a wrapped proof is not accepted as a block's STARK"
    );
    assert_eq!(
        exported_with(&pins, &hl, &[0u8; 8]),
        "no the proof does not verify"
    );
    // No proof apart: there is nothing to check, in the sidecar's words for a proof it does not hold.
    assert_eq!(
        exported_with(&pins, &hl, &[]),
        "no the proof is not available"
    );
    // The line is held to the sidecar's own form, before the proof is looked at.
    for bad in ["00", "zz,00", "00,zz", "00,0", "no comma"] {
        assert_eq!(
            exported_with(&pins, bad, &[0u8; 8]),
            "no malformed input",
            "{bad:?}"
        );
    }
    assert_eq!(
        answer_stark_pins(s.program_vk, s.root_c, &[0u8; 8], &[0xff, 0xfe]),
        "no malformed input"
    );
    // Other pins, the same kind: still a refusal, never an accept.
    let other = [[9u8; 32].as_slice(), s.root_c.as_slice(), &[3]].concat();
    assert!(exported_with(&other, &hl, &[0u8; 8]).starts_with("no "));
}

#[test]
fn a_plonk_release_takes_its_proof_in_the_line_and_none_apart() {
    let s = session();
    let (header, txs) = session_block();
    let l = line(&s.proof, &header, &txs);
    let pins = [s.program_vk.as_slice(), s.root_c.as_slice(), &[2]].concat();
    assert!(exported_with(&pins, &l, &[]).starts_with("ok "));
    // A proof passed apart for a PLONK release is refused, not ignored.
    assert_eq!(exported_with(&pins, &l, &s.proof), "no malformed input");
    assert_eq!(exported_with(&pins, &l, &[0u8; 8]), "no malformed input");
}

/// Calls the exported fold check with the leaf `pins`, the `fold_root` apart, a `proof` and a `line`.
fn exported_fold(pins: &[u8], fold_root: &[u8], proof: &[u8], line: &str) -> String {
    let (a, b, c, d) = (
        alloc(pins.len()),
        alloc(fold_root.len()),
        alloc(proof.len()),
        alloc(line.len()),
    );
    unsafe {
        std::ptr::copy_nonoverlapping(pins.as_ptr(), a, pins.len());
        std::ptr::copy_nonoverlapping(fold_root.as_ptr(), b, fold_root.len());
        std::ptr::copy_nonoverlapping(proof.as_ptr(), c, proof.len());
        std::ptr::copy_nonoverlapping(line.as_ptr(), d, line.len());
        let len = verify_fold(a, b, c, proof.len(), d, line.len());
        let text = std::slice::from_raw_parts(answer_ptr(), len).to_vec();
        dealloc(a, pins.len());
        dealloc(b, fold_root.len());
        dealloc(c, proof.len());
        dealloc(d, line.len());
        String::from_utf8(text).unwrap()
    }
}

/// The window's text the export takes: the first block, the count, and the `count` block hashes, 64 hex digits each, in order.
fn window(first: u64, count: usize, hashes: usize) -> String {
    format!("{first},{count},{}", "ab".repeat(32 * hashes))
}

#[test]
fn the_fold_export_takes_the_leaf_pins_and_the_fold_root_apart_and_runs_the_sidecars_check() {
    // I6: a fold is checked through its own export, which takes the leaf pins (the program key, the root and release byte 3) and the foldRoot apart.
    // The answer is the sidecar's `verifyFold` for one STARK range and one fold range of those keys, both valid for every block.
    let s = session();
    let pins = stark_pins(&s);
    let fold_root = [5u8; 32];
    let l = window(1, 2, 2);
    // Bytes that are not a proof are refused by the check, with the sidecar's own words.
    assert_eq!(
        exported_fold(&pins, &fold_root, &[1u8; 64], &l),
        "no the proof does not verify"
    );
    assert_eq!(
        exported_fold(&pins, &fold_root, &[], &l),
        "no the proof is not available"
    );
    // The leaves of a fold are STARK proofs: any other release byte is refused as a leaf pin.
    for code in [0u8, 1, 2, 4, 255] {
        let mut p = pins.clone();
        p[64] = code;
        assert_eq!(
            exported_fold(&p, &fold_root, &[1u8; 64], &l),
            "no a fold is checked under the leaf pins of a STARK range (release byte 3)",
            "byte {code}"
        );
    }
    // A window line that is not `first,count,hashes` with exactly `count` hashes is malformed, before any proof is read.
    for bad in [
        window(1, 3, 2),
        window(1, 2, 3),
        "1,2".to_string(),
        "x,2,".to_string(),
        format!("1,2,{}", "AB".repeat(64)),
        String::new(),
    ] {
        assert_eq!(
            exported_fold(&pins, &fold_root, &[1u8; 64], &bad),
            "no malformed input",
            "{bad}"
        );
    }
    // Fewer than two leaves is not a fold.
    assert!(exported_fold(&pins, &fold_root, &[1u8; 64], &window(1, 1, 1)).starts_with("no "));
    assert_ne!(
        exported_fold(&pins, &fold_root, &[1u8; 64], &window(1, 1, 1)),
        "no malformed input"
    );
    // The function the export wraps answers the same.
    assert_eq!(
        answer_fold(
            pins.as_slice().try_into().unwrap(),
            fold_root,
            &[1u8; 64],
            l.as_bytes()
        ),
        "no the proof does not verify"
    );
}

#[test]
fn a_blocks_own_stark_is_not_accepted_as_a_fold() {
    // A leaf proof carries the leaf flag; the fold check refuses it before it runs the STARK, with the sidecar's reason.
    let f = real_fixtures();
    let pins = [f.program_vk.as_slice(), f.root_c.as_slice(), &[3]].concat();
    for c in &f.cases {
        assert_eq!(
            exported_fold(&pins, &[5u8; 32], &c.proof, &window(c.number, 2, 2)),
            format!("no {BLOCK_AS_FOLD}"),
            "{}",
            c.name
        );
    }
}

/// A real fold of live blocks, as `fold/tests/real_fold.rs` documents the folder (`hashes.txt`, `keys.txt`, `fold-<k>.proof`): `fold/tests/fixtures/real`, or the folder `ZK_FOLD_REAL` names.
#[test]
fn a_real_fold_passes_through_the_export_and_a_changed_hash_does_not() {
    let dir = std::env::var("ZK_FOLD_REAL").unwrap_or_else(|_| {
        format!(
            "{}/../../fold/tests/fixtures/real",
            env!("CARGO_MANIFEST_DIR")
        )
    });
    let read = |f: &str| std::fs::read_to_string(format!("{dir}/{f}")).unwrap();
    let keys = read("keys.txt");
    let key = |n: &str| -> Vec<u8> {
        let v = keys
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{n}=")))
            .unwrap();
        unhex(v.trim().trim_start_matches("0x"))
    };
    let hashes: Vec<String> = read("hashes.txt")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.trim().to_string())
        .collect();
    let k = (2..=hashes.len())
        .rev()
        .find(|k| std::path::Path::new(&format!("{dir}/fold-{k}.proof")).exists())
        .expect("a fold-<k>.proof");
    let proof = std::fs::read(format!("{dir}/fold-{k}.proof")).unwrap();
    let pins = [key("programVK").as_slice(), key("rootC").as_slice(), &[3]].concat();
    let first = keys
        .lines()
        .find_map(|l| l.strip_prefix("first="))
        .map_or(1, |v| v.trim().parse::<u64>().unwrap());
    let line = |hs: &[String]| format!("{first},{k},{}", hs[..k].concat());
    let ok = exported_fold(&pins, &key("foldRoot"), &proof, &line(&hashes));
    assert!(ok.starts_with("ok "), "{ok}");
    let mut changed = hashes.clone();
    changed[0] = "cd".repeat(32);
    assert!(exported_fold(&pins, &key("foldRoot"), &proof, &line(&changed)).starts_with("no "));
}

// ---- Real Blake3 STARK proofs of this chain's program ----
//
// They read the folder the sidecar's own real-proof tests read (`SIDECAR_STARK_FIXTURES`, or `prover/fixtures/stark-blake3`, see its README), so one set of fixtures
// drives both: a `manifest.json` with the Blake3 `programVK` and `rootC`, a list of cases `{ name, proof, number, blockHash, header, txs }`, the proof files it names, and
// `otherFamily`, a STARK of the other hash family (Poseidon1) of the block of that number. A case with a lower `number` than the others is the block before N.
// A missing folder is a failure, not a skip.

struct Case {
    name: String,
    proof: Vec<u8>,
    number: u64,
    block_hash: String,
    header: Vec<u8>,
    txs: Vec<u8>,
}

struct Fixtures {
    program_vk: [u8; 32],
    root_c: [u8; 32],
    cases: Vec<Case>,
    /// A STARK of the other hash family (Poseidon1) and the number of the block it is of.
    other_family: (Vec<u8>, u64),
}

fn real_fixtures() -> Fixtures {
    let dir = std::env::var("SIDECAR_STARK_FIXTURES")
        .unwrap_or_else(|_| format!("{ROOT}/../../prover/fixtures/stark-blake3"));
    let manifest: serde_json::Value = serde_json::from_slice(
        &std::fs::read(format!("{dir}/manifest.json"))
            .unwrap_or_else(|e| panic!("no STARK fixtures in {dir}: {e}")),
    )
    .unwrap();
    let text = |v: &serde_json::Value| v.as_str().unwrap().trim_start_matches("0x").to_string();
    let mut cases: Vec<Case> = manifest["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| Case {
            name: text(&c["name"]),
            proof: std::fs::read(format!("{dir}/{}", text(&c["proof"]))).unwrap(),
            number: c["number"].as_u64().unwrap(),
            block_hash: text(&c["blockHash"]),
            header: unhex(&text(&c["header"])),
            txs: unhex(&text(&c["txs"])),
        })
        .collect();
    cases.sort_by_key(|c| c.number);
    let other = &manifest["otherFamily"];
    let other_family = (
        std::fs::read(format!("{dir}/{}", text(&other["poseidon1Stark"]))).unwrap(),
        other["block"].as_u64().unwrap(),
    );
    assert!(!cases.is_empty(), "no cases in {dir}/manifest.json");
    Fixtures {
        program_vk: unhex(&text(&manifest["programVK"])).try_into().unwrap(),
        root_c: unhex(&text(&manifest["rootC"])).try_into().unwrap(),
        cases,
        other_family,
    }
}

fn stark_key(f: &Fixtures, first: u64, until: Option<u64>) -> Vec<u8> {
    [
        f.program_vk.as_slice(),
        f.root_c.as_slice(),
        &[3],
        &first.to_le_bytes(),
        &until.unwrap_or(u64::MAX).to_le_bytes(),
    ]
    .concat()
}

fn plonk_key(f: &Fixtures, first: u64, until: Option<u64>) -> Vec<u8> {
    let mut k = stark_key(f, first, until);
    k[64] = 2;
    k
}

fn header_txs(c: &Case) -> String {
    format!("{},{}", hex(&c.header), hex(&c.txs))
}

#[test]
fn real_a_stark_of_each_block_passes_in_its_range_and_the_answer_is_the_sidecars() {
    let f = real_fixtures();
    for c in &f.cases {
        let keys = stark_key(&f, c.number, None);
        let got = answer_keys(&keys, &c.proof, header_txs(c).as_bytes());
        assert!(got.starts_with("ok "), "{}: {got}", c.name);
        // The answer commits to this block's own hash and number.
        let fields: Vec<&str> = got.split(' ').collect();
        assert_eq!(fields[3], c.block_hash, "{}", c.name);
        assert_eq!(fields[5], c.number.to_string(), "{}", c.name);
        // The answer is the sidecar's `verify3` for the same list and the same proof.
        let mut source = zk_sidecar::MemorySource::new();
        let sha = source.put(c.proof.clone());
        let cfg =
            zk_sidecar::Config::with_keys(vec![
                zk_sidecar::Key::stark(f.program_vk, f.root_c).from_block(c.number)
            ])
            .unwrap();
        let body = format!(
            "{}{:010}{}{}",
            hex(&sha),
            hex(&c.header).len(),
            hex(&c.header),
            hex(&c.txs)
        );
        use sha2::{Digest, Sha256};
        let l = format!("{}{body}", hex(&Sha256::digest(body.as_bytes())));
        assert_eq!(got, zk_sidecar::verify3(&cfg, &source, &l), "{}", c.name);
    }
}

#[test]
fn real_release_byte_3_passes_each_block_with_the_proof_apart_and_refuses_a_changed_one() {
    let f = real_fixtures();
    let pins = [f.program_vk.as_slice(), f.root_c.as_slice(), &[3]].concat();
    for c in &f.cases {
        let got = exported_with(&pins, &header_txs(c), &c.proof);
        assert!(got.starts_with("ok "), "{}: {got}", c.name);
        // The same answer as the key list's one STARK key with no range.
        assert_eq!(
            got,
            answer_keys(&stark_key(&f, 0, None), &c.proof, header_txs(c).as_bytes())
        );
        let mut changed = c.proof.clone();
        let mid = changed.len() / 2;
        changed[mid] ^= 1;
        assert!(
            exported_with(&pins, &header_txs(c), &changed).starts_with("no "),
            "{}",
            c.name
        );
    }
}

#[test]
fn real_the_downgrade_a_stark_of_a_block_before_the_range_is_refused() {
    let f = real_fixtures();
    let (before, after) = (&f.cases[0], f.cases.last().unwrap());
    assert!(
        before.number < after.number,
        "the fixtures need a block before another"
    );
    // The same program key and root on both sides; the STARK range starts at the later block, the PLONK range ends before it.
    let keys = [
        plonk_key(&f, 0, Some(after.number)),
        stark_key(&f, after.number, None),
    ]
    .concat();
    assert_eq!(
        answer_keys(&keys, &before.proof, header_txs(before).as_bytes()),
        "no a plain proof is not accepted for a block in a PLONK range"
    );
    assert!(answer_keys(&keys, &after.proof, header_txs(after).as_bytes()).starts_with("ok "));
}

#[test]
fn real_a_changed_proof_a_proof_of_another_block_and_other_pins_are_refused() {
    let f = real_fixtures();
    let c = &f.cases[0];
    let keys = stark_key(&f, c.number, None);
    let mut changed = c.proof.clone();
    let middle = changed.len() / 2;
    changed[middle] ^= 1;
    assert_eq!(
        answer_keys(&keys, &changed, header_txs(c).as_bytes()),
        "no the proof does not verify"
    );
    // The proof of one block with the header and transactions of another.
    let other = f.cases.last().unwrap();
    if other.number != c.number {
        let got = answer_keys(&keys, &c.proof, header_txs(other).as_bytes());
        assert_eq!(got, "no the header does not hash to the proven block hash");
    }
    let mut pins = f.program_vk;
    pins[0] ^= 1;
    let wrong = [
        pins.as_slice(),
        f.root_c.as_slice(),
        &[3],
        &c.number.to_le_bytes(),
        &u64::MAX.to_le_bytes(),
    ]
    .concat();
    assert_eq!(
        answer_keys(&wrong, &c.proof, header_txs(c).as_bytes()),
        "no the proof was made by another program or ZisK release"
    );
}

#[test]
fn real_a_stark_of_the_other_hash_family_is_refused() {
    let f = real_fixtures();
    let (other, number) = &f.other_family;
    let c = f
        .cases
        .iter()
        .find(|c| c.number == *number)
        .expect("the case of the block the other family's STARK is of");
    assert_eq!(
        answer_keys(
            &stark_key(&f, c.number, None),
            other,
            header_txs(c).as_bytes()
        ),
        "no the proof does not verify"
    );
}
