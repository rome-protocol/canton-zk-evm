// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! `verify3` and the key ranges on REAL Blake3 STARK proofs of this chain's program.
//!
//! The proofs are the fixtures of `prover/fixtures/stark-blake3/` (see its README): the Blake3 STARK of each of three
//! consecutive blocks of a throwaway chain, made by `prover/prove-one.sh` with `CZE_PROOF_KIND=stark`. `programVK` and `rootC`
//! in its manifest are the Blake3 pair (`programVK` and `rootC` of `prover/fixtures/blake3-key.txt`). Name another folder
//! of the same shape in `SIDECAR_STARK_FIXTURES` to run the tests on other proofs.
//!
//! The folder holds `manifest.json`, a list of cases, and the proof files it names:
//!
//! ```json
//! { "programVK": "<64 hex>", "rootC": "<64 hex>",
//!   "otherFamily": { "poseidon1Stark": "<file>", "block": 1 },
//!   "cases": [ { "name": "block1", "proof": "block1.stark", "number": 1,
//!                "blockHash": "<64 hex>", "header": "<hex>", "txs": "<hex>" } ] }
//! ```
//!
//! `programVK` and `rootC` are the pins the proofs were made under (the same 32 bytes as `PINS`
//! writes them). A case with `"number"` below the others' is "before N" in the downgrade test.
//! `otherFamily` names a Poseidon1 STARK of the block of that number: it must be refused.

mod common;

use common::*;
use serde_json::Value;
use sha2::{Digest, Sha256};
use zk_sidecar::{proof_facts, verify3, Config, Key, MemorySource};

struct Case {
    name: String,
    proof: Vec<u8>,
    number: u64,
    hash: [u8; 32],
    header: Vec<u8>,
    txs: Vec<u8>,
}

struct Fixtures {
    program_vk: [u8; 32],
    root_c: [u8; 32],
    cases: Vec<Case>,
    /// A Poseidon1 STARK of the block whose number is the second field.
    poseidon1: (Vec<u8>, u64),
}

fn fixtures() -> Fixtures {
    let dir = std::env::var("SIDECAR_STARK_FIXTURES").unwrap_or_else(|_| {
        format!(
            "{}/../prover/fixtures/stark-blake3",
            env!("CARGO_MANIFEST_DIR")
        )
    });
    let manifest: Value = serde_json::from_slice(
        &std::fs::read(format!("{dir}/manifest.json"))
            .unwrap_or_else(|e| panic!("no STARK fixtures in {dir}: {e}")),
    )
    .unwrap();
    let text = |v: &Value| v.as_str().unwrap().trim_start_matches("0x").to_string();
    let mut cases: Vec<Case> = manifest["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| Case {
            name: text(&c["name"]),
            proof: std::fs::read(format!("{dir}/{}", text(&c["proof"]))).unwrap(),
            number: c["number"].as_u64().unwrap(),
            hash: arr32(&text(&c["blockHash"])),
            header: unhex(&text(&c["header"])),
            txs: unhex(&text(&c["txs"])),
        })
        .collect();
    cases.sort_by_key(|c| c.number);
    let other = &manifest["otherFamily"];
    let poseidon1 = (
        std::fs::read(format!("{dir}/{}", text(&other["poseidon1Stark"]))).unwrap(),
        other["block"].as_u64().unwrap(),
    );
    Fixtures {
        program_vk: arr32(&text(&manifest["programVK"])),
        root_c: arr32(&text(&manifest["rootC"])),
        cases,
        poseidon1,
    }
}

fn answer(cfg: &Config, case: &Case, proof: &[u8]) -> String {
    let mut source = MemorySource::new();
    let sha = source.put(proof.to_vec());
    verify3(cfg, &source, &verify3_line(&sha, &case.header, &case.txs))
}

fn stark_cfg(f: &Fixtures) -> Config {
    Config::with_keys(vec![Key::stark(f.program_vk, f.root_c)]).unwrap()
}

#[test]
fn every_real_proof_is_accepted_and_commits_to_its_block() {
    let f = fixtures();
    let cfg = stark_cfg(&f);
    for c in &f.cases {
        let a = answer(&cfg, c, &c.proof);
        assert!(a.starts_with("ok "), "{}: {a}", c.name);
        assert!(a.contains(&hex(&c.hash)), "{}: {a}", c.name);
        // The public values have the layout the PLONK proof's have (words[0] == 0x20, the hash, zeros):
        // `ok` is only given when the sidecar read the hash out of them in that layout.
        assert_eq!(
            proof_facts(&cfg, &c.proof),
            format!(
                "ok {} {} {}",
                hex(&f.program_vk),
                hex(&f.root_c),
                hex(&c.hash)
            )
        );
    }
}

