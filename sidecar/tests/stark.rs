// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! `verify3` and the answers by kind. The logic is tested on a real block with the STARK stand-in
//! (`stand_in_proof`: made-up bytes with no STARK in them, read back by a check that replaces the
//! STARK check, see `tests/common/mod.rs`); the PLONK side of the downgrade tests is real (the
//! recorded proof of block 1). The STARK check itself is tested in `stark_check.rs`, and on real
//! proofs of our program in `stark_real.rs`, which waits for the fixtures.

mod common;

use common::*;
use sha2::{Digest, Sha256};
use zk_sidecar::{
    http, proof_facts, verify, verify2, verify3, Config, Key, MemorySource, NoSource, ProofSource,
    Release,
};

const PVK: [u8; 32] = [0xaa; 32];
const ROOT: [u8; 32] = [0xbb; 32];

const NOT_AVAILABLE: &str = "no the proof is not available";
const WRONG_HASH: &str = "no the proof does not match its hash";
const PLAIN_IN_PLONK: &str = "no a plain proof is not accepted for a block in a PLONK range";
const PLONK_IN_STARK: &str = "no a PLONK proof is not accepted for a block in a STARK range";
const NOT_THIS_BLOCK: &str = "no the proof's key is not valid for this block number";
const MALFORMED: &str = "no malformed input";

/// PLONK for the blocks before `n`, STARK from it, one program key, with the STARK stand-in and
/// a PLONK check that accepts anything (the block's proof is the stand-in's).
fn switch(n: u64) -> Config {
    Config::with_keys(vec![
        Key::new(PVK, ROOT, Release::V1_4_0).before_block(n),
        Key::stark(PVK, ROOT).from_block(n),
    ])
    .unwrap()
    .with_proof_check(accept_any)
    .with_stark_check(stand_in_stark_check)
}

/// A source with the stand-in proof of the real block, and the `verify3` line for it.
fn held(b: &RethBlock) -> (MemorySource, String) {
    let mut source = MemorySource::new();
    let sha = source.put(stand_in_proof(&PVK, &ROOT, &b.hash));
    (source, verify3_line(&sha, &b.header, &b.txs))
}

fn ok_line(b: &RethBlock) -> String {
    format!(
        "ok {} {} {} {} {} {} {} {} {} {}",
        hex(&PVK),
        hex(&ROOT),
        hex(&b.hash),
        hex(&b.parent),
        b.number,
        hex(&b.state_root),
        b.timestamp,
        b.gas_limit,
        b.gas_used,
        b.tx_count
    )
}

/// A `verify2` line for `abi` and the block `b`.
fn verify2_line(abi: &[u8], b: &RethBlock) -> String {
    let (p, h) = (hex(abi), hex(&b.header));
    let body = format!("{:010}{p}{:010}{h}{}", p.len(), h.len(), hex(&b.txs));
    format!("{}{body}", hex(&Sha256::digest(body.as_bytes())))
}

#[test]
fn a_stark_block_in_the_stark_range_is_answered_in_verify2s_form() {
    let b = reth_block();
    let (source, line) = held(&b);
    // The block is N: the first block of the STARK range.
    assert_eq!(verify3(&switch(b.number), &source, &line), ok_line(&b));
}

#[test]
fn the_answer_is_the_one_verify2_gives_for_the_same_block() {
    let b = reth_block();
    let (source, line) = held(&b);
    let plonk_cfg = Config::with_keys(vec![Key::new(PVK, ROOT, Release::V1_4_0)])
        .unwrap()
        .with_proof_check(accept_any);
    let plonk_line = verify2_line(&abi_for(&b.hash), &b);
    assert_eq!(
        verify2(&plonk_cfg, &plonk_line),
        verify3(&switch(b.number), &source, &line)
    );
}

#[test]
fn a_stark_of_a_block_before_n_is_refused_with_the_same_program_key_and_root() {
    let b = reth_block();
    let (source, line) = held(&b);
    // N is above the block: the block is in the PLONK range, and the STARK range has the same keys.
    assert_eq!(
        verify3(&switch(b.number + 1), &source, &line),
        PLAIN_IN_PLONK
    );
    assert_eq!(
        verify3(&switch(b.number + 1_000_000), &source, &line),
        PLAIN_IN_PLONK
    );
}

