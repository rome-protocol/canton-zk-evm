// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The switch list with the real keys: a PLONK range before N under today's program key and root
//! (`PINS`), and a STARK range from N under the Blake3 pair (`programVK` and `rootC` of `prover/fixtures/blake3-key.txt`),
//! which is a different program key and a different root. The list is built from the key lines the
//! sidecar's command line takes, so the lines themselves are checked. The STARK check is the stand-in
//! of `common` (the real Blake3 check is in `stark_check.rs`); what is tested here is the list and the
//! answers by range with two different pairs.

mod common;

use common::*;
use zk_sidecar::{verify2, verify3, Config, Key, Kind, MemorySource};

fn pin(name: &str) -> String {
    let pins = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../PINS")).unwrap();
    pins.lines()
        .find_map(|l| l.strip_prefix(&format!("{name}=")))
        .unwrap_or_else(|| panic!("PINS has no {name}"))
        .trim()
        .to_string()
}

/// A value of the Blake3 key's record, `prover/fixtures/blake3-key.txt`.
fn blake3(name: &str) -> String {
    let rec = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../prover/fixtures/blake3-key.txt"
    ))
    .unwrap();
    rec.lines()
        .find_map(|l| l.strip_prefix(&format!("{name}=")))
        .unwrap_or_else(|| panic!("blake3-key.txt has no {name}"))
        .trim()
        .to_string()
}

/// The two key lines of the switch at block `n`, from the pins.
fn lines(n: u64) -> (String, String) {
    (
        format!(
            "{}:{}:1.4.0@..{n}",
            pin("GUEST_PROGRAM_VK"),
            pin("GUEST_ROOT_C")
        ),
        format!(
            "{}:{}:1.4.0-stark@{n}..",
            blake3("programVK"),
            blake3("rootC")
        ),
    )
}

#[test]
fn the_pins_of_the_two_ranges_are_two_different_pairs() {
    assert_ne!(pin("GUEST_PROGRAM_VK"), blake3("programVK"));
    assert_ne!(pin("GUEST_ROOT_C"), blake3("rootC"));
}

#[test]
fn the_switch_list_with_the_real_pins_loads_in_either_order() {
    let (p, s) = lines(5000);
    let (p, s) = (Key::parse(&p).unwrap(), Key::parse(&s).unwrap());
    assert_eq!(s.kind, Kind::Stark);
    assert_eq!(p.kind, Kind::Plonk);
    assert_eq!(hex(&s.program_vk), blake3("programVK")[2..]);
    assert_eq!(hex(&s.root_c), blake3("rootC")[2..]);
    assert_eq!(hex(&p.program_vk), pin("GUEST_PROGRAM_VK")[2..]);
    for list in [vec![p, s], vec![s, p]] {
        let cfg = Config::with_keys(list).unwrap();
        assert_eq!(cfg.keys_of(Kind::Plonk).count(), 1);
        assert_eq!(cfg.keys_of(Kind::Stark).count(), 1);
    }
}

#[test]
fn a_block_is_answered_by_its_range_under_the_two_pairs() {
    let b = reth_block();
    let pairs = |n: u64| {
        let (p, s) = lines(n);
        Config::with_keys(vec![Key::parse(&p).unwrap(), Key::parse(&s).unwrap()])
            .unwrap()
            .with_proof_check(accept_any)
            .with_stark_check(stand_in_stark_check)
    };
    let stark = Key::parse(&lines(b.number).1).unwrap();
    let proof = stand_in_proof(&stark.program_vk, &stark.root_c, &b.hash);
    let mut source = MemorySource::new();
    let sha = source.put(proof);
    let line = verify3_line(&sha, &b.header, &b.txs);
    // The block is in the STARK range: the Blake3 pair is accepted.
    let answer = verify3(&pairs(b.number), &source, &line);
    assert!(
        answer.starts_with(&format!(
            "ok {} {} {}",
            &blake3("programVK")[2..],
            &blake3("rootC")[2..],
            hex(&b.hash)
        )),
        "{answer}"
    );
    // The block is in the PLONK range: the same proof is refused, by name.
    assert_eq!(
        verify3(&pairs(b.number + 1), &source, &line),
        "no a plain proof is not accepted for a block in a PLONK range"
    );
    // Today's pair is not a STARK key: a proof that carries it is another program's, in the STARK range.
    let old = Key::parse(&lines(b.number).0).unwrap();
    let mut source = MemorySource::new();
    let sha = source.put(stand_in_proof(&old.program_vk, &old.root_c, &b.hash));
    assert_eq!(
        verify3(
            &pairs(b.number),
            &source,
            &verify3_line(&sha, &b.header, &b.txs)
        ),
        "no the proof was made by another program or ZisK release"
    );
    // And a PLONK proof of a block in the STARK range is refused by `verify2`, as before.
    let mut abi = abi_for(&b.hash);
    abi[768..800].copy_from_slice(&old.program_vk);
    abi[800..832].copy_from_slice(&old.root_c);
    let (hx, hh) = (hex(&abi), hex(&b.header));
    let body = format!("{:010}{hx}{:010}{hh}{}", hx.len(), hh.len(), hex(&b.txs));
    let l2 = format!("{}{body}", {
        use sha2::{Digest, Sha256};
        hex(&Sha256::digest(body.as_bytes()))
    });
    assert_eq!(
        verify2(&pairs(b.number), &l2),
        "no a PLONK proof is not accepted for a block in a STARK range"
    );
}
