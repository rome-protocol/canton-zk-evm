// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The check of a STARK proof of one block, over ZisK's own verifier (`zisk-verifier`, unmodified,
//! pinned by commit in `Cargo.toml`).
//!
//! The proof is the file `cargo-zisk` saves when it is asked for no SNARK wrap: a `vadcop_final`
//! leaf of the Poseidon1 family. The key it is checked under is the release's own, compiled into
//! `zisk-verifier`, never one the proof carries. What the check returns is what the proof states,
//! in the form the PLONK input has it: the program key and the root of the final circuit as 32
//! bytes (four 64-bit words, each written big-endian, as ZisK writes them into the PLONK input),
//! and the 64 public values as 64 slots of 8 little-endian bytes, which `committed_hash` reads.

use zisk_verifier::{decode_saved, vadcop_vk, verify, IS_VADCOP_FINAL_PROOF, ZISK_PUBLICS};

/// What a checked leaf proof states.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StarkFacts {
    /// The key of the program that was proven (the ROM root).
    pub program_vk: [u8; 32],
    /// The root of the release's final circuit, which `zisk-verifier` has compiled in.
    pub root_c: [u8; 32],
    /// The 64 public values, 8 little-endian bytes each.
    pub public_values: [u8; 8 * ZISK_PUBLICS],
}

/// Four 64-bit words as 32 bytes, each word big-endian.
fn be_words(words: &[u64; 4]) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (chunk, word) in out.chunks_mut(8).zip(words) {
        chunk.copy_from_slice(&word.to_be_bytes());
    }
    out
}

const NOT_VERIFIED: &str = "the proof does not verify";

/// The reason a folded proof is refused where a block proof is wanted.
pub const FOLD_AS_BLOCK: &str = "a folded proof is not accepted as a block proof";

/// Checks a leaf proof (`proof.stark`): that it is the Poseidon1 `vadcop_final` proof of a leaf,
/// and that its STARK verifies under the release's key. A folded proof (an aggregate) is refused
/// with its own reason, before the STARK is run. The caller pins the program key and the root.
pub fn check_leaf(bytes: &[u8]) -> Result<StarkFacts, &'static str> {
    let saved = decode_saved(bytes).map_err(|_| NOT_VERIFIED)?;
    let proof = &saved.proof;
    // A leaf's first public is the flag that tells it from a fold.
    if !proof.compressed && proof.public_values.first() == Some(&0) {
        return Err(FOLD_AS_BLOCK);
    }
    if proof.compressed
        || proof.hash != "Poseidon1"
        || proof.public_values.first() != Some(&IS_VADCOP_FINAL_PROOF)
    {
        return Err(NOT_VERIFIED);
    }
    let key = vadcop_vk("Poseidon1", false).ok_or(NOT_VERIFIED)?;
    let verified = verify(proof, &key).map_err(|_| NOT_VERIFIED)?;
    if verified.is_aggregate != Some(false) {
        return Err(NOT_VERIFIED);
    }
    let mut public_values = [0u8; 8 * ZISK_PUBLICS];
    for (slot, word) in public_values.chunks_mut(8).zip(verified.outputs) {
        slot.copy_from_slice(&word.to_le_bytes());
    }
    Ok(StarkFacts {
        program_vk: be_words(&verified.program_vk),
        root_c: be_words(&key),
        public_values,
    })
}
