// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The STARK check (`stark::check_leaf`, over ZisK's own verifier) on inputs that need no real
//! proof of our program: what it refuses before and instead of running the STARK, and, when a
//! folder of ZisK's own published test proofs is given, one real proof of ZisK's test program.
//!
//! The real proofs of this chain's program are in `stark_real.rs`, which waits for the fixtures.

use zk_sidecar::stark::{check_leaf, FOLD_AS_BLOCK};

const NOT_VERIFIED: &str = "the proof does not verify";

/// A file in ZisK's flat layout: `[minimal][n_publics][publics][proof][vadcop_final_vk(4)][tag]`,
/// little-endian 64-bit words. `tag` 0 is the Poseidon1 family, 1 Poseidon2, 2 blake3.
fn saved(minimal: bool, publics: usize, flag: u64, proof_words: usize, tag: u64) -> Vec<u8> {
    let mut words = vec![u64::from(minimal), publics as u64];
    words.extend((0..publics as u64).map(|i| if i == 0 && !minimal { flag } else { i + 10 }));
    words.extend((0..proof_words as u64).map(|i| i + 1000));
    words.extend([7, 8, 9, 10, tag]);
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

#[test]
fn a_folded_proof_is_refused_as_a_block_proof() {
    // An aggregate: a 69-public proof whose first public is 0. It is refused before the STARK runs
    // (it would not verify under the leaf key anyway), with its own reason.
    assert_eq!(check_leaf(&saved(false, 69, 0, 5, 0)), Err(FOLD_AS_BLOCK));
}

#[test]
fn what_is_not_a_poseidon1_leaf_proof_is_refused() {
    // A leaf of the right shape with a proof that is not the length a proof has.
    assert_eq!(check_leaf(&saved(false, 69, 1, 5, 0)), Err(NOT_VERIFIED));
    // The other hash families and a compressed proof are not what the prover is asked for.
    assert_eq!(check_leaf(&saved(false, 69, 1, 5, 1)), Err(NOT_VERIFIED));
    assert_eq!(check_leaf(&saved(false, 69, 1, 5, 2)), Err(NOT_VERIFIED));
    assert_eq!(check_leaf(&saved(true, 68, 1, 5, 0)), Err(NOT_VERIFIED));
}

#[test]
fn bytes_that_are_not_a_proof_are_refused() {
    for bytes in [
        vec![],
        vec![0; 7],
        vec![0; 8],
        vec![0xff; 1000],
        saved(false, 69, 1, 5, 99),
        saved(false, 68, 1, 5, 0),
    ] {
        assert_eq!(
            check_leaf(&bytes),
            Err(NOT_VERIFIED),
            "{} bytes",
            bytes.len()
        );
    }
    // A saved file one byte short of whole words.
    let mut odd = saved(false, 69, 1, 5, 0);
    odd.pop();
    assert_eq!(check_leaf(&odd), Err(NOT_VERIFIED));
}

fn upstream(name: &str) -> Vec<u8> {
    let dir = std::env::var("ZISK_VERIFIER_FIXTURES").expect(
        "ZISK_VERIFIER_FIXTURES names the folder of tests/fixtures of ZisK's verifier crate",
    );
    std::fs::read(format!("{dir}/{name}")).unwrap()
}

/// ZisK's own test proof of its `fib_mod` program (Poseidon1, leaf), from `verifier/tests/fixtures`
/// of the ZisK commit this crate pins. It is not a block, so only the check is exercised: that
/// the STARK verifies, and what is reported as the program key and the root. The folder is not kept
/// here (about 1 MB of third-party data): `ZISK_VERIFIER_FIXTURES=<folder> cargo test -- --ignored`.
#[test]
#[ignore = "needs ZisK's own test proofs: set ZISK_VERIFIER_FIXTURES"]
fn zisks_own_leaf_proof_verifies_and_is_reported_in_the_plonk_input_form() {
    let bytes = upstream("poseidon1_leaf.bin");
    let facts = check_leaf(&bytes).expect("a real leaf proof verifies");
    // The program key of that proof, four big-endian words: the fixture's own json lists them.
    let json = String::from_utf8(upstream("poseidon1_program_vk.json")).unwrap();
    let words: Vec<u64> = json
        .trim()
        .trim_matches(['[', ']'])
        .split(',')
        .map(|w| w.trim().parse().unwrap())
        .collect();
    let expected: Vec<u8> = words.iter().flat_map(|w| w.to_be_bytes()).collect();
    assert_eq!(facts.program_vk.as_slice(), expected.as_slice());
    // The root is the Poseidon1 final circuit's, as 32 bytes written the way PINS writes `rootC`.
    assert_eq!(
        zk_sidecar::hex(&facts.root_c),
        "e9414e134bb6945a148a79d44c8e850e5ef582a2b0e8dbfb2428ff0a515a6e66"
    );
    // A changed byte in the proof, in its public values, and a proof cut short are refused.
    let mut flipped = bytes.clone();
    let mid = flipped.len() / 2;
    flipped[mid] ^= 1;
    assert_eq!(check_leaf(&flipped), Err(NOT_VERIFIED));
    let mut flipped = bytes.clone();
    flipped[16 + 8 * 5] ^= 1;
    assert_eq!(check_leaf(&flipped), Err(NOT_VERIFIED));
    assert_eq!(check_leaf(&bytes[..bytes.len() - 8]), Err(NOT_VERIFIED));
    // The compressed proof and the other families' proofs are not accepted as a leaf.
    for other in [
        "poseidon1_compressed.bin",
        "poseidon2_leaf.bin",
        "blake3_leaf.bin",
    ] {
        assert_eq!(check_leaf(&upstream(other)), Err(NOT_VERIFIED), "{other}");
    }
}
