// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! `verifyFold` on REAL folds of live blocks, with no stand-in installed. They read the folder
//! `fold/tests/fixtures/real` (a small one, made by the fold circuit on a GPU), or the folder
//! `ZK_FOLD_REAL` names, of the shape `fold/tests/real_fold.rs` documents: `hashes.txt` (the
//! window's block hashes in order, one 64-hex hash a line), `keys.txt` (`programVK=`, `rootC=` and
//! `foldRoot=` lines, 64 hex each, and `first=`, the number of the window's first block, 1 when
//! absent), `fold-<k>.proof` for each `k` it has (a fold of the first `k` leaves, as `cargo-zisk
//! aggregate --output` saves it) and optionally `leaf-1.proof` (the block proof of the first leaf).

mod common;

use common::*;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use zk_sidecar::stark::check_leaf;
use zk_sidecar::{verify_fold, Config, Key};

const MISSING: &str = "no fold in the folder";

fn folder() -> PathBuf {
    std::env::var_os("ZK_FOLD_REAL")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fold/tests/fixtures/real")
        })
}

/// The first block of the window, which the range of the keys starts at (`first=` in keys.txt).
fn first() -> u64 {
    std::fs::read_to_string(folder().join("keys.txt"))
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("first="))
        .map_or(1, |v| v.trim().parse().unwrap())
}

fn key(name: &str) -> [u8; 32] {
    let text = std::fs::read_to_string(folder().join("keys.txt")).unwrap();
    let value = text
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{name}=")))
        .unwrap_or_else(|| panic!("{name} is in keys.txt"));
    arr32(value.trim().trim_start_matches("0x"))
}

fn hashes() -> Vec<[u8; 32]> {
    std::fs::read_to_string(folder().join("hashes.txt"))
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| arr32(l.trim()))
        .collect()
}

fn folds() -> Vec<usize> {
    let ks: Vec<usize> = (2..=hashes().len())
        .filter(|k| folder().join(format!("fold-{k}.proof")).exists())
        .collect();
    assert!(!ks.is_empty(), "{MISSING}: no fold-<k>.proof in the folder");
    ks
}

fn cfg() -> Config {
    let (vk, rc, fold) = (key("programVK"), key("rootC"), key("foldRoot"));
    Config::with_keys(vec![
        Key::stark(vk, rc).from_block(first()),
        Key::fold(vk, rc, fold).from_block(first()),
    ])
    .unwrap()
}

fn line(count: u64, proof: &[u8], hs: &[[u8; 32]], fold_root: &[u8; 32]) -> String {
    line_keys(
        count,
        proof,
        hs,
        &key("programVK"),
        &key("rootC"),
        fold_root,
    )
}

fn line_keys(
    count: u64,
    proof: &[u8],
    hs: &[[u8; 32]],
    program_vk: &[u8; 32],
    root_c: &[u8; 32],
    fold_root: &[u8; 32],
) -> String {
    let proof_hex = hex(proof);
    let first = first();
    let body = format!(
        "{:020}{first:010}{count:010}{}{}{}{:010}{proof_hex}{}",
        1,
        hex(program_vk),
        hex(root_c),
        hex(fold_root),
        proof_hex.len(),
        hs.iter().map(|h| hex(h)).collect::<String>()
    );
    format!("{}{body}", hex(&Sha256::digest(body.as_bytes())))
}

fn proof(k: usize) -> Vec<u8> {
    std::fs::read(folder().join(format!("fold-{k}.proof"))).unwrap()
}

#[test]
fn every_real_fold_is_ok_for_its_window() {
    let (hs, root) = (hashes(), key("foldRoot"));
    for k in folds() {
        let t = std::time::Instant::now();
        let answer = verify_fold(&cfg(), &line(k as u64, &proof(k), &hs[..k], &root));
        eprintln!(
            "verifyFold fold-{k}: {:.1} ms",
            t.elapsed().as_secs_f64() * 1e3
        );
        let want = format!(
            "ok {} {} {} {} {k}",
            hex(&key("programVK")),
            hex(&key("rootC")),
            hex(&root),
            first()
        );
        assert_eq!(answer, want, "fold-{k}");
    }
}

#[test]
fn a_real_fold_is_no_for_a_window_with_one_hash_changed_or_another_count() {
    let (hs, root) = (hashes(), key("foldRoot"));
    let k = *folds().last().unwrap();
    for at in [0, k / 2, k - 1] {
        let mut changed = hs[..k].to_vec();
        changed[at][31] ^= 1;
        let answer = verify_fold(&cfg(), &line(k as u64, &proof(k), &changed, &root));
        assert_eq!(
            answer, "no the folded proof is not the fold of these block hashes",
            "hash {at}"
        );
    }
    // The fold of all `k` leaves for the first `k - 1` of them.
    let answer = verify_fold(&cfg(), &line(k as u64 - 1, &proof(k), &hs[..k - 1], &root));
    assert!(answer.starts_with("no "), "{answer}");
}

#[test]
fn a_real_fold_does_not_verify_under_another_fold_root() {
    let hs = hashes();
    let k = folds()[0];
    let mut other = key("foldRoot");
    other[31] ^= 1;
    let (vk, rc) = (key("programVK"), key("rootC"));
    let cfg = Config::with_keys(vec![
        Key::stark(vk, rc).from_block(first()),
        Key::fold(vk, rc, other).from_block(first()),
    ])
    .unwrap();
    let answer = verify_fold(&cfg, &line(k as u64, &proof(k), &hs[..k], &other));
    assert_eq!(answer, "no the proof does not verify");
}

#[test]
fn a_real_fold_is_no_for_another_program_key_or_root() {
    let hs = hashes();
    let k = folds()[0];
    let (vk, rc, fold) = (key("programVK"), key("rootC"), key("foldRoot"));
    let (mut other_vk, mut other_rc) = (vk, rc);
    other_vk[31] ^= 1;
    other_rc[31] ^= 1;
    // The sidecar trusts the other key as well, so the answer comes from the window's check.
    for (vk2, rc2) in [(other_vk, rc), (vk, other_rc)] {
        let cfg = Config::with_keys(vec![
            Key::stark(vk2, rc2).from_block(first()),
            Key::fold(vk2, rc2, fold).from_block(first()),
        ])
        .unwrap();
        let answer = verify_fold(
            &cfg,
            &line_keys(k as u64, &proof(k), &hs[..k], &vk2, &rc2, &fold),
        );
        assert_eq!(
            answer,
            "no the folded proof was made for another program key or root"
        );
    }
    // And a sidecar that trusts only the real keys has no key for the other one.
    let answer = verify_fold(
        &cfg(),
        &line_keys(k as u64, &proof(k), &hs[..k], &other_vk, &rc, &fold),
    );
    assert!(answer.starts_with("no "), "{answer}");
}

#[test]
fn a_real_leaf_and_a_real_fold_are_not_taken_for_each_other() {
    let hs = hashes();
    let k = folds()[0];
    let leaf = std::fs::read(folder().join("leaf-1.proof"))
        .unwrap_or_else(|_| panic!("{MISSING}: no leaf-1.proof"));
    let answer = verify_fold(&cfg(), &line(k as u64, &leaf, &hs[..k], &key("foldRoot")));
    assert_eq!(answer, "no a block proof is not accepted as a folded proof");
    assert_eq!(
        check_leaf(&proof(k)),
        Err("a folded proof is not accepted as a block proof")
    );
}