#[test]
fn a_block_in_no_range_is_refused() {
    let b = reth_block();
    let (source, line) = held(&b);
    // The STARK range is a closed one that does not reach the block, and no PLONK range does.
    let cfg = Config::with_keys(vec![Key::stark(PVK, ROOT)
        .from_block(b.number + 1)
        .before_block(b.number + 9)])
    .unwrap()
    .with_stark_check(stand_in_stark_check);
    assert_eq!(verify3(&cfg, &source, &line), NOT_THIS_BLOCK);
}

#[test]
fn a_plonk_proof_of_a_block_in_the_stark_range_is_refused_by_verify2_and_verify() {
    // The real PLONK proof of block 1 and its real block, under the real program key and root,
    // which both ranges carry. With the real proof check.
    let (s, b) = (session(), session_block());
    let cfg = |n: u64| {
        Config::with_keys(vec![
            Key::new(s.program_vk, s.root_c, Release::V1_4_0).before_block(n),
            Key::stark(s.program_vk, s.root_c).from_block(n),
        ])
        .unwrap()
    };
    let line = format!("{},{},{}", hex(&s.abi), hex(&b.header), hex(&b.txs));
    let line2 = verify2_line(&s.abi, &b);
    // N = 2: block 1 is in the PLONK range, and both verbs accept it.
    assert!(verify(&cfg(2), &line).starts_with("ok "));
    assert!(verify2(&cfg(2), &line2).starts_with("ok "));
    // N = 1: block 1 is in the STARK range, the same proof, the same keys: both refuse it.
    assert_eq!(verify(&cfg(1), &line), PLONK_IN_STARK);
    assert_eq!(verify2(&cfg(1), &line2), PLONK_IN_STARK);
}

#[test]
fn with_no_plonk_key_listed_a_plonk_proof_is_refused_and_says_why_in_a_stark_range() {
    let (s, b) = (session(), session_block());
    let line2 = verify2_line(&s.abi, &b);
    let only_stark = |from: u64| {
        Config::with_keys(vec![Key::stark(s.program_vk, s.root_c).from_block(from)]).unwrap()
    };
    assert_eq!(verify2(&only_stark(1), &line2), PLONK_IN_STARK);
    assert_eq!(
        verify2(&only_stark(2), &line2),
        "no the proof does not verify"
    );
}

#[test]
fn a_miss_in_the_source_is_not_available() {
    let b = reth_block();
    let (_, line) = held(&b);
    assert_eq!(
        verify3(&switch(1), &MemorySource::new(), &line),
        NOT_AVAILABLE
    );
    assert_eq!(verify3(&switch(1), &NoSource, &line), NOT_AVAILABLE);
}

/// A source that hands over whatever it was given, under any hash it is asked for.
struct Liar(Vec<u8>);
impl ProofSource for Liar {
    fn get(&self, _: &[u8; 32]) -> Option<Vec<u8>> {
        Some(self.0.clone())
    }
}

#[test]
fn an_object_with_the_wrong_hash_or_the_wrong_length_is_refused() {
    let b = reth_block();
    let (source, line) = held(&b);
    let cfg = switch(b.number);
    // The right bytes under their hash: accepted (the control).
    assert_eq!(verify3(&cfg, &source, &line), ok_line(&b));
    // Another proof's bytes handed over for the hash.
    let other = stand_in_proof(&PVK, &ROOT, &[1; 32]);
    assert_eq!(verify3(&cfg, &Liar(other), &line), WRONG_HASH);
    // One byte flipped, one byte too many, one too few, nothing, and more than the wire cap.
    let good = stand_in_proof(&PVK, &ROOT, &b.hash);
    let mut flipped = good.clone();
    flipped[95] ^= 1;
    let cases = [
        flipped,
        [good.clone(), vec![0]].concat(),
        good[..95].to_vec(),
        vec![],
        vec![7; (1 << 20) + 1],
    ];
    for bytes in cases {
        let n = bytes.len();
        assert_eq!(verify3(&cfg, &Liar(bytes), &line), WRONG_HASH, "{n} bytes");
    }
    // Held under its own hash but not a proof at all (the stand-in refuses a wrong length).
    let mut source = MemorySource::new();
    let sha = source.put(vec![1, 2, 3]);
    let line = verify3_line(&sha, &b.header, &b.txs);
    assert_eq!(
        verify3(&cfg, &source, &line),
        "no the proof does not verify"
    );
    // Held under its own hash, over the wire cap: refused before it is looked at.
    let sha = source.put(vec![7; (1 << 20) + 1]);
    let line = verify3_line(&sha, &b.header, &b.txs);
    assert_eq!(verify3(&cfg, &source, &line), WRONG_HASH);
}

