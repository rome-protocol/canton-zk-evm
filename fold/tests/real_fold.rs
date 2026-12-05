// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Real folds made by the fold circuit on a GPU (`SPEC.md` section 13). Pending until the first
//! fold of real blocks with the fold circuit: they need real BLAKE3 block proofs, the circuit's
//! setup (`prover/fold-setup.sh`) and a GPU. `tests/real_fold_make.sh` makes the folds and the
//! folders. Run with `ZK_FOLD_REAL=<folder> cargo test --test real_fold -- --ignored`, where the
//! folder holds:
//!
//! - `hashes.txt`: the window's block hashes in order, one 64-hex hash a line;
//! - `keys.txt`: `programVK=<64 hex>`, `rootC=<64 hex>` and `foldRoot=<64 hex>` lines;
//! - `fold-<k>.proof` for each k it has: a fold of the first k leaves, in any shape, as
//!   `cargo-zisk aggregate --output` saves it;
//! - optionally `leaf-1.proof`: the block proof of the first leaf, as `cargo-zisk prove -o` saves it.

mod common;

use std::path::PathBuf;

use common::bytes32;
use zisk_verifier::{decode_saved, vadcop_vk, verify};
use zk_fold::family::FIXED;
use zk_fold::*;

const PENDING: &str =
    "pending until the first real folds: needs real folds from the fold circuit on a GPU (set ZK_FOLD_REAL)";

fn folder() -> PathBuf {
    std::env::var_os("ZK_FOLD_REAL").expect(PENDING).into()
}

fn keys_line(name: &str) -> String {
    let text = std::fs::read_to_string(folder().join("keys.txt")).unwrap();
    let value = text
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{name}=")));
    value
        .unwrap_or_else(|| panic!("{name} is in keys.txt"))
        .trim()
        .to_owned()
}

fn key(name: &str) -> Words {
    key_words(&bytes32(&keys_line(name))).unwrap_or_else(|| panic!("{name} is four words below p"))
}

fn hashes() -> Vec<[u8; 32]> {
    let text = std::fs::read_to_string(folder().join("hashes.txt")).unwrap();
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(bytes32)
        .collect()
}

fn folds() -> Vec<usize> {
    let ks: Vec<usize> = (2..=hashes().len())
        .filter(|k| folder().join(format!("fold-{k}.proof")).exists())
        .collect();
    assert!(!ks.is_empty(), "{PENDING}: no fold-<k>.proof in the folder");
    ks
}

/// The outputs of a fold proof, verified as a fold under the fold root.
fn fold_outputs(k: usize) -> Outputs {
    let bytes = std::fs::read(folder().join(format!("fold-{k}.proof"))).unwrap();
    let saved = decode_saved(&bytes).expect("a saved proof");
    assert_eq!(
        saved.proof.hash,
        FIXED.name(),
        "fold-{k} is of the fold's family"
    );
    let v = verify(&saved.proof, &key("foldRoot")).expect("the fold verifies under the fold root");
    assert_eq!(v.is_aggregate, Some(true), "fold-{k} is a fold");
    assert_eq!(
        v.program_vk,
        key("foldRoot"),
        "fold-{k} declares the fold root as its domain"
    );
    v.outputs
}

#[test]
#[ignore = "pending until the first real folds: needs real folds from the fold circuit on a GPU (set ZK_FOLD_REAL)"]
fn every_real_fold_has_the_reference_outputs_and_passes_the_check() {
    let (f, hs, pvk, root) = (FIXED, hashes(), key("programVK"), key("rootC"));
    for k in folds() {
        let out = fold_outputs(k);
        assert_eq!(
            Some(out),
            window_outputs(f, &hs[..k], &pvk, &root),
            "fold-{k}"
        );
        assert_eq!(
            check_window(f, &out, &hs[..k], &pvk, &root),
            Ok(()),
            "fold-{k}"
        );
    }
}

#[test]
#[ignore = "pending until the first real folds: needs real folds from the fold circuit on a GPU (set ZK_FOLD_REAL)"]
fn a_real_fold_is_refused_for_a_window_with_one_hash_changed() {
    let (f, hs, pvk, root) = (FIXED, hashes(), key("programVK"), key("rootC"));
    let n = *folds().last().unwrap();
    let out = fold_outputs(n);
    for at in [0, n / 2, n - 1] {
        let mut changed = hs[..n].to_vec();
        changed[at][31] ^= 1;
        assert_eq!(
            check_window(f, &out, &changed, &pvk, &root),
            Err(Refusal::OtherBlocks),
            "leaf {at}"
        );
    }
}

#[test]
#[ignore = "pending until the first real folds: needs real folds from the fold circuit on a GPU (set ZK_FOLD_REAL)"]
fn a_real_leaf_and_a_real_fold_do_not_pass_for_each_other() {
    let leaf = std::fs::read(folder().join("leaf-1.proof"))
        .unwrap_or_else(|_| panic!("{PENDING}: no leaf-1.proof"));
    let leaf = decode_saved(&leaf).unwrap().proof;
    assert!(
        verify(&leaf, &key("foldRoot")).is_err(),
        "a leaf under the fold root"
    );
    let n = folds()[0];
    let fold = std::fs::read(folder().join(format!("fold-{n}.proof"))).unwrap();
    let fold = decode_saved(&fold).unwrap().proof;
    let release = vadcop_vk(FIXED.name(), false).unwrap();
    assert!(
        verify(&fold, &release).is_err(),
        "a fold under the release's leaf key"
    );
}
