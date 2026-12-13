// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
#![allow(dead_code)]
use ostia_slhdsa::{sizes, Settings, ADDR_SLHDSA128S, ADDR_SLHDSA192S, ADDR_SLHDSA256S};
use serde_json::Value;

pub const ADDRS: [u8; 3] = [ADDR_SLHDSA128S, ADDR_SLHDSA192S, ADDR_SLHDSA256S];

/// Settings A of the spec: the settings of the gas in vectors/slhdsa.json and in the by-hand gas rows.
pub const A: Settings = Settings {
    time: 100,
    base128s: 1_000,
    base192s: 2_000,
    base256s: 3_000,
    per_word: 6,
};

pub fn unhex(s: &str) -> Vec<u8> {
    assert!(s.len().is_multiple_of(2));
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub struct Vector {
    pub addr: u8,
    pub input: Vec<u8>,
    pub output: Vec<u8>,
    pub gas: u64,
}

/// vectors/slhdsa.json: the settings it was made for, and the vectors.
pub fn load_vectors() -> (Settings, Vec<Vector>) {
    let doc: Value = serde_json::from_str(include_str!("../../vectors/slhdsa.json")).unwrap();
    let st = &doc["settings"];
    let settings = Settings {
        time: st["time"].as_u64().unwrap(),
        base128s: st["base128s"].as_u64().unwrap(),
        base192s: st["base192s"].as_u64().unwrap(),
        base256s: st["base256s"].as_u64().unwrap(),
        per_word: st["perWord"].as_u64().unwrap(),
    };
    let vectors = doc["vectors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| Vector {
            addr: u8::from_str_radix(v["addr"].as_str().unwrap().trim_start_matches("0x"), 16)
                .unwrap(),
            input: unhex(v["input"].as_str().unwrap()),
            output: unhex(v["output"].as_str().unwrap()),
            gas: v["gas"].as_u64().unwrap(),
        })
        .collect();
    (settings, vectors)
}

pub fn fixed_len(addr: u8) -> usize {
    let (pk, sig) = sizes(addr).unwrap();
    pk + sig
}

pub fn pk_len(addr: u8) -> usize {
    sizes(addr).unwrap().0
}

/// A small fixed-seed generator for the tests (splitmix64).
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn vec(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}
