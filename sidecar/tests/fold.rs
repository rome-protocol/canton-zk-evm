// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! `verifyFold`: the line, the fold range, the window check and the covered marking.
//!
//! The logic around the STARK is tested with a **fold stand-in**: "proof" bytes that are the fold
//! root and the 64 outputs a real fold of the window would state, read back by a check that
//! replaces the STARK check (`with_fold_check`, under the `test-proof-check` feature, as the
//! STARK stand-in of `tests/stark.rs` does). The window check on the outputs is the real one
//! (`zk-fold`'s `check_window`, `fold/SPEC.md` section 9). The real STARK check is tested on
//! inputs that need no real fold (a block proof, a wrapped proof, bytes), and on a real fold in
//! `tests/fold_real.rs`, which waits for the fixture.

mod common;
mod proofs_common;

use common::*;
use proofs_common::*;
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};
use zk_fold::family::FIXED;
use zk_fold::{key_words, window_outputs, Outputs};
use zk_sidecar::fold::{check_fold, covered_hashes};
use zk_sidecar::store::StoreSource;
use zk_sidecar::{http, verify_fold, Config, Key, ProofSource};

const VK: [u8; 32] = [0xaa; 32];
const RC: [u8; 32] = [0xbb; 32];
const FOLD_A: [u8; 32] = [0xe1; 32];
const FOLD_B: [u8; 32] = [0xe2; 32];
/// The first block of the STARK range, and where fold range B takes over from A.
const N: u64 = 100;
const SWITCH: u64 = 200;
const CHAIN: u64 = 770101;

const NO_KEY: &str = "no no fold key covers the window";
const CROSSES: &str = "no the window crosses a key switch";
const TWO: &str = "no a window holds at least two blocks";
const OTHER_BLOCKS: &str = "no the folded proof is not the fold of these block hashes";
const OTHER_COUNT: &str = "no the folded proof's count is not the number of blocks";
const OTHER_KEYS: &str = "no the folded proof was made for another program key or root";
const NOT_FROM_START: &str = "no the folded proof does not start at the first accumulator";
const OUTSIDE: &str = "no the folded proof has a value outside its layout";
const NOT_VERIFIED: &str = "no the proof does not verify";
const BLOCK_AS_FOLD: &str = "no a block proof is not accepted as a folded proof";
const MALFORMED: &str = "no malformed input";

/// The stand-in proof: the fold root, then the 64 outputs, little-endian.
fn stand_in_fold(fold_root: &[u8; 32], outputs: &Outputs) -> Vec<u8> {
    let mut bytes = fold_root.to_vec();
    for x in outputs {
        bytes.extend_from_slice(&x.to_le_bytes());
    }
    bytes
}

/// What the stand-in check reads back: the outputs, when the proof is for the fold root asked.
fn stand_in_fold_check(bytes: &[u8], fold_root: &[u8; 32]) -> Result<Outputs, &'static str> {
    if bytes.len() != 32 + 8 * 64 || bytes[..32] != fold_root[..] {
        return Err("the proof does not verify");
    }
    Ok(core::array::from_fn(|i| {
        u64::from_le_bytes(bytes[32 + 8 * i..40 + 8 * i].try_into().unwrap())
    }))
}

/// A STARK range from `N`, with fold range A for the blocks `N..SWITCH` and B from `SWITCH`.
fn cfg() -> Config {
    Config::with_keys(vec![
        Key::stark(VK, RC).from_block(N),
        Key::fold(VK, RC, FOLD_A).from_block(N).before_block(SWITCH),
        Key::fold(VK, RC, FOLD_B).from_block(SWITCH),
    ])
    .unwrap()
    .with_fold_check(stand_in_fold_check)
}

fn hashes(n: usize) -> Vec<[u8; 32]> {
    (0..n)
        .map(|i| Sha256::digest(format!("a block of the window {i}")).into())
        .collect()
}

/// The outputs of a real fold of `hs`.
fn outputs_of(hs: &[[u8; 32]]) -> Outputs {
    window_outputs(
        FIXED,
        hs,
        &key_words(&VK).unwrap(),
        &key_words(&RC).unwrap(),
    )
    .unwrap()
}

