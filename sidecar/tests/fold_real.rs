// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! `verifyFold` on REAL folds, with no stand-in installed. Pending until the first fold of real
//! blocks with the fold circuit exists (a GPU run), so every test is ignored. Run with
//! `ZK_FOLD_REAL=<folder> cargo test --test fold_real -- --ignored`, the folder having the shape
//! `fold/tests/real_fold.rs` documents: `hashes.txt` (the window's block hashes in order, one 64-hex
//! hash a line), `keys.txt` (`programVK=`, `rootC=` and `foldRoot=` lines, 64 hex each),
//! `fold-<k>.proof` for each `k` it has (a fold of the first `k` leaves, as `cargo-zisk aggregate
//! --output` saves it) and optionally `leaf-1.proof` (the block proof of the first leaf).

mod common;

use common::*;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use zk_sidecar::stark::check_leaf;
use zk_sidecar::{verify_fold, Config, Key};

const PENDING: &str =
    "pending until the first real folds: needs real folds from the fold circuit (set ZK_FOLD_REAL)";
/// The first block of the window: the range of the keys starts at 1.
const FIRST: u64 = 1;

fn folder() -> PathBuf {
    std::env::var_os("ZK_FOLD_REAL").expect(PENDING).into()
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
    assert!(!ks.is_empty(), "{PENDING}: no fold-<k>.proof in the folder");
    ks
}

fn cfg() -> Config {
    let (vk, rc, fold) = (key("programVK"), key("rootC"), key("foldRoot"));
    Config::with_keys(vec![
        Key::stark(vk, rc).from_block(FIRST),
        Key::fold(vk, rc, fold).from_block(FIRST),
    ])
    .unwrap()
}

fn line(count: u64, proof: &[u8], hs: &[[u8; 32]], fold_root: &[u8; 32]) -> String {
    let proof_hex = hex(proof);
    let body = format!(
        "{:020}{FIRST:010}{count:010}{}{}{}{:010}{proof_hex}{}",
        1,
        hex(&key("programVK")),
        hex(&key("rootC")),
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
#[ignore = "pending until the first real folds (set ZK_FOLD_REAL)"]
fn every_real_fold_is_ok_for_its_window() {
    let (hs, root) = (hashes(), key("foldRoot"));
    for k in folds() {
        let answer = verify_fold(&cfg(), &line(k as u64, &proof(k), &hs[..k], &root));
        let want = format!(
            "ok {} {} {} {FIRST} {k}",
            hex(&key("programVK")),
            hex(&key("rootC")),
            hex(&root)
        );
        assert_eq!(answer, want, "fold-{k}");
    }
}

#[test]
#[ignore = "pending until the first real folds (set ZK_FOLD_REAL)"]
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
#[ignore = "pending until the first real folds (set ZK_FOLD_REAL)"]
fn a_real_fold_does_not_verify_under_another_fold_root() {
    let hs = hashes();
    let k = folds()[0];
    let mut other = key("foldRoot");
    other[31] ^= 1;
    let (vk, rc) = (key("programVK"), key("rootC"));
    let cfg = Config::with_keys(vec![
        Key::stark(vk, rc).from_block(FIRST),
        Key::fold(vk, rc, other).from_block(FIRST),
    ])
    .unwrap();
    let answer = verify_fold(&cfg, &line(k as u64, &proof(k), &hs[..k], &other));
    assert_eq!(answer, "no the proof does not verify");
}

#[test]
#[ignore = "pending until the first real folds (set ZK_FOLD_REAL)"]
fn a_real_leaf_and_a_real_fold_are_not_taken_for_each_other() {
    let hs = hashes();
    let k = folds()[0];
    let leaf = std::fs::read(folder().join("leaf-1.proof"))
        .unwrap_or_else(|_| panic!("{PENDING}: no leaf-1.proof"));
    let answer = verify_fold(&cfg(), &line(k as u64, &leaf, &hs[..k], &key("foldRoot")));
    assert_eq!(answer, "no a block proof is not accepted as a folded proof");
    assert_eq!(
        check_leaf(&proof(k)),
        Err("a folded proof is not accepted as a block proof")
    );
}
