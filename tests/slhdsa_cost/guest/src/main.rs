// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// One SLH-DSA-SHA2 check in ZisK (tests/slhdsa_cost/measure.sh). Input: set u8 (0x15 128s, 0x16 192s, 0x17 256s), mode u8 (0 fips205, 1 slh-dsa, 2 the SHA-256 accelerator
// 1,000 times), n u8 (0 or 1), then pk, sig and msg. Modes 0 and 1 run the crate's pure verify with the empty context n times. Output: the checks accepted (at mode 2, n).
#![no_main]
ziskos::entrypoint!(main);

use core::hint::black_box;
#[cfg(feature = "fips205")]
fn verify_fips205(set: u8, pk: &[u8], sig: &[u8], msg: &[u8]) -> bool {
    use fips205::traits::{SerDes, Verifier};
    macro_rules! check {
        ($set:ident) => {
            fips205::$set::PublicKey::try_from_bytes(pk.try_into().unwrap()).unwrap().verify(msg, sig.try_into().unwrap(), &[])
        };
    }
    match set {
        0x15 => check!(slh_dsa_sha2_128s),
        0x16 => check!(slh_dsa_sha2_192s),
        _ => check!(slh_dsa_sha2_256s),
    }
}

#[cfg(feature = "slh-dsa")]
fn verify_slh_dsa<P: slh_dsa::ParameterSet>(pk: &[u8], sig: &[u8], msg: &[u8]) -> bool {
    let pk = slh_dsa::VerifyingKey::<P>::try_from(pk).unwrap();
    pk.try_verify_with_context(msg, &[], &slh_dsa::Signature::<P>::try_from(sig).unwrap()).is_ok()
}

fn main() {
    let input = ziskos::io::read_slice();
    let (set, mode, n) = (input[0], input[1], input[2]);
    let mut ok = 0u32;
    if mode == 2 {
        let (mut state, block) = ([0u64; 4], [0x0123_4567_89AB_CDEFu64; 8]);
        for _ in 0..u32::from(n) * 1000 {
            ziskos::syscalls::syscall_sha256_f(black_box(&mut state), black_box(&block));
        }
        black_box(state);
        ok = u32::from(n);
    } else {
        let (pk_len, sig_len) = match set {
            0x15 => (32, 7856),
            0x16 => (48, 16224),
            _ => (64, 29792),
        };
        let (pk, rest) = input[3..].split_at(pk_len);
        let (sig, msg) = rest.split_at(sig_len);
        for _ in 0..n {
            let valid = match mode {
                #[cfg(feature = "fips205")]
                0 => verify_fips205(black_box(set), black_box(pk), black_box(sig), black_box(msg)),
                #[cfg(feature = "slh-dsa")]
                1 => match set {
                    0x15 => verify_slh_dsa::<slh_dsa::Sha2_128s>(black_box(pk), black_box(sig), black_box(msg)),
                    0x16 => verify_slh_dsa::<slh_dsa::Sha2_192s>(black_box(pk), black_box(sig), black_box(msg)),
                    _ => verify_slh_dsa::<slh_dsa::Sha2_256s>(black_box(pk), black_box(sig), black_box(msg)),
                },
                _ => panic!("mode"),
            };
            ok += u32::from(valid);
        }
    }
    ziskos::io::commit_slice(&ok.to_le_bytes());
}