/// A `verifyFold` line from its parts, each as the Daml side writes it (`verifyFoldLine`).
#[allow(clippy::too_many_arguments)]
fn line_of(
    first: u64,
    count: u64,
    vk: &[u8; 32],
    rc: &[u8; 32],
    fold_root: &[u8; 32],
    proof: &[u8],
    hs: &[[u8; 32]],
) -> String {
    let proof_hex = hex(proof);
    let body = format!(
        "{CHAIN:020}{first:010}{count:010}{}{}{}{:010}{proof_hex}{}",
        hex(vk),
        hex(rc),
        hex(fold_root),
        proof_hex.len(),
        hs.iter().map(|h| hex(h)).collect::<String>()
    );
    format!("{}{body}", hex(&Sha256::digest(body.as_bytes())))
}

/// The line of a good fold of `hs` from block `first` under fold root `fold_root`.
fn good(first: u64, fold_root: &[u8; 32], hs: &[[u8; 32]]) -> String {
    line_of(
        first,
        hs.len() as u64,
        &VK,
        &RC,
        fold_root,
        &stand_in_fold(fold_root, &outputs_of(hs)),
        hs,
    )
}

fn ok(first: u64, count: u64, fold_root: &[u8; 32]) -> String {
    format!(
        "ok {} {} {} {first} {count}",
        hex(&VK),
        hex(&RC),
        hex(fold_root)
    )
}

#[test]
fn a_fold_of_the_window_under_the_covering_fold_range_is_ok() {
    for n in [2, 3, 8, 100] {
        let hs = hashes(n);
        assert_eq!(
            verify_fold(&cfg(), &good(N, &FOLD_A, &hs)),
            ok(N, n as u64, &FOLD_A),
            "n = {n}"
        );
    }
    // The last block of range A, and the first of range B.
    let hs = hashes(2);
    assert_eq!(
        verify_fold(&cfg(), &good(SWITCH - 2, &FOLD_A, &hs)),
        ok(SWITCH - 2, 2, &FOLD_A)
    );
    assert_eq!(
        verify_fold(&cfg(), &good(SWITCH, &FOLD_B, &hs)),
        ok(SWITCH, 2, &FOLD_B)
    );
}

#[test]
fn a_window_whose_hashes_differ_in_one_place_is_no_the_middle_included() {
    let hs = hashes(7);
    let proof = stand_in_fold(&FOLD_A, &outputs_of(&hs));
    for at in [0, 3, 6] {
        let mut changed = hs.clone();
        changed[at][31] ^= 1;
        let line = line_of(N, 7, &VK, &RC, &FOLD_A, &proof, &changed);
        assert_eq!(verify_fold(&cfg(), &line), OTHER_BLOCKS, "hash {at}");
    }
    // Two swapped, and the same hashes in another order.
    let mut swapped = hs.clone();
    swapped.swap(2, 3);
    let line = line_of(N, 7, &VK, &RC, &FOLD_A, &proof, &swapped);
    assert_eq!(verify_fold(&cfg(), &line), OTHER_BLOCKS);
}

#[test]
fn a_count_that_does_not_match_the_hashes_is_refused() {
    let hs = hashes(4);
    let proof = stand_in_fold(&FOLD_A, &outputs_of(&hs));
    // The line says 3 and holds 4 hashes, and says 5 and holds 4.
    for count in [3, 5] {
        let line = line_of(N, count, &VK, &RC, &FOLD_A, &proof, &hs);
        assert_eq!(verify_fold(&cfg(), &line), MALFORMED, "count {count}");
    }
    // A count that agrees with the hashes but not with the proof's own (the proof is for 3).
    let three = outputs_of(&hs[..3]);
    let line = line_of(
        N,
        4,
        &VK,
        &RC,
        &FOLD_A,
        &stand_in_fold(&FOLD_A, &three),
        &hs,
    );
    assert_eq!(verify_fold(&cfg(), &line), OTHER_COUNT);
    let mut miscounted = outputs_of(&hs);
    miscounted[8] = 3;
    let line = line_of(
        N,
        4,
        &VK,
        &RC,
        &FOLD_A,
        &stand_in_fold(&FOLD_A, &miscounted),
        &hs,
    );
    assert_eq!(verify_fold(&cfg(), &line), OTHER_COUNT);
}

