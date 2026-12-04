// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The leaf's slots and the keys' word order (`SPEC.md` sections 3 and 4) against real proofs:
//! this repository's first block proof, and ZisK's own leaf proofs of both candidate families,
//! checked with ZisK's verifier. None of this depends on the fold's family.

mod common;

use common::bytes32;
use zisk_verifier::{decode_saved, vadcop_vk, verify};
use zk_fold::*;

const SESSION: &str = include_str!("../../prover/fixtures/session.txt");
const WRAPPED: &str = include_str!("../../prover/fixtures/wrapped-proof.hex");

fn session(key: &str) -> [u8; 32] {
    let value = SESSION
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{key}=")))
        .unwrap_or_else(|| panic!("{key} is in session.txt"));
    bytes32(value)
}

fn unhex(hex: &str) -> Vec<u8> {
    let hex = hex.trim().trim_start_matches("0x");
    (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

/// The 1,344-byte PLONK input of block 1 carries, from byte 768, the program key, the root and
/// the 64 public values, each 8 bytes little-endian (`sidecar/src/lib.rs`, `committed_hash`).
#[test]
fn the_leaf_layout_is_the_one_of_a_real_block_proof() {
    let abi = unhex(WRAPPED);
    assert_eq!(abi.len(), 1344);
    let slots: Outputs = core::array::from_fn(|k| {
        u64::from_le_bytes(abi[832 + 8 * k..840 + 8 * k].try_into().unwrap())
    });
    assert_eq!(slots, leaf_slots(&session("block_hash")));
    assert_eq!(abi[768..800], session("programVK"));
    assert_eq!(abi[800..832], session("rootC"));
}

/// The chain's proofs today are of the Poseidon1 family: the release's root as ZisK's verifier
/// has it compiled in, written as four big-endian words, is the rootC every one of them carries.
#[test]
fn the_root_s_word_order_is_the_release_s() {
    let release = vadcop_vk("Poseidon1", false).expect("the release's Poseidon1 key");
    assert_eq!(key_words(&session("rootC")), Some(release));
    assert_eq!(key_bytes(&release), session("rootC"));
    assert!(key_words(&session("programVK")).is_some());
}

/// Each candidate family's release root has a field form, so either can be a fold key's `rootC`.
#[test]
fn each_candidate_s_root_has_a_field_form() {
    for family in ["blake3", "Poseidon1"] {
        let root = vadcop_vk(family, false).unwrap_or_else(|| panic!("the release's {family} key"));
        assert_eq!(key_words(&key_bytes(&root)), Some(root), "{family}");
    }
}

/// ZisK's own leaf of each candidate family (`fib_mod`, which commits the bytes 100, 233 and 2)
/// reports, once verified, the committed bytes packed little-endian into 32-bit slots: the
/// packing `leaf_slots` uses.
#[test]
fn zisk_packs_the_committed_bytes_little_endian_in_both_candidate_families() {
    for (file, family) in [
        ("blake3_leaf.bin", "blake3"),
        ("poseidon1_leaf.bin", "Poseidon1"),
    ] {
        let bytes = std::fs::read(fixtures_dir().join(file)).unwrap();
        let saved = decode_saved(&bytes).unwrap();
        assert_eq!(saved.proof.hash, family, "{file}");
        let key = vadcop_vk(family, false).unwrap();
        let v = verify(&saved.proof, &key).unwrap_or_else(|e| panic!("{file} verifies: {e:?}"));
        assert_eq!(v.is_aggregate, Some(false), "{file}");
        assert_eq!(v.outputs[0], 100 | 233 << 8 | 2 << 16, "{file}");
        assert!(v.outputs[1..].iter().all(|&x| x == 0), "{file}");
    }
}

/// The folder `verifier/tests/fixtures` of the ZisK checkout this crate is built against, which
/// `cargo metadata --locked` names (or `ZISK_VERIFIER_FIXTURES`).
fn fixtures_dir() -> std::path::PathBuf {
    if let Ok(dir) = std::env::var("ZISK_VERIFIER_FIXTURES") {
        return dir.into();
    }
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = std::process::Command::new(cargo)
        .args(["metadata", "--locked", "--format-version", "1"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo metadata runs");
    assert!(out.status.success(), "cargo metadata --locked failed");
    let meta: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let manifest = meta["packages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "zisk-verifier")
        .expect("zisk-verifier is a dependency")["manifest_path"]
        .as_str()
        .unwrap()
        .to_owned();
    let dir = std::path::Path::new(&manifest)
        .parent()
        .unwrap()
        .join("tests/fixtures");
    assert!(dir.is_dir(), "{} is not a folder", dir.display());
    dir
}
