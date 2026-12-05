// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The leaf's slots and the keys' word order (`SPEC.md` sections 3 and 4) against real proofs:
//! this repository's first block proof, and ZisK's own BLAKE3 leaf proof, checked with ZisK's
//! verifier.

mod common;

use common::{bytes32, zisk_checkout, ROOT};
use zisk_verifier::{decode_saved, vadcop_vk, verify};
use zk_fold::family::FIXED;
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

/// This chain's block proofs before the switch are of ZisK's other family, Poseidon1: the
/// release's Poseidon1 root as ZisK's verifier has it compiled in, written as four big-endian
/// words, is the rootC every one of them carries. A real proof, so a check of the word order.
#[test]
fn the_root_s_word_order_is_the_release_s() {
    let release = vadcop_vk("Poseidon1", false).expect("the release's Poseidon1 key");
    assert_eq!(key_words(&session("rootC")), Some(release));
    assert_eq!(key_bytes(&release), session("rootC"));
    assert!(key_words(&session("programVK")).is_some());
}

/// The root of the release's BLAKE3 final circuit, in the same word order: the tests' and the
/// vectors' rootC, with a field form.
#[test]
fn the_blake3_release_root_is_the_tests_root() {
    let release = vadcop_vk(FIXED.name(), false).expect("the release's BLAKE3 key");
    assert_eq!(release, ROOT);
    assert_eq!(
        key_bytes(&ROOT),
        bytes32("edf3a1f810d95764e99c0db7affc52918f3bbc7444f222891d1675897a63cb2d")
    );
    assert_eq!(key_words(&key_bytes(&ROOT)), Some(ROOT));
}

/// ZisK's own BLAKE3 leaf (`fib_mod`, which commits the bytes 100, 233 and 2) reports, once
/// verified, the committed bytes packed little-endian into 32-bit slots: the packing `leaf_slots`
/// uses. ZisK's verifier names its family as `FIXED` does.
#[test]
fn zisk_packs_the_committed_bytes_little_endian() {
    let bytes = std::fs::read(fixtures_dir().join("blake3_leaf.bin")).unwrap();
    let saved = decode_saved(&bytes).unwrap();
    assert_eq!(saved.proof.hash, FIXED.name());
    let key = vadcop_vk(FIXED.name(), false).unwrap();
    let v = verify(&saved.proof, &key).unwrap_or_else(|e| panic!("the leaf verifies: {e:?}"));
    assert_eq!(v.is_aggregate, Some(false));
    assert_eq!(v.outputs[0], 100 | 233 << 8 | 2 << 16);
    assert!(v.outputs[1..].iter().all(|&x| x == 0));
}

/// The folder `verifier/tests/fixtures` of the ZisK checkout this crate is built against (or
/// `ZISK_VERIFIER_FIXTURES`).
fn fixtures_dir() -> std::path::PathBuf {
    if let Ok(dir) = std::env::var("ZISK_VERIFIER_FIXTURES") {
        return dir.into();
    }
    let dir = zisk_checkout().join("verifier/tests/fixtures");
    assert!(dir.is_dir(), "{} is not a folder", dir.display());
    dir
}
