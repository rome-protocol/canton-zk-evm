// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! `verifyFold`: the check of a folded proof of a window of blocks (`fold/SPEC.md` section 9).
//!
//! Two steps, in this order. The proof must verify under the fold root of the sidecar's own fold
//! range that covers the whole window, as a fold (ZisK's own verifier, unmodified, with the root as
//! the key; never a key the proof carries). Then its outputs must pass `zk-fold`'s `check_window`
//! for the window's hashes under the range's program key and final-circuit root.
//!
//! The family is the fold's own, Blake3 ([`stark::STARK_FAMILY`]), and a wrapped proof is never a
//! fold. The chain id of the line is read (20 digits) and not used: the sidecar is configured for
//! one chain, and the window's block hashes are what the fold binds.

use sha2::{Digest, Sha256};
use zisk_verifier::{decode_saved, verify, IS_VADCOP_FINAL_PROOF};
use zk_fold::family::FIXED;
use zk_fold::{check_window, key_words, Outputs, Refusal};

use crate::{
    fixed, hex, length_prefixed, stark, unhex, Config, Kind, HASH_LEN, MALFORMED, MAX_PROOF_BYTES,
};

/// The reason a block's proof is refused where a fold is wanted.
pub const BLOCK_AS_FOLD: &str = "a block proof is not accepted as a folded proof";
/// The reason no fold range of the sidecar's list takes the window.
pub const NO_FOLD_KEY: &str = "no fold key covers the window";
/// The reason a window starts in a fold range and ends outside it.
pub const CROSSES_SWITCH: &str = "the window crosses a key switch";
const NOT_VERIFIED: &str = "the proof does not verify";

/// Decimal digits of the chain id, and of the first block and the count, in a `verifyFold` line.
const CHAIN_DIGITS: usize = 20;
const NUMBER_DIGITS: usize = 10;

/// Checks that `bytes` is a Blake3 fold that verifies under `fold_root`, and returns its 64
/// outputs. A block's proof (the leaf flag) is refused with its own reason before the STARK runs;
/// so is anything that is not a plain Blake3 `vadcop_final` proof, wrapped proofs included.
pub fn check_fold(bytes: &[u8], fold_root: &[u8; 32]) -> Result<Outputs, &'static str> {
    if stark::is_wrapped(bytes) {
        return Err(NOT_VERIFIED);
    }
    let saved = decode_saved(bytes).map_err(|_| NOT_VERIFIED)?;
    let proof = &saved.proof;
    if !proof.compressed && proof.public_values.first() == Some(&IS_VADCOP_FINAL_PROOF) {
        return Err(BLOCK_AS_FOLD);
    }
    // A fold's first public is 0, the flag that tells it from a leaf.
    if proof.compressed
        || proof.hash != stark::STARK_FAMILY
        || proof.public_values.first() != Some(&0)
    {
        return Err(NOT_VERIFIED);
    }
    let root = key_words(fold_root).ok_or(NOT_VERIFIED)?;
    let verified = verify(proof, &root).map_err(|_| NOT_VERIFIED)?;
    if verified.is_aggregate != Some(true) || verified.program_vk != root {
        return Err(NOT_VERIFIED);
    }
    Ok(verified.outputs)
}

/// `n` decimal digits off the front of `rest`, as a number, and what is left.
fn number<const N: usize>(rest: &str) -> Result<(u64, &str), &'static str> {
    let digits = rest.get(..N).ok_or(MALFORMED)?;
    digits
        .bytes()
        .all(|c| c.is_ascii_digit())
        .then_some(())
        .ok_or(MALFORMED)?;
    Ok((digits.parse().map_err(|_| MALFORMED)?, &rest[N..]))
}

