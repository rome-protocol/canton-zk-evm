// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// `run` against a second implementation, fips205 0.5.0, on the vector file and on mutated copies of its valid inputs.
mod common;
use common::*;
use fips205::traits::{SerDes, Verifier};
use ostia_slhdsa::{run, Settings, ADDR_SLHDSA128S, ADDR_SLHDSA192S};

macro_rules! fips205_says {
    ($set:ident, $input:expr) => {{
        use fips205::$set::{PublicKey, PK_LEN, SIG_LEN};
        let input: &[u8] = $input;
        let pk: [u8; PK_LEN] = input[..PK_LEN].try_into().unwrap();
        let sig: [u8; SIG_LEN] = input[PK_LEN..PK_LEN + SIG_LEN].try_into().unwrap();
        PublicKey::try_from_bytes(pk)
            .map(|k| k.verify(&input[PK_LEN + SIG_LEN..], &sig, b""))
            .unwrap_or(false)
    }};
}

/// fips205's answer for the precompile's input (empty context); false for anything shorter than the fixed part.
fn second(addr: u8, input: &[u8]) -> bool {
    if input.len() < fixed_len(addr) {
        return false;
    }
    match addr {
        ADDR_SLHDSA128S => fips205_says!(slh_dsa_sha2_128s, input),
        ADDR_SLHDSA192S => fips205_says!(slh_dsa_sha2_192s, input),
        _ => fips205_says!(slh_dsa_sha2_256s, input),
    }
}

fn ours(addr: u8, s: &Settings, input: &[u8]) -> bool {
    run(addr, s, input, u64::MAX).unwrap().1[31] == 1
}

#[test]
fn both_implementations_agree_on_the_vector_file_and_on_mutations() {
    let (s, vectors) = load_vectors();
    let mut rng = Rng(0x6469_6666);
    let (mut valid_seen, mut mutated) = (0, 0);
    for v in &vectors {
        let ours_word = ours(v.addr, &s, &v.input);
        assert_eq!(
            ours_word,
            second(v.addr, &v.input),
            "file vector, addr {:#x}, {} bytes",
            v.addr,
            v.input.len()
        );
        if ours_word {
            valid_seen += 1;
            // Mutated copies of the valid inputs under 2 KB of message: one flipped bit anywhere, a cut, a growth
            if v.input.len() > fixed_len(v.addr) + 2048 {
                continue;
            }
            for _ in 0..6 {
                let mut m = v.input.clone();
                let at = rng.below(m.len());
                m[at] ^= 1 << rng.below(8);
                assert_eq!(
                    ours(v.addr, &s, &m),
                    second(v.addr, &m),
                    "bit {at}, addr {:#x}",
                    v.addr
                );
                mutated += 1;
            }
            let cut = v.input[..v.input.len() - 1 - rng.below(64)].to_vec();
            assert_eq!(ours(v.addr, &s, &cut), second(v.addr, &cut));
            let mut grown = v.input.clone();
            grown.push(0);
            assert_eq!(ours(v.addr, &s, &grown), second(v.addr, &grown));
        }
    }
    assert!(
        valid_seen == 29 && mutated == 156,
        "{valid_seen} valid, {mutated} mutated"
    );
}