#[test]
fn a_proof_with_other_pins_is_refused() {
    let b = reth_block();
    let mut source = MemorySource::new();
    let cfg = switch(b.number);
    for bytes in [
        stand_in_proof(&[0xcc; 32], &ROOT, &b.hash),
        stand_in_proof(&PVK, &[0xcc; 32], &b.hash),
    ] {
        let sha = source.put(bytes);
        let line = verify3_line(&sha, &b.header, &b.txs);
        assert_eq!(
            verify3(&cfg, &source, &line),
            "no the proof was made by another program or ZisK release"
        );
    }
}

#[test]
fn a_proof_of_another_block_is_refused() {
    let b = reth_block();
    let mut source = MemorySource::new();
    let sha = source.put(stand_in_proof(&PVK, &ROOT, &[9; 32]));
    let line = verify3_line(&sha, &b.header, &b.txs);
    assert_eq!(
        verify3(&switch(b.number), &source, &line),
        "no the header does not hash to the proven block hash"
    );
}

#[test]
fn a_transaction_list_that_does_not_match_is_refused() {
    let b = reth_block();
    let (source, _) = held(&b);
    let sha = {
        let mut s = MemorySource::new();
        s.put(stand_in_proof(&PVK, &ROOT, &b.hash))
    };
    let line = verify3_line(&sha, &b.header, &[]);
    assert_eq!(
        verify3(&switch(b.number), &source, &line),
        "no the transactions do not match the header's transactions root"
    );
}

#[test]
fn a_line_that_is_not_in_the_shape_is_refused() {
    let b = reth_block();
    let (source, line) = held(&b);
    let cfg = switch(b.number);
    let body = &line[64..];
    let rehash = |body: &str| format!("{}{body}", hex(&Sha256::digest(body.as_bytes())));
    let sha_hex = &body[..64];
    for bad in [
        // The hash differs, the line is shorter than the hash, a capital letter after the lowercasing.
        format!("{}{}", "0".repeat(64), body),
        line[..63].to_string(),
        String::new(),
        rehash(&body.to_uppercase()),
        // The proof hash is short, or not hex.
        rehash(&body[2..]),
        rehash(&format!("zz{}", &body[2..])),
        // A length that is not digits, reaches past the end, or a field (the header, or the rest) that is not whole bytes.
        rehash(&format!("{sha_hex}00000000x1")),
        rehash(&format!("{sha_hex}9999999999ab")),
        rehash(&format!("{sha_hex}0000000001a")),
        rehash(&format!("{sha_hex}0000000002abc")),
        // Nothing after the hash.
        rehash(sha_hex),
    ] {
        assert_eq!(verify3(&cfg, &source, &bad), MALFORMED, "{bad:.80}");
    }
}

#[test]
fn the_route_answers_verify3_with_the_body_as_the_line() {
    let b = reth_block();
    let (source, line) = held(&b);
    let cfg = switch(b.number);
    let call = |source: &dyn ProofSource, body: &[u8]| {
        http::route_with(
            &cfg,
            source,
            "POST",
            "/api/v1/external-call",
            Some("verify3"),
            body,
        )
    };
    assert_eq!(
        call(&source, line.as_bytes()),
        (200, hex(ok_line(&b).as_bytes()))
    );
    // `route` has no source: the proof is not available.
    let (status, body) = http::route(
        &cfg,
        "POST",
        "/api/v1/external-call",
        Some("verify3"),
        line.as_bytes(),
    );
    assert_eq!((status, body), (200, hex(NOT_AVAILABLE.as_bytes())));
    // A body that is not text.
    assert_eq!(call(&source, &[0xff]).0, 400);
}