fn fold_line(cfg: &Config, line: &str) -> Result<String, String> {
    let (hash, body) = (line.get(..HASH_LEN).ok_or(MALFORMED)?, &line[HASH_LEN..]);
    (hex(&Sha256::digest(body.as_bytes())) == hash)
        .then_some(())
        .ok_or(MALFORMED)?;
    let (_chain, rest) = number::<CHAIN_DIGITS>(body)?;
    let (first, rest) = number::<NUMBER_DIGITS>(rest)?;
    let (count, rest) = number::<NUMBER_DIGITS>(rest)?;
    let mut keys = [[0u8; 32]; 3];
    let mut rest = rest;
    for key in &mut keys {
        *key = fixed(rest.get(..HASH_LEN).ok_or(MALFORMED)?)?;
        rest = &rest[HASH_LEN..];
    }
    let [program_vk, root_c, fold_root] = keys;
    let (proof_hex, rest) = length_prefixed(rest)?;
    // What is left is exactly `count` hashes of 64 characters, checked before anything is decoded.
    let want = usize::try_from(count)
        .ok()
        .and_then(|c| c.checked_mul(HASH_LEN))
        .ok_or(MALFORMED)?;
    (rest.len() == want).then_some(()).ok_or(MALFORMED)?;
    if count < 2 {
        return Err(Refusal::TooFewLeaves.to_string());
    }
    let last = first + count - 1;
    let key = cfg
        .keys_of(Kind::Fold { fold_root })
        .find(|k| {
            k.kind == Kind::Fold { fold_root }
                && k.program_vk == program_vk
                && k.root_c == root_c
                && k.covers(first)
        })
        .ok_or(NO_FOLD_KEY)?;
    if !key.covers(last) {
        return Err(CROSSES_SWITCH.to_string());
    }
    let proof = unhex(proof_hex).ok_or(MALFORMED)?;
    (proof.len() <= MAX_PROOF_BYTES)
        .then_some(())
        .ok_or(MALFORMED)?;
    let hashes: Vec<[u8; 32]> = unhex(rest)
        .ok_or(MALFORMED)?
        .chunks_exact(32)
        .map(|h| h.try_into().unwrap())
        .collect();
    let outputs = cfg.check_fold(&proof, &fold_root)?;
    let words = |k: &[u8; 32]| key_words(k).ok_or(Refusal::OtherKeys);
    let window = words(&program_vk)
        .and_then(|vk| words(&root_c).map(|rc| (vk, rc)))
        .and_then(|(vk, rc)| check_window(FIXED, &outputs, &hashes, &vk, &rc));
    window.map_err(|refusal| refusal.to_string())?;
    Ok(format!(
        "ok {} {} {} {first} {count}",
        hex(&program_vk),
        hex(&root_c),
        hex(&fold_root)
    ))
}

/// `verifyFold`: the line is `H` + `B`, `H` the SHA-256 of `B` as 64 lowercase hex digits, `B` the
/// chain id (20 digits), the window's first block and its block count (10 digits each), the program
/// key, the final-circuit root and the fold root (64 hex digits each), the folded proof behind its
/// length (10 digits, then the proof as hex), then the window's `count` block hashes, 64 hex digits
/// each, in order. The answer is `ok <programVK> <rootC> <foldRoot> <first> <count>` or
/// `no <reason>`; it is a pure function of the line and the sidecar's keys.
pub fn verify_fold(cfg: &Config, line: &str) -> String {
    match fold_line(cfg, line) {
        Ok(answer) => answer,
        Err(reason) => format!("no {reason}"),
    }
}

/// The block hashes of the window of a `verifyFold` line that was answered `ok`: the last `count`
/// hashes of the line, `count` being the answer's last field. Empty for a `no` or for anything that
/// does not fit the line.
pub fn covered_hashes(line: &str, answer: &str) -> Vec<[u8; 32]> {
    let mut fields = answer.split(' ');
    if fields.next() != Some("ok") {
        return Vec::new();
    }
    let count: Option<usize> = fields.nth(4).and_then(|c| c.parse().ok());
    let tail = count
        .and_then(|c| c.checked_mul(HASH_LEN))
        .and_then(|n| line.len().checked_sub(n))
        .and_then(|at| line.get(at..));
    tail.and_then(unhex)
        .map(|bytes| {
            bytes
                .chunks_exact(32)
                .map(|h| h.try_into().unwrap())
                .collect()
        })
        .unwrap_or_default()
}
