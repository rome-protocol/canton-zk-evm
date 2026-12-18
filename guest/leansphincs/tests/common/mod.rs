// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
#![allow(dead_code)]
use ostia_leansphincs::{MESSAGE_LEN, PUB_KEY_SIZE, SIG_SIZE};

const KAT: &str = include_str!("../data/known_answer.hex");
const REJECTS: &str = include_str!("../data/known_answer_rejects.hex");
const REFERENCE: &str = include_str!("../data/reference.hex");

pub struct Vector {
    pub name: String,
    pub valid: bool,
    pub key: Vec<u8>,
    pub message: Vec<u8>,
    pub signature: Vec<u8>,
}

impl Vector {
    /// The claim of 0x81a3: both length bytes, then the three fields.
    pub fn claim(&self) -> Vec<u8> {
        [&[40u8, 40][..], &self.key, &self.message, &self.signature].concat()
    }
}

pub fn unhex(s: &str) -> Vec<u8> {
    assert!(s.len().is_multiple_of(2) && s.is_ascii());
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

fn vector(name: &str, valid: bool, key: &str, message: &[u8], signature: &str) -> Vector {
    let v = Vector {
        name: name.to_string(),
        valid,
        key: unhex(key),
        message: message.to_vec(),
        signature: unhex(signature),
    };
    assert_eq!(
        (v.key.len(), v.message.len(), v.signature.len()),
        (PUB_KEY_SIZE, MESSAGE_LEN, SIG_SIZE),
        "{name}"
    );
    v
}

/// The known answer: the key of seed S[i] = 37 i + 11 and its signature of the message m[i] = 7 i + 3 (leanVM's known_answer.hex holds the key and the signature; the message is derived).
pub fn kat() -> Vector {
    let mut lines = KAT.lines();
    let (key, signature) = (lines.next().unwrap(), lines.next().unwrap());
    assert!(lines.next().is_none());
    let message: Vec<u8> = (0..MESSAGE_LEN).map(|i| (7 * i + 3) as u8).collect();
    vector("kat", true, key, &message, signature)
}

/// known_answer_rejects.hex: `name key message signature` per line, each one changed field of the known answer; all must be refused.
pub fn rejects() -> Vec<Vector> {
    REJECTS
        .lines()
        .map(|l| {
            let f: Vec<&str> = l.split(' ').collect();
            assert_eq!(f.len(), 4, "{l:.40}");
            vector(&format!("reject_{}", f[0]), false, f[1], &unhex(f[2]), f[3])
        })
        .collect()
}

/// reference.hex: `name verdict key message signature` per line (the reference implementation's answers); lines that start with # are comments. At the pinned rev every row is complete: a row with
/// a changed-bytes form (`@base ...`) would not have a full key, and fails here.
pub fn reference() -> Vec<Vector> {
    REFERENCE
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            let f: Vec<&str> = l.split(' ').collect();
            assert_eq!(f.len(), 5, "{:.40}", l);
            let valid = match f[1] {
                "accept" => true,
                "reject" => false,
                other => panic!("verdict {other}"),
            };
            vector(&format!("ref_{}", f[0]), valid, f[2], &unhex(f[3]), f[4])
        })
        .collect()
}

pub fn all() -> Vec<Vector> {
    let mut v = vec![kat()];
    v.extend(rejects());
    v.extend(reference());
    v
}
