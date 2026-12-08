// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The signature hash and the transaction hash.

use crate::error::Error;
use crate::tx::{build, split_proof, FrameTx, Mode};
use crate::u256::Word;
use crate::{Keccak, MAX_FRAMES};

/// `keccak(0x06 || rlp(tx'))`, where `tx'` is the transaction with each proof frame's `data`
/// replaced by `[claim (64 bytes), len(proof)]`. It covers every field but the proof bytes.
/// `Err(NonceKeysNotEmpty)` if `nonce_keys` is not empty.
pub fn sig_hash(tx: &FrameTx<'_>, keccak: Keccak) -> Result<Word, Error> {
    Ok(build(tx, true)?.hash(keccak))
}

/// `keccak(0x06 || rlp([sig_hash, witness_hash]))`, `witness_hash` the keccak of the
/// concatenated keccak of each proof, in order, duplicates included.
pub fn tx_hash(tx: &FrameTx<'_>, keccak: Keccak) -> Result<Word, Error> {
    let sig = sig_hash(tx, keccak)?;
    let mut digests = [[0u8; 32]; MAX_FRAMES];
    let mut n = 0;
    for f in tx.frames().iter().filter(|f| f.mode == Mode::Proof) {
        digests[n] = keccak(&[split_proof(f.data).1]);
        n += 1;
    }
    Ok(tx_hash_from_digests(&sig, &digests[..n], keccak))
}

/// The same from the signature hash and the proofs' digests alone: a stripped transaction keeps
/// its hash.
pub fn tx_hash_from_digests(sig_hash: &Word, proof_digests: &[Word], keccak: Keccak) -> Word {
    let mut parts: [&[u8]; MAX_FRAMES] = [&[]; MAX_FRAMES];
    let n = proof_digests.len().min(MAX_FRAMES);
    for (slot, d) in parts.iter_mut().zip(proof_digests) {
        *slot = d;
    }
    let witness = keccak(&parts[..n]);
    let head: &[u8] = &[0x06, 0xf8, 0x42, 0xa0];
    keccak(&[head, sig_hash.as_slice(), &[0xa0], witness.as_slice()])
}
