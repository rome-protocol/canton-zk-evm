// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Writes vectors/slhdsa.json to stdout: signed valid, invalid and malformed inputs for 0x15, 0x16 and 0x17 from a fixed public seed, signed by
//! fips205 (the deterministic variant: no random generator is drawn), with the expected word and gas worked out here from how each case was made
//! and the settings in the file's head, not by calling the crate or slh-dsa. CI makes the file again and fails on any difference.
//! `cargo run --locked --release --features vectors --bin slhdsa-vectors > vectors/slhdsa.json`
use fips205::traits::{KeyGen, SerDes, Signer};
use fips205::{slh_dsa_sha2_128s as s128, slh_dsa_sha2_192s as s192, slh_dsa_sha2_256s as s256};
use std::fmt::Write;

/// The fixed public seed ("OstiaSLH" in ASCII). Nothing here is secret.
const SEED: u64 = 0x4f73_7469_6153_4c48;
/// Settings A: the settings the file's gas is under.
const TIME: u64 = 100;
const PER_WORD: u64 = 6;

struct Rng(u64);
impl Rng {
    // splitmix64
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn bytes<const N: usize>(&mut self) -> [u8; N] {
        let mut out = [0u8; N];
        for chunk in out.chunks_mut(8) {
            let v = self.next().to_le_bytes();
            chunk.copy_from_slice(&v[..chunk.len()]);
        }
        out
    }
    fn vec(&mut self, n: usize) -> Vec<u8> {
        let mut out = vec![0u8; n];
        for chunk in out.chunks_mut(8) {
            let v = self.next().to_le_bytes();
            chunk.copy_from_slice(&v[..chunk.len()]);
        }
        out
    }
}

/// One parameter set: its address, sizes, base gas under settings A, and the message lengths at the edges of its message hash's blocks
/// (SHA-256 over 50 + L bytes at 128s; SHA-512 over 74 + L bytes at 192s and 98 + L bytes at 256s).
struct Level {
    addr: u8,
    pk_len: usize,
    sig_len: usize,
    base: u64,
    edges: &'static [usize],
}
const LEVELS: [Level; 3] = [
    Level {
        addr: 0x15,
        pk_len: 32,
        sig_len: 7856,
        base: 1000,
        edges: &[5, 6, 69, 70],
    },
    Level {
        addr: 0x16,
        pk_len: 48,
        sig_len: 16224,
        base: 2000,
        edges: &[37, 38],
    },
    Level {
        addr: 0x17,
        pk_len: 64,
        sig_len: 29792,
        base: 3000,
        edges: &[13, 14],
    },
];

enum Signer3 {
    S128(s128::PrivateKey),
    S192(s192::PrivateKey),
    S256(s256::PrivateKey),
}

struct Key {
    pk: Vec<u8>,
    sk: Signer3,
}

fn keygen(l: &Level, rng: &mut Rng) -> Key {
    match l.addr {
        0x15 => {
            let (pk, sk) = s128::KG::keygen_from_seed(
                &rng.bytes::<16>(),
                &rng.bytes::<16>(),
                &rng.bytes::<16>(),
            );
            Key {
                pk: pk.into_bytes().to_vec(),
                sk: Signer3::S128(sk),
            }
        }
        0x16 => {
            let (pk, sk) = s192::KG::keygen_from_seed(
                &rng.bytes::<24>(),
                &rng.bytes::<24>(),
                &rng.bytes::<24>(),
            );
            Key {
                pk: pk.into_bytes().to_vec(),
                sk: Signer3::S192(sk),
            }
        }
        _ => {
            let (pk, sk) = s256::KG::keygen_from_seed(
                &rng.bytes::<32>(),
                &rng.bytes::<32>(),
                &rng.bytes::<32>(),
            );
            Key {
                pk: pk.into_bytes().to_vec(),
                sk: Signer3::S256(sk),
            }
        }
    }
}

