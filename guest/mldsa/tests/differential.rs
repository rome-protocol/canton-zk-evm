// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// `run` against a second implementation, fips204 0.5.0, on the vector file and on mutated copies of its valid inputs.
mod common;
use common::*;
use fips204::traits::{SerDes, Verifier};
use ostia_mldsa::{run, Settings, ADDR_MLDSA44, ADDR_MLDSA65};

/// fips204's answer for the EIP-8355 input (empty context); false for anything shorter than the fixed part.
fn second(addr: u8, input: &[u8]) -> bool {
    let fixed = fixed_len(addr);
    if input.len() < fixed {
        return false;
    }
    if addr == ADDR_MLDSA44 {
        use fips204::ml_dsa_44::{PublicKey, PK_LEN, SIG_LEN};
        let pk: [u8; PK_LEN] = input[..PK_LEN].try_into().unwrap();
        let sig: [u8; SIG_LEN] = input[PK_LEN..PK_LEN + SIG_LEN].try_into().unwrap();
        PublicKey::try_from_bytes(pk)
            .map(|k| k.verify(&input[fixed..], &sig, b""))
            .unwrap_or(false)
    } else if addr == ADDR_MLDSA65 {
        use fips204::ml_dsa_65::{PublicKey, PK_LEN, SIG_LEN};
        let pk: [u8; PK_LEN] = input[..PK_LEN].try_into().unwrap();
        let sig: [u8; SIG_LEN] = input[PK_LEN..PK_LEN + SIG_LEN].try_into().unwrap();
        PublicKey::try_from_bytes(pk)
            .map(|k| k.verify(&input[fixed..], &sig, b""))
            .unwrap_or(false)
    } else {
        use fips204::ml_dsa_87::{PublicKey, PK_LEN, SIG_LEN};
        assert_eq!((PK_LEN, SIG_LEN), (2592, 4627));
        let pk: [u8; PK_LEN] = input[..PK_LEN].try_into().unwrap();
        let sig: [u8; SIG_LEN] = input[PK_LEN..PK_LEN + SIG_LEN].try_into().unwrap();
        PublicKey::try_from_bytes(pk)
            .map(|k| k.verify(&input[fixed..], &sig, b""))
            .unwrap_or(false)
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
            if v.input.len() > 20_000 {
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
        valid_seen >= 30 && mutated >= 150,
        "{valid_seen} valid, {mutated} mutated"
    );
}