#[test]
fn a_window_of_none_or_one_block_is_refused() {
    let proof = stand_in_fold(&FOLD_A, &outputs_of(&hashes(2)));
    assert_eq!(
        verify_fold(&cfg(), &line_of(N, 0, &VK, &RC, &FOLD_A, &proof, &[])),
        TWO
    );
    assert_eq!(
        verify_fold(
            &cfg(),
            &line_of(N, 1, &VK, &RC, &FOLD_A, &proof, &hashes(1))
        ),
        TWO
    );
}

#[test]
fn a_window_across_a_fold_range_switch_is_refused() {
    // Blocks 198 to 201: A covers the first two and B the last two.
    let hs = hashes(4);
    assert_eq!(
        verify_fold(&cfg(), &good(SWITCH - 2, &FOLD_A, &hs)),
        CROSSES
    );
    // Under B the window starts in a range that is not B's.
    assert_eq!(verify_fold(&cfg(), &good(SWITCH - 2, &FOLD_B, &hs)), NO_KEY);
    // A window that ends in A's last block is inside A, and one that starts at B's first is inside B.
    assert_eq!(
        verify_fold(&cfg(), &good(SWITCH - 4, &FOLD_A, &hs)),
        ok(SWITCH - 4, 4, &FOLD_A)
    );
    assert_eq!(
        verify_fold(&cfg(), &good(SWITCH, &FOLD_B, &hs)),
        ok(SWITCH, 4, &FOLD_B)
    );
}

#[test]
fn a_window_with_no_covering_fold_range_is_refused() {
    let hs = hashes(3);
    // Before the first range, and a window that starts before it and ends inside it.
    assert_eq!(verify_fold(&cfg(), &good(N - 10, &FOLD_A, &hs)), NO_KEY);
    assert_eq!(verify_fold(&cfg(), &good(N - 1, &FOLD_A, &hs)), NO_KEY);
    // A fold root that no range lists, and keys of another program or root.
    assert_eq!(verify_fold(&cfg(), &good(N, &[0xe3; 32], &hs)), NO_KEY);
    let proof = stand_in_fold(&FOLD_A, &outputs_of(&hs));
    let other_vk = line_of(N, 3, &[0xcc; 32], &RC, &FOLD_A, &proof, &hs);
    let other_rc = line_of(N, 3, &VK, &[0xcc; 32], &FOLD_A, &proof, &hs);
    assert_eq!(verify_fold(&cfg(), &other_vk), NO_KEY);
    assert_eq!(verify_fold(&cfg(), &other_rc), NO_KEY);
    // A sidecar with no fold range answers the same for every window.
    let none = Config::with_keys(vec![Key::stark(VK, RC)])
        .unwrap()
        .with_fold_check(stand_in_fold_check);
    assert_eq!(verify_fold(&none, &good(N, &FOLD_A, &hs)), NO_KEY);
}

#[test]
fn a_proof_made_for_another_fold_root_does_not_verify() {
    let hs = hashes(3);
    let proof = stand_in_fold(&FOLD_B, &outputs_of(&hs));
    let line = line_of(N, 3, &VK, &RC, &FOLD_A, &proof, &hs);
    assert_eq!(verify_fold(&cfg(), &line), NOT_VERIFIED);
    let line = line_of(N, 3, &VK, &RC, &FOLD_A, b"not a proof", &hs);
    assert_eq!(verify_fold(&cfg(), &line), NOT_VERIFIED);
    let line = line_of(N, 3, &VK, &RC, &FOLD_A, &[], &hs);
    assert_eq!(verify_fold(&cfg(), &line), NOT_VERIFIED);
}