#[test]
fn a_changed_proof_wrong_pins_or_another_blocks_header_are_refused() {
    let f = fixtures();
    let cfg = stark_cfg(&f);
    let c = &f.cases[0];
    let mut flipped = c.proof.clone();
    let mid = flipped.len() / 2;
    flipped[mid] ^= 1;
    assert_eq!(answer(&cfg, c, &flipped), "no the proof does not verify");
    // A byte of the committed block hash, in the proof's publics: the file starts with three words and the program key (four
    // words), then come the publics, so the byte at 8 * 8 is in the words that hold the block hash.
    let mut publics = c.proof.clone();
    publics[8 * 8] ^= 1;
    assert_eq!(answer(&cfg, c, &publics), "no the proof does not verify");
    for at in [c.proof.len() / 4, c.proof.len() * 3 / 4] {
        let mut changed = c.proof.clone();
        changed[at] ^= 1;
        assert_eq!(answer(&cfg, c, &changed), "no the proof does not verify");
    }
    for (vk, rc) in [([0x01; 32], f.root_c), (f.program_vk, [0x01; 32])] {
        let other = Config::with_keys(vec![Key::stark(vk, rc)]).unwrap();
        assert_eq!(
            answer(&other, c, &c.proof),
            "no the proof was made by another program or ZisK release"
        );
    }
    if let Some(next) = f.cases.get(1) {
        let mut source = MemorySource::new();
        let sha = source.put(c.proof.clone());
        let line = verify3_line(&sha, &next.header, &next.txs);
        assert_eq!(
            verify3(&cfg, &source, &line),
            "no the header does not hash to the proven block hash"
        );
    }
}

#[test]
fn the_downgrade_is_refused_both_ways_on_real_proofs() {
    let f = fixtures();
    assert!(
        f.cases.len() >= 2,
        "the fixtures need a block before N and a block from N"
    );
    let (before, after) = (&f.cases[0], f.cases.last().unwrap());
    assert!(before.number < after.number);
    let n = after.number;
    // The same program key and root as a PLONK range before N and a STARK range from N.
    let cfg = Config::with_keys(vec![
        Key::new(f.program_vk, f.root_c, zk_sidecar::Release::V1_4_0).before_block(n),
        Key::stark(f.program_vk, f.root_c).from_block(n),
    ])
    .unwrap();
    assert!(answer(&cfg, after, &after.proof).starts_with("ok "));
    assert_eq!(
        answer(&cfg, before, &before.proof),
        "no a plain proof is not accepted for a block in a PLONK range"
    );
}

#[test]
fn the_proof_hash_is_the_sha256_of_the_file_and_the_file_is_not_changed_by_the_check() {
    let f = fixtures();
    let cfg = stark_cfg(&f);
    for c in &f.cases {
        let sha: [u8; 32] = Sha256::digest(&c.proof).into();
        let mut source = MemorySource::new();
        assert_eq!(source.put(c.proof.clone()), sha);
        let line = verify3_line(&sha, &c.header, &c.txs);
        assert!(verify3(&cfg, &source, &line).starts_with("ok "));
    }
}

#[test]
fn another_blocks_proof_is_refused_for_every_pair() {
    let f = fixtures();
    let cfg = stark_cfg(&f);
    for proof_of in &f.cases {
        for block in &f.cases {
            if proof_of.number == block.number {
                continue;
            }
            assert_eq!(
                answer(&cfg, block, &proof_of.proof),
                "no the header does not hash to the proven block hash",
                "the proof of {} for {}",
                proof_of.name,
                block.name
            );
        }
    }
}

#[test]
fn the_poseidon1_stark_and_a_wrapped_proof_are_refused() {
    let f = fixtures();
    let cfg = stark_cfg(&f);
    let (poseidon1, number) = &f.poseidon1;
    let c = f.cases.iter().find(|c| c.number == *number).unwrap();
    // The same block, proven in the other family: a real STARK that verifies under its own key, and is not this family's.
    assert_eq!(answer(&cfg, c, poseidon1), "no the proof does not verify");
    // The wrapped proof of a block, in each form it comes in: the 1,344 bytes raw, as hex text, and a saved SNARK file.
    let hex_text = std::fs::read_to_string(format!(
        "{}/../prover/fixtures/wrapped-proof.hex",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let raw = unhex(hex_text.trim());
    assert_eq!(raw.len(), 1344);
    let mut saved = b"ZISKPLNK".to_vec();
    saved.extend_from_slice(&c.proof);
    let wrapped = "no a wrapped proof is not accepted as a block's STARK";
    for form in [raw, hex_text.into_bytes(), saved] {
        assert_eq!(answer(&cfg, c, &form), wrapped);
    }
    assert!(proof_facts(&cfg, poseidon1).starts_with("no "));
}
