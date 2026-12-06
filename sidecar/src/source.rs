// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Where `verify3` finds a proof: by its SHA-256.
//!
//! The trait is the line between the check and whatever holds the proofs. The check asks for the
//! bytes a hash names and then checks the hash itself, so a source needs no trust: it can only
//! hand over the right bytes or the wrong ones, and the wrong ones are refused.

use std::collections::HashMap;

use sha2::{Digest, Sha256};

/// Something that can hand over a proof by the SHA-256 of its bytes.
pub trait ProofSource {
    /// The bytes whose SHA-256 is `sha`, or `None` when the source does not have them (or cannot
    /// get them in the time it has).
    fn get(&self, sha: &[u8; 32]) -> Option<Vec<u8>>;

    /// Told after `verify3` answered `ok` for the proof `sha`: the block hash it proves. A source
    /// that keeps an index from block hash to proof (the proof store) records it; the answer
    /// never depends on it. The default does nothing.
    fn verified(&self, _sha: &[u8; 32], _block_hash: &[u8; 32]) {}

    /// Told after `verifyFold` answered `ok` for a window: the block hashes it covers. A source
    /// that keeps proofs by block (the proof store) marks their proofs covered; the answer never
    /// depends on it. The default does nothing.
    fn covered(&self, _block_hashes: &[[u8; 32]]) {}
}

/// A source that holds nothing: every `verify3` asks it and is answered `the proof is not available`.
#[derive(Clone, Copy, Default, Debug)]
pub struct NoSource;

impl ProofSource for NoSource {
    fn get(&self, _: &[u8; 32]) -> Option<Vec<u8>> {
        None
    }
}

/// A source in memory, for tests.
#[derive(Clone, Default, Debug)]
pub struct MemorySource {
    held: HashMap<[u8; 32], Vec<u8>>,
}

impl MemorySource {
    /// An empty source.
    pub fn new() -> MemorySource {
        MemorySource::default()
    }

    /// Keeps `bytes` under their own SHA-256, and returns it.
    pub fn put(&mut self, bytes: Vec<u8>) -> [u8; 32] {
        let sha: [u8; 32] = Sha256::digest(&bytes).into();
        self.held.insert(sha, bytes);
        sha
    }

    /// Keeps `bytes` under `sha`, whatever their hash is: for the tests of a source that hands
    /// over the wrong bytes.
    pub fn put_under(&mut self, sha: [u8; 32], bytes: Vec<u8>) {
        self.held.insert(sha, bytes);
    }
}

impl ProofSource for MemorySource {
    fn get(&self, sha: &[u8; 32]) -> Option<Vec<u8>> {
        self.held.get(sha).cloned()
    }
}
