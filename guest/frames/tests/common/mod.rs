// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
#![allow(dead_code)]
use ostia_frames::*;
use sha3::{Digest, Keccak256};

pub fn keccak(parts: &[&[u8]]) -> Word {
    let mut h = Keccak256::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().into()
}

pub fn unhex(s: &str) -> Vec<u8> {
    let s = s.strip_prefix("0x").unwrap_or(s);
    assert!(s.len().is_multiple_of(2));
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn word(s: &str) -> Word {
    unhex(s).try_into().unwrap()
}

/// The ML-DSA settings the chain runs today (the ML-DSA crate's own tests use the same).
pub fn mldsa() -> ostia_mldsa::Settings {
    ostia_mldsa::Settings {
        time: 0,
        base44: 39_168,
        base65: 65_720,
        per_word: 42,
        l87: Some(ostia_mldsa::Level87 {
            time87: 0,
            base87: 112_000,
        }),
    }
}

/// The SLH-DSA-SHA2 settings of the release's figures (the vector tool's constants), from time 0.
pub fn slhdsa() -> ostia_slhdsa::Settings {
    ostia_slhdsa::Settings {
        time: 0,
        base128s: 31_113,
        base192s: 91_255,
        base256s: 136_595,
        per_word: 30,
    }
}

pub fn entry() -> RuleEntry {
    RuleEntry {
        rev: 1,
        time: 0,
        gas: [Some(66_200), Some(112_600), None],
    }
}

pub fn rules() -> Rules {
    Rules {
        entry: entry(),
        mldsa: mldsa(),
        slhdsa: None,
    }
}

pub const CHAIN_ID: u64 = 770_101;
pub const SENDER: Address = [0x11; 20];
pub const APP: Address = [0x33; 20];

/// A proof frame's data with a non-zero key, a zero message and a proof of `proof_len` bytes.
pub fn proof_data(proof_len: usize) -> Vec<u8> {
    let mut d = vec![0u8; 64 + proof_len];
    d[0] = 1;
    for (i, b) in d[64..].iter_mut().enumerate() {
        *b = (i % 251) as u8 + 1;
    }
    d
}

pub fn frame<'a>(
    mode: Mode,
    flags: u8,
    target: Option<Address>,
    exec: u64,
    data: &'a [u8],
) -> Frame<'a> {
    Frame {
        mode,
        flags,
        target,
        exec_limit: exec,
        state_limit: 0,
        value: U256::ZERO,
        data,
    }
}

/// A transaction from its frames, with fees that cover any gas in the tests.
pub fn tx_of<'a>(frames: &[Frame<'a>]) -> FrameTx<'a> {
    let mut tx = FrameTx::new(U256::from_u64(CHAIN_ID), 5, SENDER);
    for (i, f) in frames.iter().enumerate() {
        tx.frames[i] = *f;
    }
    tx.n_frames = frames.len();
    tx.max_fee = U256::from_u64(1_000_000_000_000);
    tx.max_priority_fee_per_gas = U256::from_u64(1);
    tx
}

pub fn encoded(tx: &FrameTx<'_>) -> Vec<u8> {
    let mut out = vec![0u8; encoded_len(tx)];
    let n = encode(tx, &mut out).unwrap();
    assert_eq!(n, out.len());
    out
}

pub fn decoded_ok(raw: &[u8]) -> FrameTx<'_> {
    decode(raw).unwrap()
}

/// A valid ML-DSA-65 send as data: proof frame, VERIFY frame, one SENDER call.
pub fn send_frames<'a>(proof: &'a [u8], call: &'a [u8]) -> [Frame<'a>; 3] {
    [
        frame(Mode::Proof, 0, Some(MLDSA65_VERIFIER), 66_300, proof),
        frame(Mode::Verify, 3, None, 40_000, &[]),
        frame(Mode::Sender, 0, Some(APP), 100_000, call),
    ]
}

// ---- an independent RLP writer, for building transactions the crate must refuse ----

