// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// The inputs of the SLH-DSA cost measurement. For each set (SHA2-128s, -192s, -256s), from public seeds (the SHA-256 of a label) and with no random generator: 30 keys with a
// valid signature on the empty message (e00 to e29), and 3 keys (k0 to k2) signed over messages of 0, 1,024 and 102,400 bytes (k0-m0, k0-m1024, ...). A file holds pk, sig and
// msg. It writes data/inputs/<set>/<name>.bin and data/inputs.sha256.
use sha2::{Digest, Sha256};
use slh_dsa::{ParameterSet, Sha2_128s, Sha2_192s, Sha2_256s, SigningKey, VerifyingKey};
use std::{fmt::Write, fs};

fn seed(label: &str, n: usize) -> Vec<u8> {
    Sha256::digest(label.as_bytes()).as_slice()[..n].to_vec()
}

fn make<P: ParameterSet>(data: &str, set: &str, n: usize, sums: &mut String) {
    let dir = format!("{data}/inputs/{set}");
    fs::create_dir_all(&dir).unwrap();
    let mut put = |name: &str, key: usize, len: usize| {
        let label = |role: &str| seed(&format!("slhdsa-cost {set} key {key} {role}"), n);
        let sk = SigningKey::<P>::slh_keygen_internal(&label("sk_seed"), &label("sk_prf"), &label("pk_seed"));
        let msg: Vec<u8> = (0..len).map(|i| (i * 31 + 7) as u8).collect();
        let vk: &VerifyingKey<P> = sk.as_ref();
        let mut file = vk.to_bytes().as_slice().to_vec();
        file.extend_from_slice(sk.try_sign_with_context(&msg, &[], None).unwrap().to_bytes().as_slice());
        file.extend_from_slice(&msg);
        fs::write(format!("{dir}/{name}.bin"), &file).unwrap();
        let hex: String = Sha256::digest(&file).iter().fold(String::new(), |mut s, b| {
            write!(s, "{b:02x}").unwrap();
            s
        });
        writeln!(sums, "{hex}  inputs/{set}/{name}.bin").unwrap();
    };
    for key in 0..30 {
        put(&format!("e{key:02}"), key, 0);
    }
    for key in 0..3 {
        for len in [0, 1024, 102_400] {
            put(&format!("k{key}-m{len}"), 30 + key, len);
        }
    }
}

fn main() {
    let data = std::env::args().nth(1).unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/data").to_string());
    let mut sums = String::new();
    make::<Sha2_128s>(&data, "128s", 16, &mut sums);
    make::<Sha2_192s>(&data, "192s", 24, &mut sums);
    make::<Sha2_256s>(&data, "256s", 32, &mut sums);
    fs::write(format!("{data}/inputs.sha256"), sums).unwrap();
}