#[test]
fn every_output_of_the_proof_is_held_to_the_window() {
    let hs = hashes(3);
    let run = |edit: &dyn Fn(&mut Outputs)| {
        let mut o = outputs_of(&hs);
        edit(&mut o);
        let line = line_of(N, 3, &VK, &RC, &FOLD_A, &stand_in_fold(&FOLD_A, &o), &hs);
        verify_fold(&cfg(), &line)
    };
    assert_eq!(run(&|_| {}), ok(N, 3, &FOLD_A));
    // Another program key and another root in the proof.
    assert_eq!(run(&|o| o[9] ^= 1), OTHER_KEYS);
    assert_eq!(run(&|o| o[16] ^= 1), OTHER_KEYS);
    // A proof that does not start at the first accumulator.
    assert_eq!(run(&|o| o[0] = 1), NOT_FROM_START);
    // The accumulator after the last leaf.
    assert_eq!(run(&|o| o[5] ^= 1), OTHER_BLOCKS);
    // A value after the layout.
    assert_eq!(run(&|o| o[17] = 1), OUTSIDE);
    assert_eq!(run(&|o| o[63] = 1), OUTSIDE);
}

#[test]
fn a_line_that_is_not_in_the_shape_is_malformed() {
    let hs = hashes(3);
    let line = good(N, &FOLD_A, &hs);
    // A changed character under the line's own hash, a hash that is not the body's, a line cut
    // short, and nothing.
    let mut changed = line.clone().into_bytes();
    changed[200] = b'0' + (changed[200] == b'0') as u8;
    assert_eq!(
        verify_fold(&cfg(), &String::from_utf8(changed).unwrap()),
        MALFORMED
    );
    for cut in [0, 10, 63, 64, 100, line.len() - 1] {
        assert_eq!(verify_fold(&cfg(), &line[..cut]), MALFORMED, "cut {cut}");
    }
    assert_eq!(verify_fold(&cfg(), &format!("{line}00")), MALFORMED);
    // Fields that are not digits or not lowercase hex, each under the body's own hash.
    let sealed = |body: String| format!("{}{body}", hex(&Sha256::digest(body.as_bytes())));
    let body = &line[64..];
    let digits = |from: usize, to: usize, with: &str| {
        let mut b = body.to_string();
        b.replace_range(from..to, with);
        sealed(b)
    };
    assert_eq!(
        verify_fold(&cfg(), &digits(0, 20, &"x".repeat(20))),
        MALFORMED
    );
    assert_eq!(
        verify_fold(&cfg(), &digits(20, 30, "00000000a0")),
        MALFORMED
    );
    assert_eq!(
        verify_fold(&cfg(), &digits(30, 40, "-000000003")),
        MALFORMED
    );
    assert_eq!(
        verify_fold(&cfg(), &digits(40, 41, "A")),
        MALFORMED,
        "a capital letter in the program key"
    );
    // A chain id of 20 digits that does not fit 64 bits.
    assert_eq!(
        verify_fold(&cfg(), &digits(0, 20, "99999999999999999999")),
        MALFORMED
    );
    // A proof length that runs past the line, and a multi-byte character.
    let long = digits(40 + 3 * 64, 40 + 3 * 64 + 10, "9999999999");
    assert_eq!(verify_fold(&cfg(), &long), MALFORMED);
    assert_eq!(
        verify_fold(&cfg(), &sealed(format!("{body}\u{e9}"))),
        MALFORMED
    );
}

#[test]
fn a_chain_id_of_the_full_64_bits_is_read() {
    let hs = hashes(2);
    let line = good(N, &FOLD_A, &hs);
    let body = format!("{}{}", "18446744073709551615", &line[64 + 20..]);
    let sealed = format!("{}{body}", hex(&Sha256::digest(body.as_bytes())));
    assert_eq!(verify_fold(&cfg(), &sealed), ok(N, 2, &FOLD_A));
}

#[test]
fn a_proof_over_the_size_of_a_proof_object_is_refused() {
    let hs = hashes(2);
    let big = vec![7u8; zk_sidecar::MAX_PROOF_BYTES + 1];
    let line = line_of(N, 2, &VK, &RC, &FOLD_A, &big, &hs);
    assert_eq!(verify_fold(&cfg(), &line), MALFORMED);
}

/// A source that holds nothing and records the blocks `verifyFold` told it were covered.
#[derive(Default)]
struct Recording(Mutex<Vec<[u8; 32]>>);

impl ProofSource for Recording {
    fn get(&self, _: &[u8; 32]) -> Option<Vec<u8>> {
        None
    }
    fn covered(&self, blocks: &[[u8; 32]]) {
        self.0.lock().unwrap().extend_from_slice(blocks);
    }
}