/// The deterministic signature (opt_rand = PK.seed) of `msg` with the empty context.
fn sign(k: &Key, msg: &[u8]) -> Vec<u8> {
    match &k.sk {
        Signer3::S128(sk) => sk.try_sign(msg, &[], false).expect("sign").to_vec(),
        Signer3::S192(sk) => sk.try_sign(msg, &[], false).expect("sign").to_vec(),
        Signer3::S256(sk) => sk.try_sign(msg, &[], false).expect("sign").to_vec(),
    }
}

fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        write!(s, "{x:02x}").unwrap();
    }
    s
}

struct Out(Vec<String>);
impl Out {
    /// `valid`: the expected word is 1. Gas worked out from the construction and settings A.
    fn push(&mut self, l: &Level, input: &[u8], valid: bool) {
        let msg = input.len().saturating_sub(l.pk_len + l.sig_len) as u64;
        let gas = l.base + PER_WORD * msg.div_ceil(32);
        let mut word = [0u8; 32];
        word[31] = u8::from(valid);
        self.0.push(format!(
            "    {{\"addr\": \"0x{:02x}\", \"input\": \"{}\", \"output\": \"{}\", \"gas\": {}}}",
            l.addr,
            hex(input),
            hex(&word),
            gas
        ));
    }
}

fn cat(pk: &[u8], sig: &[u8], msg: &[u8]) -> Vec<u8> {
    [pk, sig, msg].concat()
}

fn main() {
    let mut rng = Rng(SEED);
    let mut out = Out(Vec::new());
    // Each set keeps one valid input to give to the other two addresses.
    let mut cross: Vec<Vec<u8>> = Vec::new();
    for l in &LEVELS {
        let key = keygen(l, &mut rng);
        // Valid, at the message lengths of the gas words and of the edges of the message hash's blocks
        for n in [0usize, 1, 31, 32, 33, 1024, 102_400].iter().chain(l.edges) {
            let msg = rng.vec(*n);
            out.push(l, &cat(&key.pk, &sign(&key, &msg), &msg), true);
        }
        let msg32 = rng.vec(32);
        let sig32 = sign(&key, &msg32);
        let valid32 = cat(&key.pk, &sig32, &msg32);
        // Bad signature: one bit in the first byte (the randomizer), the middle and the last byte (the hypertree)
        for at in [0, l.sig_len / 2, l.sig_len - 1] {
            let mut sig = sig32.clone();
            sig[at] ^= 1;
            out.push(l, &cat(&key.pk, &sig, &msg32), false);
        }
        // Bad message
        let mut bad = valid32.clone();
        *bad.last_mut().unwrap() ^= 1;
        out.push(l, &bad, false);
        // Bad key: one bit in PK.root (the last byte)
        let mut pk = key.pk.clone();
        pk[l.pk_len - 1] ^= 1;
        out.push(l, &cat(&pk, &sig32, &msg32), false);
        // All zero key and signature
        out.push(
            l,
            &cat(&vec![0; l.pk_len], &vec![0; l.sig_len], &msg32),
            false,
        );
        // Malformed: empty, one byte, and a valid empty-message input cut by one byte
        out.push(l, &[], false);
        out.push(l, &[0x5a], false);
        let valid0 = cat(&key.pk, &sign(&key, &[]), &[]);
        out.push(l, &valid0[..valid0.len() - 1], false);
        cross.push(valid32);
    }
    // Each set's valid input at each of the other two addresses: not a valid input there
    for (i, input) in cross.iter().enumerate() {
        for (j, l) in LEVELS.iter().enumerate() {
            if i != j {
                out.push(l, input, false);
            }
        }
    }

    println!("{{");
    println!(
        "  \"settings\": {{\"time\": {TIME}, \"base128s\": {}, \"base192s\": {}, \"base256s\": {}, \"perWord\": {PER_WORD}}},",
        LEVELS[0].base, LEVELS[1].base, LEVELS[2].base
    );
    println!("  \"vectors\": [");
    println!("{}", out.0.join(",\n"));
    println!("  ]");
    println!("}}");
}