pub fn item_str(b: &[u8]) -> Vec<u8> {
    if b.len() == 1 && b[0] < 0x80 {
        return b.to_vec();
    }
    let mut out = header(0x80, b.len());
    out.extend_from_slice(b);
    out
}

pub fn item_int(v: u64) -> Vec<u8> {
    let be = v.to_be_bytes();
    let skip = be.iter().take_while(|b| **b == 0).count();
    item_str(&be[skip..])
}

pub fn item_list(items: &[Vec<u8>]) -> Vec<u8> {
    let payload: Vec<u8> = items.concat();
    let mut out = header(0xc0, payload.len());
    out.extend_from_slice(&payload);
    out
}

fn header(base: u8, len: usize) -> Vec<u8> {
    if len < 56 {
        vec![base + len as u8]
    } else {
        let be = (len as u64).to_be_bytes();
        let skip = be.iter().take_while(|b| **b == 0).count();
        let mut v = vec![base + 55 + (8 - skip) as u8];
        v.extend_from_slice(&be[skip..]);
        v
    }
}

/// A frame as its six encoded items.
#[derive(Clone)]
pub struct RawFrame {
    pub mode: Vec<u8>,
    pub flags: Vec<u8>,
    pub target: Vec<u8>,
    pub limits: Vec<u8>,
    pub value: Vec<u8>,
    pub data: Vec<u8>,
}

impl RawFrame {
    pub fn new(mode: u64, flags: u64, target: Option<Address>, exec: u64, data: &[u8]) -> RawFrame {
        RawFrame {
            mode: item_int(mode),
            flags: item_int(flags),
            target: item_str(target.as_ref().map(|t| t.as_slice()).unwrap_or(&[])),
            limits: item_list(&[item_int(exec), item_int(0)]),
            value: item_int(0),
            data: item_str(data),
        }
    }
    pub fn bytes(&self) -> Vec<u8> {
        item_list(&[
            self.mode.clone(),
            self.flags.clone(),
            self.target.clone(),
            self.limits.clone(),
            self.value.clone(),
            self.data.clone(),
        ])
    }
}

/// A transaction as its encoded items, each of which a test may replace.
#[derive(Clone)]
pub struct Raw {
    pub chain_id: Vec<u8>,
    pub nonce_keys: Vec<u8>,
    pub nonce: Vec<u8>,
    pub sender: Vec<u8>,
    pub frames: Vec<RawFrame>,
    pub fees: Vec<u8>,
    pub blobs: Vec<u8>,
}

impl Raw {
    /// proof frame to 0x7713, VERIFY to the sender, one SENDER call.
    pub fn good() -> Raw {
        Raw {
            chain_id: item_int(CHAIN_ID),
            nonce_keys: item_list(&[]),
            nonce: item_int(5),
            sender: item_str(&SENDER),
            frames: vec![
                RawFrame::new(3, 0, Some(MLDSA65_VERIFIER), 66_300, &proof_data(5261)),
                RawFrame::new(1, 3, None, 40_000, &[]),
                RawFrame::new(2, 0, Some(APP), 100_000, &[1, 2, 3, 4]),
            ],
            fees: item_list(&[item_int(1_000_000_000_000), item_int(1)]),
            blobs: item_list(&[]),
        }
    }
    pub fn bytes(&self) -> Vec<u8> {
        let frames: Vec<Vec<u8>> = self.frames.iter().map(|f| f.bytes()).collect();
        let body = item_list(&[
            self.chain_id.clone(),
            self.nonce_keys.clone(),
            self.nonce.clone(),
            self.sender.clone(),
            item_list(&frames),
            self.fees.clone(),
            self.blobs.clone(),
        ]);
        [&[0x06u8][..], &body].concat()
    }
}

/// The error of a transaction's decode, or else of its static rules.
pub fn first_error(raw: &[u8]) -> Option<Error> {
    match decode(raw) {
        Err(e) => Some(e),
        Ok(tx) => static_checks(&tx, &rules()).err(),
    }
}