fn post(cfg: &Config, source: &dyn ProofSource, line: &str) -> (u16, String) {
    http::route_with(
        cfg,
        source,
        "POST",
        "/api/v1/external-call",
        Some("verifyFold"),
        line.as_bytes(),
    )
}

#[test]
fn an_ok_answer_marks_the_windows_blocks_covered_and_a_no_marks_nothing() {
    let hs = hashes(5);
    let source = Recording::default();
    // A `no`, whatever its reason, marks nothing.
    let mut changed = hs.clone();
    changed[2][0] ^= 1;
    let proof = stand_in_fold(&FOLD_A, &outputs_of(&hs));
    for line in [
        line_of(N, 5, &VK, &RC, &FOLD_A, &proof, &changed),
        good(N - 1, &FOLD_A, &hs),
        good(SWITCH - 2, &FOLD_A, &hs),
        line_of(N, 5, &VK, &RC, &FOLD_A, b"bad", &hs),
        "short".to_string(),
    ] {
        let (status, body) = post(&cfg(), &source, &line);
        assert_eq!(status, 200);
        assert!(
            unhex_text(&body).starts_with("no "),
            "{}",
            unhex_text(&body)
        );
    }
    assert!(source.0.lock().unwrap().is_empty());
    // An `ok` marks every block of the window, in order.
    let (status, body) = post(&cfg(), &source, &good(N, &FOLD_A, &hs));
    assert_eq!((status, unhex_text(&body)), (200, ok(N, 5, &FOLD_A)));
    assert_eq!(*source.0.lock().unwrap(), hs);
}

fn unhex_text(body: &str) -> String {
    String::from_utf8(unhex(body)).unwrap()
}

#[test]
fn the_body_is_the_line_itself_and_the_answer_is_hex_like_verify2s() {
    let hs = hashes(3);
    let (status, body) = post(&cfg(), &Recording::default(), &good(N, &FOLD_A, &hs));
    assert_eq!(status, 200);
    assert_eq!(unhex_text(&body), ok(N, 3, &FOLD_A));
    // A body that is not text is a 400, as for verify2 and verify3.
    let (status, _) = http::route_with(
        &cfg(),
        &Recording::default(),
        "POST",
        "/api/v1/external-call",
        Some("verifyFold"),
        &[0xff, 0xfe],
    );
    assert_eq!(status, 400);
    // The function is not served by the route without a source either: it answers (the fold
    // check needs no source), and the covering is simply not recorded.
    let (status, body) = http::route(
        &cfg(),
        "POST",
        "/api/v1/external-call",
        Some("verifyFold"),
        good(N, &FOLD_A, &hs).as_bytes(),
    );
    assert_eq!((status, unhex_text(&body)), (200, ok(N, 3, &FOLD_A)));
    // The other functions still say what they are.
    let (status, body) = http::route(&cfg(), "POST", "/api/v1/external-call", Some("nope"), b"");
    assert_eq!(status, 400);
    assert!(body.contains("verifyFold"), "{body}");
}

#[test]
fn covered_hashes_reads_the_windows_hashes_from_an_ok_line_only() {
    let hs = hashes(4);
    let line = good(N, &FOLD_A, &hs);
    assert_eq!(covered_hashes(&line, &ok(N, 4, &FOLD_A)), hs);
    assert!(covered_hashes(&line, "no a reason").is_empty());
    assert!(covered_hashes(&line, "ok 1 2").is_empty());
    // A count that does not fit the line.
    assert!(covered_hashes("short", &ok(N, 4, &FOLD_A)).is_empty());
}

