// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The keys as words and the accumulators of a window (`SPEC.md` sections 4 and 6). The rest of
//! the accumulator, the fold's public values and the checks are in the crate `zk-fold-acc`
//! (`acc/src/lib.rs`), which `formal/` proves and which this crate re-exports.

use zk_fold_acc::{leaf_slots, step, Family, Words, ACC_0, P};

/// A 32-byte key (a program key, a final-circuit root or a fold root, as the sidecar's lines
/// write them) as four words, each the big-endian `u64` of 8 bytes in order. `None` when a word
/// is not below `P`, so the key has no field form.
pub fn key_words(bytes: &[u8; 32]) -> Option<Words> {
    let words: Words =
        core::array::from_fn(|i| u64::from_be_bytes(bytes[8 * i..8 * i + 8].try_into().unwrap()));
    words.iter().all(|&w| w < P).then_some(words)
}

/// The 32 bytes of a key given as four words.
pub fn key_bytes(words: &Words) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (chunk, w) in out.chunks_mut(8).zip(words) {
        chunk.copy_from_slice(&w.to_be_bytes());
    }
    out
}

/// The accumulators of the blocks whose hashes are `block_hashes`: `acc_0` to `acc_n`.
pub fn prefixes(family: &dyn Family, block_hashes: &[[u8; 32]]) -> Vec<Words> {
    let mut out = Vec::with_capacity(block_hashes.len() + 1);
    out.push(ACC_0);
    for h in block_hashes {
        let next = step(family, out.last().unwrap(), &leaf_slots(h));
        out.push(next);
    }
    out
}
