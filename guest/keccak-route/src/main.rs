// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// What the routed and the plain guest build must both answer, word for word (tests/keccak_route_zisk.sh builds this crate twice, once with the
// vendored libcrux-sha3 and once with the crates.io one, and runs both in the emulator). The input is made by tests/keccak_route_input.py.
//
// Input: "KRS1" or "KRM1", then
//   KRS1 (the suite): records until the end, each a tag byte and its fields, all integers little-endian, a blob is a u32 length and the bytes:
//     1 ML-DSA vector of the crate's vectors/mldsa.json   addr u8, expected word u8, input blob
//     2 edge row of vectors/mldsa-edges.json (run)        base44 u64, base65 u64, base87 u64, has87 u8, per_word u64, addr u8, len u32, gas_limit u64,
//                                                         result u8 (0 ok, 1 UnknownAddress, 2 OutOfGas), gas u64, kind u8 (0 none, 1 word 0 or 1, 2 exact), word 32 bytes
//     3 ACVP, pure external interface                      level u8, expected u8, pk blob, sig blob, msg blob, ctx blob
//     4 ACVP, internal interface                           level u8, expected u8, pk blob, sig blob, msg blob
//     5 SHA-3 or SHAKE known answer                        alg u8 (0 to 3 SHA3-224/256/384/512, 4 SHAKE128, 5 SHAKE256), out_len u32, msg blob, md blob
//   KRM1 (the measurement): n u32, addr u8, expected u8, input blob; runs the check n times.
//   KRH1 (SHA-256 known answers, through sha2 0.11.0's `Sha256`): records until the end, each a tag byte and its fields:
//     1 NIST ACVP SHA2-256 algorithm functional test       msg blob, md blob
//     2 the NIST Monte Carlo test (the alternate version)   seed blob, count u32 (100), then count digests of 32 bytes
//   KRL1 (SLH-DSA-SHA2, through ostia-slhdsa's `run` under the settings of its vector file: bases 1,000, 2,000 and 3,000 and 6 a word): records until the end, as the suite's:
//     1 vector of the crate's vectors/slhdsa.json          addr u8, expected word u8, gas u64, input blob
//     2 NIST ACVP pure vector with an empty context         addr u8, expected u8, pk blob, sig blob, msg blob
// Output (a run's public output is 256 bytes at most, so the answer words go out as a digest): the length u32 of the answer stream, its FNV-1a 64-bit hash u64, then the
// count of the records of each tag u32 (1 to 5). The answer stream is one answer per record, in order, as the pushes below write them;
// tests/keccak_route_input.py works out the same stream and hash from the vector files alone.
// KRH1 answers the same way: its answer stream is each digest in order, and its counts are those of tags 1 and 2. KRL1 answers as the suite does: the word and the gas of a
// vector (tag 1), the answer of a NIST vector (tag 2), and the counts of tags 1 and 2.
#![no_main]
ziskos::entrypoint!(main);

use core::hint::black_box;
use sha2::{Digest, Sha256};
use libcrux_ml_dsa::{ml_dsa_44, ml_dsa_65, ml_dsa_87};
use ostia_mldsa::{run, Error, Level87, Settings};
use ostia_slhdsa::{run as slhdsa_run, Settings as SlhDsaSettings};

struct Reader<'a> {
    b: &'a [u8],
    o: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> &'a [u8] {
        let s = &self.b[self.o..self.o + n];
        self.o += n;
        s
    }
    fn u8(&mut self) -> u8 {
        self.take(1)[0]
    }
    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.take(4).try_into().unwrap())
    }
    fn u64(&mut self) -> u64 {
        u64::from_le_bytes(self.take(8).try_into().unwrap())
    }
    fn blob(&mut self) -> &'a [u8] {
        let n = self.u32() as usize;
        self.take(n)
    }
    fn done(&self) -> bool {
        self.o >= self.b.len()
    }
}

const S: Settings = Settings {
    time: 0,
    base44: 39_168,
    base65: 65_720,
    per_word: 42,
    l87: Some(Level87 { time87: 0, base87: 112_000 }),
};

/// The settings of `guest/slhdsa/vectors/slhdsa.json`.
const SA: SlhDsaSettings = SlhDsaSettings { time: 0, base128s: 1_000, base192s: 2_000, base256s: 3_000, per_word: 6 };

fn addr_of(level: u8) -> u8 {
    match level {
        44 => ostia_mldsa::ADDR_MLDSA44,
        65 => ostia_mldsa::ADDR_MLDSA65,
        _ => ostia_mldsa::ADDR_MLDSA87,
    }
}