#[test]
fn the_store_marks_the_proofs_of_the_windows_blocks_covered() {
    let dir = Scratch::new();
    let (store, ..) = store_in(dir.path(), 100_000, 3600);
    let source = StoreSource::new(Arc::clone(&store), None);
    let hs = hashes(6);
    for (i, block) in hs.iter().enumerate() {
        let proof = payload(100, i as u8 + 1);
        store.put(&sha(&proof), &proof).unwrap();
        // What `verify3` does for an `ok`.
        source.verified(&sha(&proof), block);
    }
    assert_eq!(store.stats().covered, 0);
    // A `no` covers nothing; an `ok` for the first four blocks covers four.
    let mut changed = hs[..4].to_vec();
    changed[1][5] ^= 1;
    let proof = stand_in_fold(&FOLD_A, &outputs_of(&hs[..4]));
    let bad = line_of(N, 4, &VK, &RC, &FOLD_A, &proof, &changed);
    let (_, body) = post(&cfg(), &source, &bad);
    assert!(unhex_text(&body).starts_with("no "));
    assert_eq!(store.stats().covered, 0);
    let (_, body) = post(&cfg(), &source, &good(N, &FOLD_A, &hs[..4]));
    assert_eq!(unhex_text(&body), ok(N, 4, &FOLD_A));
    assert_eq!(store.stats().covered, 4);
    // A second `ok` for the same blocks marks nothing new.
    post(&cfg(), &source, &good(N, &FOLD_A, &hs[..4]));
    assert_eq!(store.stats().covered, 4);
}

// The real check, on what needs no real fold.

/// A file in ZisK's flat layout, as `tests/stark_check.rs` writes one: `[minimal][n_publics]
/// [publics][proof][vadcop_final_vk(4)][tag]`, little-endian words; tag 2 is blake3.
fn saved(first_public: u64, publics: usize, proof_words: usize, tag: u64) -> Vec<u8> {
    let mut words = vec![0, publics as u64];
    words.extend((0..publics as u64).map(|i| if i == 0 { first_public } else { i + 10 }));
    words.extend((0..proof_words as u64).map(|i| i + 1000));
    words.extend([7, 8, 9, 10, tag]);
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

#[test]
fn the_real_check_refuses_what_is_not_a_fold() {
    // The flag of a leaf is 1: a block proof is not a fold, and the reason says so.
    assert_eq!(
        check_fold(&saved(1, 69, 5, 2), &FOLD_A),
        Err("a block proof is not accepted as a folded proof")
    );
    // A fold's shape with a proof that is not a proof, another family, and a fold root that has no
    // field form (a word not below p).
    assert_eq!(
        check_fold(&saved(0, 69, 5, 2), &FOLD_A),
        Err("the proof does not verify")
    );
    assert_eq!(
        check_fold(&saved(0, 69, 5, 0), &FOLD_A),
        Err("the proof does not verify")
    );
    assert_eq!(
        check_fold(&saved(0, 69, 5, 2), &[0xff; 32]),
        Err("the proof does not verify")
    );
    // Nothing, bytes that are not a proof, a wrapped proof in each form it comes in.
    assert_eq!(check_fold(&[], &FOLD_A), Err("the proof does not verify"));
    assert_eq!(
        check_fold(b"not a proof at all", &FOLD_A),
        Err("the proof does not verify")
    );
    let mut snark = b"ZISKPLNK".to_vec();
    snark.extend_from_slice(&[9u8; 64]);
    assert_eq!(
        check_fold(&snark, &FOLD_A),
        Err("the proof does not verify")
    );
    assert_eq!(
        check_fold(&[0u8; zk_verifier::ABI_LEN], &FOLD_A),
        Err("the proof does not verify")
    );
}

/// The real check through the line: a real block proof of ZisK's test fixtures from this
/// repository stands in as the block proof, a leaf of the chain's own program.
#[test]
fn a_real_block_proof_is_not_accepted_as_a_folded_proof() {
    let dir = format!(
        "{}/../prover/fixtures/stark-blake3",
        env!("CARGO_MANIFEST_DIR")
    );
    let leaf = std::fs::read(format!("{dir}/block1.stark")).unwrap();
    let hs = hashes(3);
    let line = line_of(N, 3, &VK, &RC, &FOLD_A, &leaf, &hs);
    // The real check, with no stand-in installed.
    let real = Config::with_keys(vec![
        Key::stark(VK, RC).from_block(N),
        Key::fold(VK, RC, FOLD_A).from_block(N),
    ])
    .unwrap();
    assert_eq!(verify_fold(&real, &line), BLOCK_AS_FOLD);
    // A fold as a block proof is the other direction, answered by verify3's check.
    assert_eq!(
        zk_sidecar::stark::check_leaf(&saved(0, 69, 5, 2)),
        Err("a folded proof is not accepted as a block proof")
    );
}
