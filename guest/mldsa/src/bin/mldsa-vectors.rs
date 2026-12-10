// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Writes vectors/mldsa.json (no argument) or vectors/mldsa-prices.json (`prices`) to stdout: signed valid, invalid and malformed inputs for 0x12, 0x13 and
//! 0x14 from a fixed public seed, with the expected output and gas worked out here from the
//! construction and the settings, not by calling the crate. CI makes the file again and fails on
//! any difference. The two files hold the same inputs and answers, and the gas of each price list (the first entry of `ostiaMlDsa`, and the prices from the release).
//! `cargo run --release --features vectors --bin mldsa-vectors > vectors/mldsa.json`
//! `cargo run --release --features vectors --bin mldsa-vectors -- prices > vectors/mldsa-prices.json`
use libcrux_ml_dsa::{ml_dsa_44, ml_dsa_65, ml_dsa_87};
use std::fmt::Write;

/// The fixed public seed ("OstiaMLD" in ASCII). Nothing here is secret.
const SEED: u64 = 0x4f73_7469_614d_4c44;
const BASE44: u64 = 39_168;
const BASE65: u64 = 65_720;
const BASE87: u64 = 112_000;
const PER_WORD: u64 = 42;
/// The prices from the release (README, "Gas by block time").
const NEW_BASE44: u64 = 23_891;
const NEW_BASE65: u64 = 37_262;
const NEW_BASE87: u64 = 56_708;
const NEW_PER_WORD: u64 = 6;

/// The price list the file is made for.
struct Prices {
    base44: u64,
    base65: u64,
    base87: u64,
    per_word: u64,
}
const FIRST: Prices = Prices {
    base44: BASE44,
    base65: BASE65,
    base87: BASE87,
    per_word: PER_WORD,
};
const RELEASE: Prices = Prices {
    base44: NEW_BASE44,
    base65: NEW_BASE65,
    base87: NEW_BASE87,
    per_word: NEW_PER_WORD,
};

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

struct Level {
    addr: u8,
    pk_len: usize,
    sig_len: usize,
}
const L44: Level = Level {
    addr: 0x12,
    pk_len: 1312,
    sig_len: 2420,
};
const L65: Level = Level {
    addr: 0x13,
    pk_len: 1952,
    sig_len: 3309,
};

const L87: Level = Level {
    addr: 0x14,
    pk_len: 2592,
    sig_len: 4627,
};

#[allow(clippy::large_enum_variant)]
enum Signer {
    L44(ml_dsa_44::MLDSA44SigningKey),
    L65(ml_dsa_65::MLDSA65SigningKey),
    L87(ml_dsa_87::MLDSA87SigningKey),
}

struct Key {
    pk: Vec<u8>,
    sk: Signer,
}

fn keygen(l: &Level, rng: &mut Rng) -> Key {
    let seed = rng.bytes::<32>();
    match l.addr {
        0x12 => {
            let kp = ml_dsa_44::generate_key_pair(seed);
            Key {
                pk: kp.verification_key.as_ref().to_vec(),
                sk: Signer::L44(kp.signing_key),
            }
        }
        0x13 => {
            let kp = ml_dsa_65::generate_key_pair(seed);
            Key {
                pk: kp.verification_key.as_ref().to_vec(),
                sk: Signer::L65(kp.signing_key),
            }
        }
        _ => {
            let kp = ml_dsa_87::generate_key_pair(seed);
            Key {
                pk: kp.verification_key.as_ref().to_vec(),
                sk: Signer::L87(kp.signing_key),
            }
        }
    }
}

fn sign(k: &Key, msg: &[u8], rng: &mut Rng) -> Vec<u8> {
    let r = rng.bytes::<32>();
    match &k.sk {
        Signer::L44(sk) => ml_dsa_44::sign(sk, msg, b"", r)
            .expect("sign")
            .as_ref()
            .to_vec(),
        Signer::L65(sk) => ml_dsa_65::sign(sk, msg, b"", r)
            .expect("sign")
            .as_ref()
            .to_vec(),
        Signer::L87(sk) => ml_dsa_87::sign(sk, msg, b"", r)
            .expect("sign")
            .as_ref()
            .to_vec(),
    }
}

fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        write!(s, "{x:02x}").unwrap();
    }
    s
}

struct Out(Vec<String>, &'static Prices);
impl Out {
    /// `valid`: the expected word is 1. Gas worked out from the construction.
    fn push(&mut self, l: &Level, input: &[u8], valid: bool) {
        let msg = input.len().saturating_sub(l.pk_len + l.sig_len) as u64;
        let base = match l.addr {
            0x12 => self.1.base44,
            0x13 => self.1.base65,
            _ => self.1.base87,
        };
        let gas = base + self.1.per_word * msg.div_ceil(32);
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
    let prices = match std::env::args().nth(1).as_deref() {
        None => &FIRST,
        Some("prices") => &RELEASE,
        Some(_) => panic!("usage: mldsa-vectors [prices]"),
    };
    let mut out = Out(Vec::new(), prices);
    // Level 44 first, then 65, then 87; each keeps one valid input to give to the other levels' addresses.
    let levels = [&L44, &L65, &L87];
    let mut cross: Vec<Vec<u8>> = Vec::new();
    for l in levels {
        let key = keygen(l, &mut rng);
        let other = keygen(l, &mut rng);
        // Valid, at the message lengths of the boundary and SHAKE-step cases (the message is
        // hashed after 66 bytes of key hash and framing; the first 136-byte block ends at 70).
        for n in [0usize, 1, 31, 32, 33, 69, 70, 71, 1024, 102_400] {
            let msg = rng.vec(n);
            let sig = sign(&key, &msg, &mut rng);
            out.push(l, &cat(&key.pk, &sig, &msg), true);
        }
        let msg32 = rng.vec(32);
        let sig32 = sign(&key, &msg32, &mut rng);
        let valid32 = cat(&key.pk, &sig32, &msg32);
        // Bad signature: one bit in the first byte (the challenge), the middle (z) and the last byte (the hint)
        for at in [0, l.sig_len / 2, l.sig_len - 1] {
            let mut sig = sig32.clone();
            sig[at] ^= 1;
            out.push(l, &cat(&key.pk, &sig, &msg32), false);
        }
        // Bad message, short and long
        let mut bad = valid32.clone();
        *bad.last_mut().unwrap() ^= 1;
        out.push(l, &bad, false);
        let msg1k = rng.vec(1024);
        let sig1k = sign(&key, &msg1k, &mut rng);
        let mut bad = cat(&key.pk, &sig1k, &msg1k);
        let last = bad.len() - 1;
        bad[last] ^= 0x80;
        out.push(l, &bad, false);
        // Bad key: another key's public key with this key's signature
        out.push(l, &cat(&other.pk, &sig32, &msg32), false);
        // All zero key and signature, with and without a message
        out.push(
            l,
            &cat(&vec![0; l.pk_len], &vec![0; l.sig_len], &msg32),
            false,
        );
        out.push(l, &cat(&vec![0; l.pk_len], &vec![0; l.sig_len], &[]), false);
        // Malformed: empty, one byte, 100 bytes, and a valid empty-message input cut by one byte
        out.push(l, &[], false);
        out.push(l, &[0x5a], false);
        out.push(l, &rng.vec(100), false);
        let sig0 = sign(&key, &[], &mut rng);
        let valid0 = cat(&key.pk, &sig0, &[]);
        out.push(l, &valid0[..valid0.len() - 1], false);
        // A signed message of 2048 bytes, kept to give to the other level's address
        let msg2k = rng.vec(2048);
        let sig2k = sign(&key, &msg2k, &mut rng);
        cross.push(cat(&key.pk, &sig2k, &msg2k));
    }
    // Each level's valid input at each of the other two addresses: not a valid input there
    for (i, input) in cross.iter().enumerate() {
        for (j, l) in levels.iter().enumerate() {
            if i != j {
                out.push(l, input, false);
            }
        }
    }

    println!("{{");
    println!(
        "  \"settings\": {{\"base44\": {}, \"base65\": {}, \"base87\": {}, \"perWord\": {}}},",
        prices.base44, prices.base65, prices.base87, prices.per_word
    );
    println!("  \"vectors\": [");
    println!("{}", out.0.join(",\n"));
    println!("  ]");
    println!("}}");
}
