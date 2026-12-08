// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The check of a STARK proof of one block, over ZisK's own verifier (`zisk-verifier`, unmodified,
//! pinned by commit in `Cargo.toml`).
//!
//! The proof is the file `cargo-zisk` saves when it is asked for no SNARK wrap: a `vadcop_final`
//! leaf of the Blake3 family, the family of the STARK range. The check runs
//! `zisk-verifier`'s `blake3` module (`blake3::vadcop_final`, which `zisk_verifier::verify` selects
//! by the proof's hash family) under the release's own verification key for that family
//! (`vadcop_vk("blake3", false)`), compiled into `zisk-verifier`, never one the proof carries.
//!
//! **The family is a constant of this file ([`STARK_FAMILY`]), not a build feature and not a setting
//! of the key line.** A feature or a setting would let one sidecar build or one configuration accept
//! a different hash family, with other security parameters, under the same `1.4.0-stark` kind; the
//! constant makes the kind mean one family. A proof of another family is answered `no`, and the key
//! line still pins the root (the root of the Blake3 final circuit, `rootC` in `prover/fixtures/blake3-key.txt`), which
//! no other family's proof can carry. The fallback family, were it ever wanted, is a change of this
//! constant and of the pins, made as a new key range.
//!
//! **No SNARK wrap, ever.** ZisK lets a Blake3 key take an optional pilfflonk SNARK over BN254
//! (`common/src/hash_mode.rs`, `has_bn128_recursivef` at the pinned commit): a proof object that is
//! a SNARK, saved with the `ZISKPLNK` magic, or that is the 1,344-byte PLONK input, as raw bytes or
//! as hex, is refused here by name ([`WRAPPED`]) before anything else is read, and the check never
//! reads a SNARK key. The only proof this file accepts is the plain `vadcop_final` STARK, so BN254
//! cannot come back by a setting. What the check returns is what the proof states,
//! in the form the PLONK input has it: the program key and the root of the final circuit as 32
//! bytes (four 64-bit words, each written big-endian, as ZisK writes them into the PLONK input),
//! and the 64 public values as 64 slots of 8 little-endian bytes, which `committed_hash` reads.

use crate::select::{self, Gate};
use zisk_verifier::{decode_saved, vadcop_vk, verify, IS_VADCOP_FINAL_PROOF, ZISK_PUBLICS};

// The leaf flag and the fold flag (0) must differ for the two checks to tell the proofs apart (`select::leaf_gate`).
const _: () = assert!(IS_VADCOP_FINAL_PROOF != 0);

/// The hash family of the STARK range: ZisK's name for it, as a proof carries it (`blake3`, which
/// `zisk_verifier::hash_tag` and its `blake3` module use).
pub const STARK_FAMILY: &str = "blake3";

/// What `cargo-zisk` writes at the front of a saved SNARK proof (ZisK's `PLONK_FILE_MAGIC`,
/// `common/src/proof.rs` at the pinned commit): both its PLONK and its pilfflonk proofs, which are
/// BN254 SNARKs. A plain STARK is saved flat and its first word is 0 or 1, so no STARK starts so.
const SNARK_FILE_MAGIC: &[u8; 8] = b"ZISKPLNK";

/// The reason a wrapped proof is refused where a block's STARK is wanted.
pub const WRAPPED: &str = "a wrapped proof is not accepted as a block's STARK";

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

/// Whether the bytes are a SNARK-wrapped proof in a form this sidecar has ever been given one in:
/// a saved SNARK file (`ZISKPLNK` magic), or the 1,344-byte PLONK input, raw or as hex text
/// with an optional `0x` and white space around it.
pub(crate) fn is_wrapped(bytes: &[u8]) -> bool {
    if bytes.starts_with(SNARK_FILE_MAGIC) || bytes.len() == zk_verifier::ABI_LEN {
        return true;
    }
    // Only text that is hex all the way through can be the PLONK input as `wrapped-proof.hex` has it.
    std::str::from_utf8(bytes)
        .ok()
        .map(str::trim)
        .is_some_and(|t| {
            let t = t.strip_prefix("0x").unwrap_or(t);
            t.len() == 2 * zk_verifier::ABI_LEN && t.bytes().all(|c| c.is_ascii_hexdigit())
        })
}

/// Checks a leaf proof (`proof.stark`): that it is the Blake3 `vadcop_final` proof of a leaf,
/// and that its STARK verifies under the release's key for that family. A wrapped proof (a SNARK)
/// and a folded proof (an aggregate) are each refused with their own reason, before the STARK is
/// run; so is a compressed proof or one of another family. The caller pins the program key and
/// the root.
pub fn check_leaf(bytes: &[u8]) -> Result<StarkFacts, &'static str> {
    if is_wrapped(bytes) {
        return Err(WRAPPED);
    }
    let saved = decode_saved(bytes).map_err(|_| NOT_VERIFIED)?;
    let proof = &saved.proof;
    // A leaf's first public is the flag that tells it from a fold.
    match select::leaf_gate(
        proof.compressed,
        proof.hash == STARK_FAMILY,
        proof.public_values.first().copied(),
        IS_VADCOP_FINAL_PROOF,
    ) {
        Gate::Go => {}
        Gate::WrongKind => return Err(FOLD_AS_BLOCK),
        Gate::NotVerified => return Err(NOT_VERIFIED),
    }
    let key = vadcop_vk(STARK_FAMILY, false).ok_or(NOT_VERIFIED)?;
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
