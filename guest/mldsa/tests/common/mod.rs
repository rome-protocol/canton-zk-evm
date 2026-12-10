// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
#![allow(dead_code)]
use ostia_mldsa::{Level87, Settings, ADDR_MLDSA44, ADDR_MLDSA65, ADDR_MLDSA87};
use serde_json::Value;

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

/// vectors/mldsa.json: the settings it was made for, and the vectors.
pub fn load_vectors() -> (Settings, Vec<Vector>) {
    load_file(include_str!("../../vectors/mldsa.json"))
}

/// vectors/mldsa-prices.json: the same inputs and answers, with the settings and the gas of the prices from the release.
pub fn load_price_vectors() -> (Settings, Vec<Vector>) {
    load_file(include_str!("../../vectors/mldsa-prices.json"))
}

fn load_file(text: &str) -> (Settings, Vec<Vector>) {
    let doc: Value = serde_json::from_str(text).unwrap();
    let st = &doc["settings"];
    let settings = Settings {
        time: 0,
        base44: st["base44"].as_u64().unwrap(),
        base65: st["base65"].as_u64().unwrap(),
        per_word: st["perWord"].as_u64().unwrap(),
        l87: Some(Level87 {
            time87: 0,
            base87: st["base87"].as_u64().unwrap(),
        }),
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
    if addr == ADDR_MLDSA44 {
        1312 + 2420
    } else if addr == ADDR_MLDSA65 {
        1952 + 3309
    } else {
        assert_eq!(addr, ADDR_MLDSA87);
        2592 + 4627
    }
}

/// The key length of the level at this address.
pub fn pk_len(addr: u8) -> usize {
    match addr {
        ADDR_MLDSA44 => 1312,
        ADDR_MLDSA65 => 1952,
        _ => 2592,
    }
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