#[test]
fn proof_facts_of_a_stand_in_stark_and_of_the_real_plonk_proof() {
    let b = reth_block();
    let cfg = switch(b.number);
    let stark = stand_in_proof(&PVK, &ROOT, &b.hash);
    assert_eq!(
        proof_facts(&cfg, &stark),
        format!("ok {} {} {}", hex(&PVK), hex(&ROOT), hex(&b.hash))
    );
    assert_eq!(
        proof_facts(&cfg, &stand_in_proof(&[1; 32], &ROOT, &b.hash)),
        "no the proof was made by another program or ZisK release"
    );
    // The real PLONK proof of block 1: raw, as hex text, with a prefix and a newline.
    let s = session();
    let cfg = Config::for_release(s.program_vk, s.root_c, Release::V1_4_0);
    let expected = format!(
        "ok {} {} {}",
        hex(&s.program_vk),
        hex(&s.root_c),
        hex(&s.block_hash)
    );
    assert_eq!(proof_facts(&cfg, &s.abi), expected);
    assert_eq!(
        proof_facts(&cfg, format!("{}\n", hex(&s.abi)).as_bytes()),
        expected
    );
    assert_eq!(
        proof_facts(&cfg, format!("0x{}", hex(&s.abi)).as_bytes()),
        expected
    );
    let mut flipped = s.abi.clone();
    flipped[10] ^= 1;
    assert_eq!(proof_facts(&cfg, &flipped), "no the proof does not verify");
    // A STARK-only list does not check a PLONK file: the real STARK check refuses the bytes.
    let only_stark = Config::with_keys(vec![Key::stark(s.program_vk, s.root_c)]).unwrap();
    assert_eq!(
        proof_facts(&only_stark, &s.abi),
        "no the proof does not verify"
    );
}

/// The no-wrap guard at `verify3`: a wrapped proof held under its own hash is refused by name, whatever
/// STARK check is installed (here the stand-in, which would answer `ok` to a 96-byte object), and a
/// PLONK-wrapped proof of the block (the recorded 1,344 bytes) is not taken for the block's STARK.
#[test]
fn verify3_refuses_a_wrapped_proof_by_name() {
    const WRAPPED: &str = "no a wrapped proof is not accepted as a block's STARK";
    let b = reth_block();
    let cfg = switch(b.number);
    let s = session();
    let hexed = hex(&s.abi);
    let mut saved_snark = b"ZISKPLNK".to_vec();
    saved_snark.extend(std::iter::repeat_n(3u8, 4096));
    for wrapped in [
        s.abi.clone(),
        hexed.clone().into_bytes(),
        format!("0x{hexed}\n").into_bytes(),
        saved_snark,
    ] {
        let mut source = MemorySource::new();
        let sha = source.put(wrapped);
        let line = verify3_line(&sha, &b.header, &b.txs);
        assert_eq!(verify3(&cfg, &source, &line), WRAPPED);
    }
    // The proof-facts command's check says the same for a saved SNARK, and refuses the PLONK input
    // where no PLONK key is listed.
    let only_stark = Config::with_keys(vec![Key::stark(s.program_vk, s.root_c)]).unwrap();
    let mut snark = b"ZISKPLNK".to_vec();
    snark.extend(std::iter::repeat_n(3u8, 64));
    assert_eq!(proof_facts(&only_stark, &snark), WRAPPED);
    assert_eq!(
        proof_facts(&only_stark, &s.abi),
        "no the proof does not verify"
    );
    // The stand-in still works beside it: the guard does not touch a STARK-shaped object.
    let (source, line) = held(&b);
    assert_eq!(verify3(&cfg, &source, &line), ok_line(&b));
}