fn libcrux_verify(level: u8, pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> bool {
    match level {
        44 => ml_dsa_44::verify(&ml_dsa_44::MLDSA44VerificationKey::new(pk.try_into().unwrap()), msg, ctx, &ml_dsa_44::MLDSA44Signature::new(sig.try_into().unwrap())).is_ok(),
        65 => ml_dsa_65::verify(&ml_dsa_65::MLDSA65VerificationKey::new(pk.try_into().unwrap()), msg, ctx, &ml_dsa_65::MLDSA65Signature::new(sig.try_into().unwrap())).is_ok(),
        87 => ml_dsa_87::verify(&ml_dsa_87::MLDSA87VerificationKey::new(pk.try_into().unwrap()), msg, ctx, &ml_dsa_87::MLDSA87Signature::new(sig.try_into().unwrap())).is_ok(),
        _ => panic!("level"),
    }
}

fn libcrux_verify_internal(level: u8, pk: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    match level {
        44 => ml_dsa_44::verify_internal(&ml_dsa_44::MLDSA44VerificationKey::new(pk.try_into().unwrap()), msg, &ml_dsa_44::MLDSA44Signature::new(sig.try_into().unwrap())).is_ok(),
        65 => ml_dsa_65::verify_internal(&ml_dsa_65::MLDSA65VerificationKey::new(pk.try_into().unwrap()), msg, &ml_dsa_65::MLDSA65Signature::new(sig.try_into().unwrap())).is_ok(),
        87 => ml_dsa_87::verify_internal(&ml_dsa_87::MLDSA87VerificationKey::new(pk.try_into().unwrap()), msg, &ml_dsa_87::MLDSA87Signature::new(sig.try_into().unwrap())).is_ok(),
        _ => panic!("level"),
    }
}

fn kat(alg: u8, out_len: usize, msg: &[u8]) -> Vec<u8> {
    match alg {
        0 => libcrux_sha3::sha224(msg).to_vec(),
        1 => libcrux_sha3::sha256(msg).to_vec(),
        2 => libcrux_sha3::sha384(msg).to_vec(),
        3 => libcrux_sha3::sha512(msg).to_vec(),
        4 | 5 => {
            let mut out = vec![0u8; out_len];
            if alg == 4 {
                libcrux_sha3::shake128_ema(&mut out, msg);
            } else {
                libcrux_sha3::shake256_ema(&mut out, msg);
            }
            out
        }
        _ => panic!("alg"),
    }
}

fn suite(r: &mut Reader, out: &mut Vec<u8>) {
    let mut n = [0usize; 6];
    while !r.done() {
        let tag = r.u8();
        n[tag as usize] += 1;
        match tag {
            1 => {
                let (addr, expected, input) = (r.u8(), r.u8(), r.blob());
                let (used, word) = run(addr, &S, input, u64::MAX).unwrap();
                assert_eq!(&word[..31], &[0u8; 31], "vector {}", n[1]);
                assert_eq!(word[31], expected, "vector {}", n[1]);
                out.push(word[31]);
                out.extend_from_slice(&used.to_le_bytes());
            }
            2 => {
                let (b44, b65, b87, has87, per_word) = (r.u64(), r.u64(), r.u64(), r.u8(), r.u64());
                let (addr, len, gas_limit) = (r.u8(), r.u32() as usize, r.u64());
                let (result, gas, kind) = (r.u8(), r.u64(), r.u8());
                let word = r.take(32);
                let s = Settings { time: 0, base44: b44, base65: b65, per_word, l87: (has87 == 1).then_some(Level87 { time87: 0, base87: b87 }) };
                let input = vec![0u8; len];
                let got = run(addr, &s, &input, gas_limit);
                match (result, got) {
                    (1, Err(Error::UnknownAddress)) => out.push(1),
                    (2, Err(Error::OutOfGas)) => out.push(2),
                    (0, Ok((used, w))) => {
                        assert_eq!(used, gas, "edge row {}", n[2]);
                        match kind {
                            1 => assert!(w[..31] == [0u8; 31] && w[31] <= 1, "edge row {}", n[2]),
                            _ => assert_eq!(&w[..], word, "edge row {}", n[2]),
                        }
                        out.push(0);
                        out.push(w[31]);
                        out.extend_from_slice(&used.to_le_bytes());
                    }
                    (want, got) => panic!("edge row {}: wanted {want}, got {got:?}", n[2]),
                }
            }
            3 => {
                let (level, expected) = (r.u8(), r.u8() == 1);
                let (pk, sig, msg, ctx) = (r.blob(), r.blob(), r.blob(), r.blob());
                let v = libcrux_verify(level, pk, msg, ctx, sig);
                assert_eq!(v, expected, "ACVP external {}", n[3]);
                out.push(v as u8);
                if ctx.is_empty() {
                    let input = [pk, sig, msg].concat();
                    let (_, w) = run(addr_of(level), &S, &input, u64::MAX).unwrap();
                    assert_eq!(w[31] == 1, expected, "ACVP external through run {}", n[3]);
                    out.push(w[31]);
                }
            }
            4 => {
                let (level, expected) = (r.u8(), r.u8() == 1);
                let (pk, sig, msg) = (r.blob(), r.blob(), r.blob());
                let v = libcrux_verify_internal(level, pk, msg, sig);
                assert_eq!(v, expected, "ACVP internal {}", n[4]);
                out.push(v as u8);
            }
            5 => {
                let (alg, out_len) = (r.u8(), r.u32() as usize);
                let (msg, md) = (r.blob(), r.blob());
                let got = kat(alg, out_len, msg);
                assert_eq!(&got[..], md, "known answer {} (alg {alg}, {} message bytes)", n[5], msg.len());
                out.push(1);
            }
            t => panic!("tag {t}"),
        }
    }
    let mut digest = Vec::new();
    digest.extend_from_slice(&(out.len() as u32).to_le_bytes());
    digest.extend_from_slice(&fnv1a(out).to_le_bytes());
    for c in &n[1..] {
        digest.extend_from_slice(&(*c as u32).to_le_bytes());
    }
    *out = digest;
}

// The known answers and the Monte Carlo test (message: the leftmost bytes of A || B || C, as long as the seed, zero-padded), each digest through `Sha256` asserted against the file's.
fn sha256_suite(r: &mut Reader, out: &mut Vec<u8>) {
    let mut n = [0usize; 3];
    let mut answers = Vec::new();
    while !r.done() {
        let tag = r.u8();
        n[tag as usize] += 1;
        match tag {
            1 => {
                let (msg, md) = (r.blob(), r.blob());
                let got = Sha256::digest(msg);
                assert_eq!(&got[..], md, "SHA-256 known answer {} ({} message bytes)", n[1], msg.len());
                answers.extend_from_slice(&got);
            }
            2 => {
                let (seed, count) = (r.blob(), r.u32());
                let size = seed.len();
                let mut s = seed.to_vec();
                for k in 0..count {
                    let md = r.take(32);
                    let (mut a, mut b, mut c) = (s.clone(), s.clone(), s.clone());
                    let mut x = [0u8; 32];
                    for _ in 0..1000 {
                        let mut m = [a.as_slice(), b.as_slice(), c.as_slice()].concat();
                        m.resize(size, 0);
                        x = Sha256::digest(&m).into();
                        a = b;
                        b = c;
                        c = x.to_vec();
                    }
                    assert_eq!(&x[..], md, "SHA-256 Monte Carlo digest {k}");
                    answers.extend_from_slice(&x);
                    s = x.to_vec();
                }
            }
            t => panic!("tag {t}"),
        }
    }
    out.extend_from_slice(&(answers.len() as u32).to_le_bytes());
    out.extend_from_slice(&fnv1a(&answers).to_le_bytes());
    for c in &n[1..] {
        out.extend_from_slice(&(*c as u32).to_le_bytes());
    }
}

// The vectors of the SLH-DSA crate, and the NIST vectors that have an empty context, each through `run`, asserted against the file's word and gas.
fn slhdsa_suite(r: &mut Reader, out: &mut Vec<u8>) {
    let mut n = [0usize; 3];
    let mut answers = Vec::new();
    while !r.done() {
        let tag = r.u8();
        n[tag as usize] += 1;
        match tag {
            1 => {
                let (addr, expected, gas, input) = (r.u8(), r.u8(), r.u64(), r.blob());
                let (used, word) = slhdsa_run(addr, &SA, input, u64::MAX).unwrap();
                assert_eq!(&word[..31], &[0u8; 31], "SLH-DSA vector {}", n[1]);
                assert_eq!(word[31], expected, "SLH-DSA vector {}", n[1]);
                assert_eq!(used, gas, "SLH-DSA vector {}: gas", n[1]);
                answers.push(word[31]);
                answers.extend_from_slice(&used.to_le_bytes());
            }
            2 => {
                let (addr, expected) = (r.u8(), r.u8());
                let (pk, sig, msg) = (r.blob(), r.blob(), r.blob());
                let (_, word) = slhdsa_run(addr, &SA, &[pk, sig, msg].concat(), u64::MAX).unwrap();
                assert_eq!(word[31], expected, "NIST SLH-DSA vector {}", n[2]);
                answers.push(word[31]);
            }
            t => panic!("tag {t}"),
        }
    }
    out.extend_from_slice(&(answers.len() as u32).to_le_bytes());
    out.extend_from_slice(&fnv1a(&answers).to_le_bytes());
    for c in &n[1..] {
        out.extend_from_slice(&(*c as u32).to_le_bytes());
    }
}

fn fnv1a(b: &[u8]) -> u64 {
    b.iter().fold(0xCBF2_9CE4_8422_2325u64, |h, x| (h ^ u64::from(*x)).wrapping_mul(0x0000_0100_0000_01B3))
}

fn main() {
    let input = ziskos::io::read_slice();
    let mut r = Reader { b: &input, o: 4 };
    let mut out = Vec::new();
    match &input[..4] {
        b"KRS1" => suite(&mut r, &mut out),
        b"KRM1" => {
            let (n, addr, expected, check) = (r.u32(), r.u8(), r.u8(), r.blob());
            let mut ok = 0u32;
            for _ in 0..n {
                let (_, w) = run(black_box(addr), black_box(&S), black_box(check), u64::MAX).unwrap();
                ok += u32::from(w[31] == expected);
            }
            assert_eq!(ok, n);
            out.extend_from_slice(&ok.to_le_bytes());
        }
        b"KRH1" => sha256_suite(&mut r, &mut out),
        b"KRL1" => slhdsa_suite(&mut r, &mut out),
        _ => panic!("input kind"),
    }
    ziskos::io::commit_slice(&out);
}
