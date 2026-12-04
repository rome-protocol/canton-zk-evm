// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The families the tests run over. None of them is the fold's family, which is held
//! (`SPEC.md` section 5): two are the candidates, from ZisK's own fields crate unmodified, and one
//! is a stand-in that only the tests use.

#![allow(dead_code)]

use proofman_fields::{Blake3_8, Goldilocks, Hash, Poseidon1_16, PrimeField64};
use sha2::{Digest, Sha256};
use zk_fold::{Family, Words, P};

/// A candidate: ZisK's BLAKE3 family, `Blake3_8::linear_hash`.
pub struct Blake3Candidate;
/// A candidate: ZisK's Poseidon1 family, `Poseidon1_16::linear_hash`.
pub struct Poseidon1Candidate;
/// Not a candidate: SHA-256 of the elements' little-endian bytes, its four words reduced mod p.
pub struct StandIn;

fn zisk<H: Hash<Goldilocks>>(input: &[u64]) -> Words {
    let elements: Vec<Goldilocks> = input.iter().map(|&x| Goldilocks::from_u64(x)).collect();
    H::linear_hash(&elements).map(|x| x.as_canonical_u64())
}

impl Family for Blake3Candidate {
    fn name(&self) -> &'static str {
        "blake3"
    }
    fn linear_hash(&self, input: &[u64]) -> Words {
        zisk::<Blake3_8>(input)
    }
}

impl Family for Poseidon1Candidate {
    fn name(&self) -> &'static str {
        "Poseidon1"
    }
    fn linear_hash(&self, input: &[u64]) -> Words {
        zisk::<Poseidon1_16>(input)
    }
}

impl Family for StandIn {
    fn name(&self) -> &'static str {
        "stand-in"
    }
    fn linear_hash(&self, input: &[u64]) -> Words {
        let mut h = Sha256::new();
        for x in input {
            h.update(x.to_le_bytes());
        }
        let d = h.finalize();
        core::array::from_fn(|i| u64::from_le_bytes(d[8 * i..8 * i + 8].try_into().unwrap()) % P)
    }
}

/// The candidate named as ZisK's verifier names its family.
pub fn candidate(name: &str) -> &'static dyn Family {
    match name {
        "blake3" => &Blake3Candidate,
        "Poseidon1" => &Poseidon1Candidate,
        _ => panic!("no candidate family named {name}"),
    }
}

/// The test leaves of `SPEC.md` section 12: SHA-256 of the ASCII text `ostia-fold-acc-v1 leaf <i>`.
pub fn leaf(i: usize) -> [u8; 32] {
    Sha256::digest(format!("ostia-fold-acc-v1 leaf {i}")).into()
}

/// The window of the test leaves 1 to `n`.
pub fn window(n: usize) -> Vec<[u8; 32]> {
    (1..=n).map(leaf).collect()
}

/// This chain's program key and root, from `prover/fixtures/session.txt`, as words.
pub const PVK: Words = [
    0xce6e_ccb4_ad48_09d5,
    0x6526_7c86_e0f7_0052,
    0xfb3b_df8f_ec20_3dff,
    0xa563_4df5_2d42_98fe,
];
pub const ROOT: Words = [
    0xe941_4e13_4bb6_945a,
    0x148a_79d4_4c8e_850e,
    0x5ef5_82a2_b0e8_dbfb,
    0x2428_ff0a_515a_6e66,
];

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn bytes32(hex: &str) -> [u8; 32] {
    let hex = hex.trim().trim_start_matches("0x");
    assert_eq!(hex.len(), 64, "{hex}");
    core::array::from_fn(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
}
