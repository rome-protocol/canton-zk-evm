// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Writes vectors/frames.json to stdout: frame transactions and the answers the rules must give,
//! for the node's and the guest's adapters to replay. Every expected value is worked out here
//! from the construction (an RLP writer of its own, plain arithmetic, a plain reading of the
//! rules), never by calling the crate. CI makes the file again and fails on any difference.
//!
//!   cargo run --locked --release --features vectors --bin frames-vectors > vectors/frames.json
//!   cargo run --locked --release --features vectors --bin frames-vectors -- claims > vectors/claims65.json
//!   cargo run --locked --release --features vectors --bin frames-vectors -- claims87 > vectors/claims87.json
//!   cargo run --locked --release --features vectors --bin frames-vectors -- claims-slh128s > vectors/claims-slh128s.json
//!   cargo run --locked --release --features vectors --bin frames-vectors -- verifiers > vectors/verifiers.json
use libcrux_ml_dsa::{ml_dsa_65, ml_dsa_87};
use sha3::{Digest, Keccak256};
use std::fmt::Write;

// ---- bytes, hashing, JSON ----

fn keccak(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Keccak256::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().into()
}

fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        write!(s, "{x:02x}").unwrap();
    }
    s
}

fn j_hex(b: &[u8]) -> String {
    format!("\"0x{}\"", hex(b))
}

fn j_str(s: &str) -> String {
    format!("\"{s}\"")
}

fn j_opt(s: Option<&str>) -> String {
    s.map(j_str).unwrap_or_else(|| "null".into())
}

fn j_obj(pairs: &[(&str, String)]) -> String {
    let body: Vec<String> = pairs.iter().map(|(k, v)| format!("\"{k}\": {v}")).collect();
    format!("{{{}}}", body.join(", "))
}

fn j_arr(items: Vec<String>) -> String {
    format!("[{}]", items.join(", "))
}

/// A big-endian 32-byte word.
fn word_of(v: u128) -> [u8; 32] {
    let mut w = [0u8; 32];
    w[16..].copy_from_slice(&v.to_be_bytes());
    w
}

// ---- an RLP writer of its own ----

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

fn item_str(b: &[u8]) -> Vec<u8> {
    if b.len() == 1 && b[0] < 0x80 {
        return b.to_vec();
    }
    let mut out = header(0x80, b.len());
    out.extend_from_slice(b);
    out
}

fn minimal(be: &[u8]) -> &[u8] {
    let skip = be.iter().take_while(|b| **b == 0).count();
    &be[skip..]
}

fn item_int(v: u64) -> Vec<u8> {
    item_str(minimal(&v.to_be_bytes()))
}

fn item_word(w: &[u8; 32]) -> Vec<u8> {
    item_str(minimal(w))
}

fn item_list(items: &[Vec<u8>]) -> Vec<u8> {
    let payload: Vec<u8> = items.concat();
    let mut out = header(0xc0, payload.len());
    out.extend_from_slice(&payload);
    out
}

// ---- a transaction, as plain values ----

type Addr = [u8; 20];
const SENDER: Addr = [0x11; 20];
const APP: Addr = [0x33; 20];
const CHAIN_ID: u64 = 770_101;
const V65: Addr = verifier(0x7713);
const V87: Addr = verifier(0x7714);
const V128S: Addr = verifier(0x7715);
const EXPIRY: Addr = [
    0x81, 0x41, 0x3f, 0x0c, 0xf1, 0x2e, 0x9b, 0x6a, 0x49, 0xb1, 0xd0, 0x43, 0x9e, 0x08, 0x1c, 0x57,
    0x7d, 0x57, 0xff, 0xff,
];
const MAX: [u8; 32] = [0xff; 32];

const fn verifier(v: u16) -> Addr {
    let mut a = [0u8; 20];
    a[18] = (v >> 8) as u8;
    a[19] = v as u8;
    a
}

#[derive(Clone)]
struct F {
    mode: u64,
    flags: u64,
    target: Option<Addr>,
    exec: u64,
    state: u64,
    value: [u8; 32],
    data: Vec<u8>,
}

fn f(mode: u64, flags: u64, target: Option<Addr>, exec: u64, data: &[u8]) -> F {
    F {
        mode,
        flags,
        target,
        exec,
        state: 0,
        value: [0; 32],
        data: data.to_vec(),
    }
}

#[derive(Clone)]
struct T {
    chain_id: u64,
    nonce: u64,
    sender: Addr,
    keys: usize,
    frames: Vec<F>,
    max_fee: [u8; 32],
    tip: [u8; 32],
    blobs: Vec<Vec<u8>>,
}

/// A proof frame's data: a non-zero key, a zero message and a proof of `n` non-zero bytes.
fn proof_data(n: usize) -> Vec<u8> {
    let mut d = vec![0u8; 64 + n];
    d[0] = 1;
    for (i, b) in d[64..].iter_mut().enumerate() {
        *b = (i % 251) as u8 + 1;
    }
    d
}

fn send(proof: Vec<u8>, verifier: Addr, limit: u64, call: &[u8], call_gas: u64) -> T {
    T {
        chain_id: CHAIN_ID,
        nonce: 5,
        sender: SENDER,
        keys: 0,
        frames: vec![
            f(3, 0, Some(verifier), limit, &proof),
            f(1, 3, None, 40_000, &[]),
            f(2, 0, Some(APP), call_gas, call),
        ],
        max_fee: word_of(1_000_000_000_000),
        tip: word_of(1),
        blobs: vec![],
    }
}

/// The send most cases start from: a small proof, since only its length matters to them.
fn good() -> T {
    send(proof_data(200), V65, 66_300, &[1, 2, 3, 4], 100_000)
}

/// The same with a real ML-DSA-65 proof's length.
fn big() -> T {
    send(proof_data(5261), V65, 66_300, &[1, 2, 3, 4], 100_000)
}

fn frame_items(f: &F, elide: bool) -> Vec<u8> {
    let data = if elide && f.mode == 3 {
        item_list(&[
            item_str(&f.data[..64]),
            item_int((f.data.len() - 64) as u64),
        ])
    } else {
        item_str(&f.data)
    };
    item_list(&[
        item_int(f.mode),
        item_int(f.flags),
        item_str(f.target.as_ref().map(|t| t.as_slice()).unwrap_or(&[])),
        item_list(&[item_int(f.exec), item_int(f.state)]),
        item_word(&f.value),
        data,
    ])
}

fn enc(t: &T, elide: bool) -> Vec<u8> {
    let frames: Vec<Vec<u8>> = t.frames.iter().map(|f| frame_items(f, elide)).collect();
    let keys: Vec<Vec<u8>> = (0..t.keys).map(|i| item_int(i as u64 + 1)).collect();
    let blobs: Vec<Vec<u8>> = t.blobs.iter().map(|b| item_str(b)).collect();
    let body = item_list(&[
        item_int(t.chain_id),
        item_list(&keys),
        item_int(t.nonce),
        item_str(&t.sender),
        item_list(&frames),
        item_list(&[item_word(&t.max_fee), item_word(&t.tip)]),
        item_list(&blobs),
    ]);
    [&[0x06u8][..], &body].concat()
}

fn sig_hash(t: &T) -> [u8; 32] {
    keccak(&[&enc(t, true)])
}

fn witness_hash(t: &T) -> [u8; 32] {
    let digests: Vec<[u8; 32]> = t
        .frames
        .iter()
        .filter(|f| f.mode == 3)
        .map(|f| keccak(&[&f.data[64..]]))
        .collect();
    let parts: Vec<&[u8]> = digests.iter().map(|d| d.as_slice()).collect();
    keccak(&parts)
}

fn tx_hash(t: &T) -> [u8; 32] {
    let body = item_list(&[item_str(&sig_hash(t)), item_str(&witness_hash(t))]);
    keccak(&[&[&[0x06u8][..], &body].concat()])
}

// ---- gas, by plain arithmetic ----

fn tokens(d: &[u8]) -> u128 {
    d.iter().map(|b| if *b == 0 { 1u128 } else { 4 }).sum()
}

struct Gas {
    intrinsic: u128,
    floor: u128,
    standard: u128,
    max_gas: u128,
}

fn gas(t: &T) -> Gas {
    let n = t.frames.len() as u128;
    let mut tok = 0u128;
    let mut bytes = 0u128;
    let mut values = 0u128;
    let mut exec = 0u128;
    for f in &t.frames {
        tok += if f.mode == 3 {
            tokens(&f.data[..64]) + 4 * (f.data.len() as u128 - 64)
        } else {
            tokens(&f.data)
        };
        bytes += f.data.len() as u128;
        if f.value != [0; 32] && f.target.is_some() && f.target != Some(t.sender) {
            values += 6000;
        }
        exec += f.exec as u128;
    }
    let base = 12_000 + 475 * n + values;
    let intrinsic = base + 4 * tok;
    let floor = base + 10 * 4 * bytes;
    let standard = intrinsic + exec;
    Gas {
        intrinsic,
        floor,
        standard,
        max_gas: standard.max(floor),
    }
}

fn j_anchors(t: &T) -> String {
    let g = gas(t);
    j_obj(&[
        ("intrinsic", g.intrinsic.to_string()),
        ("floor", g.floor.to_string()),
        ("standard", g.standard.to_string()),
        ("maxGas", g.max_gas.to_string()),
    ])
}

fn small(w: &[u8; 32]) -> u128 {
    assert!(w[..16].iter().all(|b| *b == 0));
    u128::from_be_bytes(w[16..].try_into().unwrap())
}

// ---- section: hash ----

fn section_hash() -> String {
    let mut cases = vec![];
    let mut add = |name: &str, t: &T| {
        let proofs: Vec<String> = t
            .frames
            .iter()
            .filter(|f| f.mode == 3)
            .map(|f| j_hex(&keccak(&[&f.data[64..]])))
            .collect();
        cases.push(j_obj(&[
            ("name", j_str(name)),
            ("tx", j_hex(&enc(t, false))),
            ("sigHash", j_hex(&sig_hash(t))),
            ("proofDigests", j_arr(proofs)),
            ("witnessHash", j_hex(&witness_hash(t))),
            ("txHash", j_hex(&tx_hash(t))),
        ]));
    };
    add("send-65", &big());
    add(
        "send-87-sized",
        &send(proof_data(7219), V87, 112_700, &[9; 300], 50_000),
    );
    let mut t = good();
    t.frames.remove(0);
    add("no-proof-frames", &t);
    let mut t = good();
    t.frames.insert(1, f(3, 0, Some(V87), 5, &proof_data(0)));
    t.frames.insert(1, f(3, 0, Some(V65), 5, &proof_data(0)));
    add("two-empty-proofs", &t);
    let mut t = good();
    t.frames.insert(1, t.frames[0].clone());
    add("duplicate-proofs", &t);
    let mut t = good();
    t.frames[2].data = vec![0x55; 3_000];
    t.frames[2].value = word_of(u128::MAX);
    add("long-data-and-big-value", &t);
    let mut t = good();
    t.max_fee = MAX;
    t.tip = MAX;
    t.chain_id = u64::MAX;
    t.nonce = u64::MAX - 1;
    add("extreme-scalars", &t);
    let mut t = good();
    t.blobs = vec![[&[1u8][..], &[7u8; 31]].concat()];
    add("blob-hash", &t);
    format!("[\n    {}\n  ]", cases.join(",\n    "))
}

// ---- section: decode (malformed encodings) ----

#[derive(Clone)]
struct Raw {
    chain_id: Vec<u8>,
    keys: Vec<u8>,
    nonce: Vec<u8>,
    sender: Vec<u8>,
    frames: Vec<Vec<u8>>,
    fees: Vec<u8>,
    blobs: Vec<u8>,
}

fn raw_of(t: &T) -> Raw {
    Raw {
        chain_id: item_int(t.chain_id),
        keys: item_list(&[]),
        nonce: item_int(t.nonce),
        sender: item_str(&t.sender),
        frames: t.frames.iter().map(|f| frame_items(f, false)).collect(),
        fees: item_list(&[item_word(&t.max_fee), item_word(&t.tip)]),
        blobs: item_list(&[]),
    }
}

impl Raw {
    fn bytes(&self) -> Vec<u8> {
        let body = item_list(&[
            self.chain_id.clone(),
            self.keys.clone(),
            self.nonce.clone(),
            self.sender.clone(),
            item_list(&self.frames),
            self.fees.clone(),
            self.blobs.clone(),
        ]);
        [&[0x06u8][..], &body].concat()
    }
}

/// A frame as its six items, to be replaced one by one.
fn six(f: &F) -> [Vec<u8>; 6] {
    [
        item_int(f.mode),
        item_int(f.flags),
        item_str(f.target.as_ref().map(|t| t.as_slice()).unwrap_or(&[])),
        item_list(&[item_int(f.exec), item_int(f.state)]),
        item_word(&f.value),
        item_str(&f.data),
    ]
}

fn section_decode() -> String {
    let mut cases: Vec<String> = vec![];
    let mut add = |name: &str, rule: &str, bytes: Vec<u8>, err: Option<&str>| {
        cases.push(j_obj(&[
            ("name", j_str(name)),
            ("rule", j_str(rule)),
            ("tx", j_hex(&bytes)),
            ("error", j_opt(err)),
        ]));
    };
    let t = good();
    let r0 = raw_of(&t);
    add("decodes-a-good-send", "C2", r0.bytes(), None);

    let ncint: Vec<(&str, Vec<u8>)> = vec![
        ("zero-as-a-byte", vec![0x00]),
        ("leading-zero", vec![0x82, 0x00, 0x05]),
    ];
    for (label, bad) in &ncint {
        let mut r = r0.clone();
        r.nonce = bad.clone();
        add(
            &format!("c2-noncanonical-int-nonce-{label}"),
            "C2",
            r.bytes(),
            Some("Rlp(NonCanonicalInt)"),
        );
        let mut r = r0.clone();
        r.chain_id = bad.clone();
        add(
            &format!("c2-noncanonical-int-chain-{label}"),
            "C2",
            r.bytes(),
            Some("Rlp(NonCanonicalInt)"),
        );
        let mut r = r0.clone();
        let mut s = six(&t.frames[2]);
        s[1] = bad.clone();
        r.frames[2] = item_list(&s);
        add(
            &format!("c2-noncanonical-int-flags-{label}"),
            "C2",
            r.bytes(),
            Some("Rlp(NonCanonicalInt)"),
        );
        let mut r = r0.clone();
        r.fees = item_list(&[bad.clone(), item_int(1)]);
        add(
            &format!("c2-noncanonical-int-fee-{label}"),
            "C2",
            r.bytes(),
            Some("Rlp(NonCanonicalInt)"),
        );
    }
    let with_data = |data_item: Vec<u8>| {
        let mut r = r0.clone();
        let mut s = six(&t.frames[2]);
        s[5] = data_item;
        r.frames[2] = item_list(&s);
        r.bytes()
    };
    add(
        "c2-noncanonical-length-0x81-below-0x80",
        "C2",
        with_data(vec![0x81, 0x05]),
        Some("Rlp(NonCanonicalLength)"),
    );
    add(
        "c2-noncanonical-length-long-form-for-2-bytes",
        "C2",
        with_data(vec![0xb8, 0x02, 1, 2]),
        Some("Rlp(NonCanonicalLength)"),
    );
    add(
        "c2-noncanonical-length-outer-list",
        "C2",
        vec![0x06, 0xf8, 0x05, 0x80, 0x80, 0x80, 0x80, 0x80],
        Some("Rlp(NonCanonicalLength)"),
    );
    let mut b = r0.bytes();
    b.push(0);
    add("c2-trailing-bytes", "C2", b, Some("Rlp(TrailingBytes)"));
    for first in [0x02u8, 0x05, 0x07, 0xc0] {
        let mut b = r0.bytes();
        b[0] = first;
        add(
            &format!("c2-wrong-type-byte-{first:02x}"),
            "C2",
            b,
            Some("WrongType"),
        );
    }
    add("c2-empty-input", "C2", vec![], Some("WrongType"));
    let b = r0.bytes();
    for cut in [2usize, 10, b.len() / 2, b.len() - 1] {
        add(
            &format!("c2-truncated-{cut}"),
            "C2",
            b[..cut].to_vec(),
            Some("Rlp(Truncated)"),
        );
    }
    let body_items = |extra: Option<Vec<u8>>, drop_last: bool| {
        let mut items = vec![
            r0.chain_id.clone(),
            r0.keys.clone(),
            r0.nonce.clone(),
            r0.sender.clone(),
            item_list(&r0.frames),
            r0.fees.clone(),
            r0.blobs.clone(),
        ];
        if drop_last {
            items.pop();
        }
        if let Some(x) = extra {
            items.push(x);
        }
        [&[0x06u8][..], &item_list(&items)].concat()
    };
    add(
        "c2-payload-item-count-8",
        "C2",
        body_items(Some(item_int(1)), false),
        Some("Rlp(WrongShape)"),
    );
    add(
        "c2-payload-item-count-6",
        "C2",
        body_items(None, true),
        Some("Rlp(WrongShape)"),
    );
    add(
        "c2-string-for-the-payload",
        "C2",
        vec![0x06, 0x80],
        Some("Rlp(WrongShape)"),
    );

    for n in [19usize, 21] {
        let mut r = r0.clone();
        r.sender = item_str(&vec![0x11; n]);
        add(
            &format!("c3-bad-sender-len-{n}"),
            "C3",
            r.bytes(),
            Some("Rlp(WrongShape)"),
        );
        let mut r = r0.clone();
        let mut s = six(&t.frames[2]);
        s[2] = item_str(&vec![0x33; n]);
        r.frames[2] = item_list(&s);
        add(
            &format!("c3-bad-target-len-{n}"),
            "C3",
            r.bytes(),
            Some("Rlp(WrongShape)"),
        );
    }
    let s = six(&t.frames[2]);
    let mut r = r0.clone();
    r.frames[2] = item_list(&s[..5]);
    add(
        "c3-frame-item-count-5",
        "C3",
        r.bytes(),
        Some("Rlp(WrongShape)"),
    );
    let mut r = r0.clone();
    r.frames[2] = item_list(&[s.to_vec(), vec![item_int(1)]].concat());
    add(
        "c3-frame-item-count-7",
        "C3",
        r.bytes(),
        Some("Rlp(WrongShape)"),
    );
    let mut r = r0.clone();
    let mut s2 = six(&t.frames[2]);
    s2[3] = item_list(&[item_int(1)]);
    r.frames[2] = item_list(&s2);
    add(
        "c3-limits-item-count-1",
        "C3",
        r.bytes(),
        Some("Rlp(WrongShape)"),
    );
    let mut r = r0.clone();
    r.fees = item_list(&[item_int(1)]);
    add(
        "c3-fees-item-count-1",
        "C3",
        r.bytes(),
        Some("Rlp(WrongShape)"),
    );

    let with_field = |idx: usize, item: Vec<u8>| {
        let mut r = r0.clone();
        let mut s = six(&t.frames[2]);
        s[idx] = item;
        r.frames[2] = item_list(&s);
        r.bytes()
    };
    add(
        "c4-mode-4",
        "C4",
        with_field(0, item_int(4)),
        Some("InvalidMode"),
    );
    add(
        "c4-mode-2-40",
        "C4",
        with_field(0, item_int(1 << 40)),
        Some("InvalidMode"),
    );
    add(
        "c4-flags-bit3",
        "C4",
        with_field(1, item_int(8)),
        Some("InvalidFlags"),
    );
    add(
        "c4-flags-above-u8",
        "C4",
        with_field(1, item_int(0x103)),
        Some("InvalidFlags"),
    );
    add("c4-flags-7-decodes", "C4", with_field(1, item_int(7)), None);

    let mut r = r0.clone();
    r.nonce = item_str(&[1, 0, 0, 0, 0, 0, 0, 0, 0]);
    add("c5-nonce-2-64", "C5", r.bytes(), Some("NonceTooHigh"));
    let mut r = r0.clone();
    r.chain_id = item_str(&[1; 33]);
    add(
        "c5-chain-id-33-bytes",
        "C5",
        r.bytes(),
        Some("Rlp(TooLong)"),
    );
    let mut r = r0.clone();
    r.fees = item_list(&[item_str(&[1; 33]), item_int(1)]);
    add("c5-fee-33-bytes", "C5", r.bytes(), Some("Rlp(TooLong)"));
    let mut r = r0.clone();
    r.frames = (0..65)
        .map(|_| frame_items(&f(0, 0, Some(APP), 1, &[]), false))
        .collect();
    add("c5-frames-65", "C5", r.bytes(), Some("FrameCount"));
    let mut r = r0.clone();
    r.frames = (0..64)
        .map(|_| frame_items(&f(0, 0, Some(APP), 1, &[]), false))
        .collect();
    add("c5-frames-64-decodes", "C5", r.bytes(), None);
    let mut r = r0.clone();
    let mut s = six(&t.frames[2]);
    s[3] = item_list(&[item_str(&[1, 0, 0, 0, 0, 0, 0, 0, 0]), item_int(0)]);
    r.frames[2] = item_list(&s);
    add(
        "c8-limit-above-64-bits",
        "C8",
        r.bytes(),
        Some("TotalFrameGasOverflow"),
    );
    let mut r = r0.clone();
    r.keys = item_list(&[vec![0x00]]);
    add(
        "c6-nonce-key-not-an-integer",
        "C6",
        r.bytes(),
        Some("Rlp(NonCanonicalInt)"),
    );
    format!("[\n    {}\n  ]", cases.join(",\n    "))
}

// ---- section: static rules ----

fn section_static() -> String {
    let mut cases: Vec<String> = vec![];
    let mut add = |name: &str, rule: &str, t: &T, err: Option<&str>| {
        let expect = match err {
            Some(e) => j_obj(&[("error", j_str(e))]),
            None => j_obj(&[("anchors", j_anchors(t))]),
        };
        cases.push(j_obj(&[
            ("name", j_str(name)),
            ("rule", j_str(rule)),
            ("tx", j_hex(&enc(t, false))),
            ("expect", expect),
        ]));
    };
    add("a-good-send-65", "C5", &big(), None);
    add(
        "a-good-send-87-sized",
        "C27",
        &send(proof_data(7219), V87, 112_700, &[1, 2, 3, 4], 100_000),
        None,
    );
    add(
        "c27-floor-binds-65",
        "C27",
        &send(proof_data(5261), V65, 66_300, &[1, 2, 3, 4], 10_000),
        None,
    );
    add(
        "c27-floor-binds-87",
        "C27",
        &send(proof_data(7219), V87, 112_700, &[1, 2, 3, 4], 10_000),
        None,
    );
    add(
        "c26-value-cost-explicit-target",
        "C26",
        &{
            let mut t = good();
            t.frames[2].value = word_of(1);
            t
        },
        None,
    );
    add(
        "c26-value-cost-null-target-none",
        "C26",
        &{
            let mut t = good();
            t.frames[2].value = word_of(1);
            t.frames[2].target = None;
            t
        },
        None,
    );
    add(
        "c26-value-cost-self-target-none",
        "C26",
        &{
            let mut t = good();
            t.frames[2].value = word_of(1);
            t.frames[2].target = Some(SENDER);
            t
        },
        None,
    );
    let mut t = good();
    t.nonce = u64::MAX;
    add("c5-nonce-max", "C5", &t, Some("NonceTooHigh"));
    t.nonce = u64::MAX - 1;
    add("c5-nonce-max-minus-1", "C5", &t, None);
    let mut t = good();
    t.frames.clear();
    add("c5-frames-0", "C5", &t, Some("FrameCount"));
    let mut t = good();
    t.keys = 1;
    add(
        "c6-nonce-keys-nonempty",
        "C6",
        &t,
        Some("NonceKeysNotEmpty"),
    );
    let mut t = good();
    t.blobs = vec![[&[2u8][..], &[7u8; 31]].concat()];
    add("c7-blob-bad-version", "C7", &t, Some("BadBlobHash"));
    t.blobs = vec![vec![1u8; 31]];
    add("c7-blob-bad-length", "C7", &t, Some("BadBlobHash"));
    t.blobs = vec![[&[1u8][..], &[7u8; 31]].concat()];
    add("c7-blob-nonempty-profile", "C7", &t, Some("BlobsNotEmpty"));
    for (name, mode, idx) in [
        ("c8-value-in-default", 0u64, 1usize),
        ("c8-value-in-verify", 1, 1),
        ("c8-value-in-proof", 3, 0),
    ] {
        let mut t = good();
        if mode == 3 {
            t.frames[0].value = word_of(1);
        } else {
            t.frames.insert(idx, f(mode, 0, None, 1000, &[]));
            t.frames[idx].value = word_of(1);
        }
        add(name, "C8", &t, Some("ValueOnNonSender"));
    }
    let mut t = good();
    t.frames = vec![f(1, 3, None, 1, &[]), f(2, 0, Some(APP), u64::MAX, &[])];
    add("c8-gas-sum-2-64", "C8", &t, Some("TotalFrameGasOverflow"));
    t.frames = vec![f(1, 3, None, 0, &[]), f(2, 0, Some(APP), u64::MAX, &[])];
    add("c8-gas-sum-2-64-minus-1", "C8", &t, Some("GasCapExceeded"));
    let pf = |limit| f(3, 0, Some(V65), limit, &proof_data(0));
    let ver = f(1, 3, None, 40_000, &[]);
    let snd = f(2, 0, Some(APP), 1000, &[]);
    let mut t = good();
    t.frames = vec![ver.clone(), pf(5)];
    add("c9-proof-not-leading", "C9", &t, Some("ProofNotLeading"));
    t.frames = vec![pf(5), ver.clone(), snd.clone(), pf(5)];
    add("c9-proof-after-sender", "C9", &t, Some("ProofNotLeading"));
    t.frames = vec![pf(5), pf(5), ver.clone(), snd.clone()];
    add("c9-two-leading-proofs", "C9", &t, None);
    let mut short = pf(5);
    short.data.truncate(63);
    t.frames = vec![short, ver.clone()];
    add("c9-proof-data-63", "C9", &t, Some("ProofDataShort"));
    t.frames = vec![pf(5), ver.clone()];
    add("c9-proof-data-64", "C9", &t, None);
    let mut zero = pf(5);
    zero.data[0] = 0;
    t.frames = vec![zero, ver.clone()];
    add("c9-proof-key-zero", "C9", &t, Some("ProofKeyZero"));
    let mut p = pf(5);
    p.flags = 1;
    t.frames = vec![p, ver.clone()];
    add("c9-proof-flags", "C9", &t, Some("ProofFlags"));
    let mut p = pf(5);
    p.state = 1;
    t.frames = vec![p, ver.clone()];
    add("c9-proof-state-limit", "C9", &t, Some("ProofStateGas"));
    let vf = |flags, target| f(1, flags, target, 40_000, &[]);
    t.frames = vec![vf(2, Some(APP))];
    add(
        "c10-exec-scope-other-target",
        "C10",
        &t,
        Some("ApproveExecutionTarget"),
    );
    t.frames = vec![vf(3, None)];
    add("c10-exec-scope-null-target", "C10", &t, None);
    t.frames = vec![vf(3, Some(SENDER))];
    add("c10-exec-scope-sender-target", "C10", &t, None);
    t.frames = vec![vf(1, Some(APP))];
    add("c10-payment-scope-sponsor", "C10", &t, None);
    let sf = |flags| f(2, flags, Some(APP), 1000, &[]);
    t.frames = vec![ver.clone(), sf(4)];
    add("c11-atomic-last", "C11", &t, Some("AtomicLast"));
    t.frames = vec![sf(4), ver.clone()];
    add(
        "c11-atomic-before-verify",
        "C11",
        &t,
        Some("AtomicBeforeVerify"),
    );
    t.frames = vec![vf(4, None), sf(0)];
    add("c11-atomic-on-verify", "C11", &t, Some("AtomicOnVerify"));
    t.frames = vec![ver.clone(), sf(5), sf(0)];
    add("c11-scope-in-batch", "C11", &t, Some("ApproveScopeInBatch"));
    t.frames = vec![ver.clone(), sf(4), sf(1)];
    add(
        "c11-scope-on-terminator",
        "C11",
        &t,
        Some("ApproveScopeInBatch"),
    );
    t.frames = vec![ver.clone(), sf(4), sf(0)];
    add("c11-a-batch", "C11", &t, None);
    // the cap: exactly at it, one over, and the floor alone over it
    let base = {
        let mut t = good();
        t.frames = vec![f(1, 3, None, 0, &[]), f(2, 0, Some(APP), 0, &[])];
        gas(&t).intrinsic as u64
    };
    let exact = 16_777_216 - base;
    t.frames = vec![f(1, 3, None, 0, &[]), f(2, 0, Some(APP), exact, &[])];
    add("c12-cap-exact", "C12", &t, None);
    t.frames = vec![f(1, 3, None, 0, &[]), f(2, 0, Some(APP), exact + 1, &[])];
    add("c12-cap-plus-one", "C12", &t, Some("GasCapExceeded"));
    t.frames = vec![
        f(1, 3, None, 0, &[]),
        f(2, 0, Some(APP), u64::MAX - 1000, &[]),
    ];
    add("c12-sum-near-2-64", "C12", &t, Some("GasCapExceeded"));
    for (mode, name) in [(0u64, "default"), (1, "verify"), (2, "sender")] {
        let mut fr = f(mode, 0, if mode == 1 { None } else { Some(APP) }, 1000, &[]);
        fr.state = 1;
        let mut t = good();
        t.frames.insert(2, fr);
        add(
            &format!("c13-state-limit-1-in-{name}"),
            "C13",
            &t,
            Some("StateLimitNotZero"),
        );
    }
    let ex = |flags, data: &[u8]| f(1, flags, Some(EXPIRY), 1000, data);
    t.frames = vec![ex(0, &[0; 8]), ver.clone()];
    add("c14-expiry-ok", "C14", &t, None);
    t.frames = vec![ex(1, &[0; 8]), ver.clone()];
    add("c14-expiry-flags", "C14", &t, Some("ExpiryFlags"));
    t.frames = vec![ex(0, &[0; 7]), ver.clone()];
    add("c14-expiry-data-7", "C14", &t, Some("ExpiryDataLength"));
    t.frames = vec![ex(0, &[0; 9]), ver.clone()];
    add("c14-expiry-data-9", "C14", &t, Some("ExpiryDataLength"));
    t.frames = vec![ex(0, &[0; 8]), ex(0, &[0; 8]), ver.clone()];
    add("c14-two-expiry", "C14", &t, Some("ExpiryMultiple"));
    let mut s = ex(0, &[0; 8]);
    s.state = 1;
    t.frames = vec![s, ver.clone()];
    add("c14-expiry-state", "C14", &t, Some("ExpiryState"));
    let mut e = ex(0, &[0; 8]);
    e.value = word_of(1);
    t.frames = vec![e, ver.clone()];
    add(
        "c14-expiry-value-stopped-by-c8",
        "C14",
        &t,
        Some("ValueOnNonSender"),
    );
    let mut t2 = good();
    t2.sender = EXPIRY;
    t2.frames = vec![f(1, 3, None, 40_000, &[1, 2, 3])];
    add("c14-null-target-is-not-expiry", "C14", &t2, None);
    t.frames = vec![ver.clone(), f(2, 0, Some(EXPIRY), 1000, &[1, 2, 3])];
    add("c14-sender-frame-to-expiry-address-ok", "C14", &t, None);
    format!("[\n    {}\n  ]", cases.join(",\n    "))
}

// ---- section: fees and settlement ----

fn fee_case(t: &T, base_fee: u128) -> String {
    let g = gas(t);
    let max_fee = small(&t.max_fee);
    let tip_max = t.tip == MAX;
    let required = g.max_gas * base_fee;
    let expect = if max_fee < required {
        j_obj(&[("error", j_str("InsufficientMaxFee"))])
    } else {
        let room = max_fee - required;
        let tip = if tip_max {
            room
        } else {
            (small(&t.tip) * g.max_gas).min(room)
        };
        let max_cost = required + tip;
        j_obj(&[
            ("requiredMaxFee", j_hex(&word_of(required))),
            ("maxPriorityFee", j_hex(&word_of(tip))),
            ("maxCost", j_hex(&word_of(max_cost))),
            ("gasPrice", j_hex(&word_of(base_fee + tip / g.max_gas))),
        ])
    };
    j_obj(&[("baseFee", j_hex(&word_of(base_fee))), ("expect", expect)])
}

fn section_fees() -> String {
    let mut cases = vec![];
    let mut add = |name: &str, rule: &str, t: &T, base_fee: u128| {
        let fc = fee_case(t, base_fee);
        cases.push(format!(
            "{{\"name\": {}, \"rule\": {}, \"tx\": {}, {}",
            j_str(name),
            j_str(rule),
            j_hex(&enc(t, false)),
            &fc[1..]
        ));
    };
    let base = good();
    let mg = gas(&base).max_gas;
    let with = |max_fee: [u8; 32], tip: [u8; 32]| {
        let mut t = good();
        t.max_fee = max_fee;
        t.tip = tip;
        t
    };
    add(
        "c28-max-fee-exact",
        "C28",
        &with(word_of(mg * 7), word_of(0)),
        7,
    );
    add(
        "c28-max-fee-one-wei-below",
        "C28",
        &with(word_of(mg * 7 - 1), word_of(0)),
        7,
    );
    add(
        "c28-tip-capped",
        "C28",
        &with(word_of(mg * 7 + 1000), word_of(3)),
        7,
    );
    add(
        "c28-tip-full",
        "C28",
        &with(word_of(mg * 7 + 3 * mg + 5), word_of(3)),
        7,
    );
    add(
        "c28-tip-rounds-down",
        "C28",
        &with(word_of(mg * 7 + mg + 77), word_of(5)),
        7,
    );
    add("c28-tip-zero", "C28", &with(word_of(mg * 9), word_of(0)), 7);
    add(
        "c28-base-fee-zero",
        "C28",
        &with(word_of(5 * mg), word_of(5)),
        0,
    );
    add(
        "c28-no-overflow-u256",
        "C28",
        &with(word_of(1 << 100), MAX),
        7,
    );
    add(
        "c28-product-above-max-fee",
        "C28",
        &with(word_of(1 << 100), word_of(0)),
        1 << 90,
    );
    format!("[\n    {}\n  ]", cases.join(",\n    "))
}

fn section_settle() -> String {
    let mut cases = vec![];
    // used: execution gas used per frame (a proof frame's is its whole limit; a skipped frame's is 0)
    let mut add = |name: &str, rule: &str, t: &T, base_fee: u128, used: &[u64], refund: u64| {
        let g = gas(t);
        let max_fee = small(&t.max_fee);
        let required = g.max_gas * base_fee;
        let room = max_fee - required;
        let tip_cap = if t.tip == MAX {
            room
        } else {
            (small(&t.tip) * g.max_gas).min(room)
        };
        let max_cost = required + tip_cap;
        let unused: u128 = t
            .frames
            .iter()
            .zip(used)
            .map(|(f, u)| (f.exec - u) as u128)
            .sum();
        let before = g.standard - unused;
        let applied = (refund as u128).min(before / 5);
        let gas_used = (before - applied).max(g.floor);
        let base_paid = gas_used * base_fee;
        let tip_room = max_cost - base_paid;
        let tip_paid = if t.tip == MAX {
            tip_room
        } else {
            (small(&t.tip) * gas_used).min(tip_room)
        };
        let refund_amount = tip_room - tip_paid;
        let u: Vec<String> = used.iter().map(|x| x.to_string()).collect();
        cases.push(j_obj(&[
            ("name", j_str(name)),
            ("rule", j_str(rule)),
            ("tx", j_hex(&enc(t, false))),
            ("baseFee", j_hex(&word_of(base_fee))),
            ("used", j_arr(u)),
            ("refundCounter", refund.to_string()),
            (
                "expect",
                j_obj(&[
                    ("txUnusedGas", unused.to_string()),
                    ("gasUsedBeforeRefund", before.to_string()),
                    ("appliedRefund", applied.to_string()),
                    ("gasUsed", gas_used.to_string()),
                    ("baseFeePaid", j_hex(&word_of(base_paid))),
                    ("priorityFeePaid", j_hex(&word_of(tip_paid))),
                    ("payerRefund", j_hex(&word_of(refund_amount))),
                ]),
            ),
        ]));
    };
    let mk = |max_fee: u128, tip: [u8; 32], call_gas: u64| {
        let mut t = good();
        t.frames[2].exec = call_gas;
        t.max_fee = word_of(max_fee);
        t.tip = tip;
        t
    };
    let t = mk(10_000_000_000, word_of(2), 100_000);
    add(
        "c29-proof-frame-charged-limit",
        "C29",
        &t,
        7,
        &[66_300, 30_000, 100_000],
        0,
    );
    add(
        "c29-refund-cap-one-fifth",
        "C29",
        &t,
        7,
        &[66_300, 40_000, 100_000],
        u64::MAX,
    );
    add(
        "c29-refund-below-cap",
        "C29",
        &t,
        7,
        &[66_300, 40_000, 100_000],
        1234,
    );
    add(
        "c29-skipped-frames-unused",
        "C29",
        &t,
        7,
        &[66_300, 40_000, 0],
        0,
    );
    add(
        "c29-payer-refund-exact",
        "C29",
        &t,
        7,
        &[66_300, 31_337, 55_555],
        500,
    );
    let mut t = big();
    t.frames[2].exec = 10_000;
    t.max_fee = word_of(10_000_000_000);
    t.tip = word_of(2);
    add("c29-floor-binds", "C29", &t, 7, &[66_300, 0, 0], 0);
    let mg = gas(&mk(0, word_of(0), 100_000)).max_gas;
    let t = mk(mg * 7, word_of(0), 100_000);
    add(
        "c29-no-negative-refund",
        "C29",
        &t,
        7,
        &[66_300, 40_000, 100_000],
        0,
    );
    let t = mk(1 << 100, MAX, 100_000);
    add(
        "c29-tip-cap-max",
        "C29",
        &t,
        7,
        &[66_300, 40_000, 100_000],
        0,
    );
    add(
        "c29-tip-cap-max-partial-use",
        "C29",
        &t,
        7,
        &[66_300, 3, 5],
        99,
    );
    format!("[\n    {}\n  ]", cases.join(",\n    "))
}

// ---- section: the approval decision ----

#[allow(clippy::too_many_arguments)]
fn approve_oracle(
    sa: bool,
    payer: bool,
    scope: u64,
    flags: u64,
    rs: bool,
    addr_ok: bool,
    bal: u64,
    dead: bool,
) -> String {
    // The EIP's text, plainly (E:773-793). The result: "revert", or "grant:<approved>,<payer>,<extra>,<nonce>,<collect>".
    let revert = "revert".to_string();
    if !addr_ok {
        return revert;
    }
    let allowed = flags & 3;
    if scope == 0 || scope & !allowed != 0 {
        return revert;
    }
    let insufficient = bal < 100;
    let extra = if dead { 25_000 } else { 0 };
    let grant = |a: bool, p: bool, e: u64, n: bool| {
        format!(
            "grant:{},{},{},{},{}",
            a as u8, p as u8, e, n as u8, n as u8
        )
    };
    match scope {
        2 => {
            if sa || !rs {
                return revert;
            }
            format!("grant:1,{},0,0,0", payer as u8)
        }
        1 => {
            if payer || insufficient || !sa {
                return revert;
            }
            grant(sa, true, extra, true)
        }
        3 => {
            if sa || payer || !rs || insufficient {
                return revert;
            }
            grant(true, true, extra, true)
        }
        _ => revert,
    }
}

fn section_approve() -> String {
    // Each row: "sender_approved,payer_set,scope,frame_flags,target_is_sender,address_is_target,balance,sender_dead => outcome";
    // max_cost is 100. A scope of 256 and above is a scope with a bit outside the byte.
    let mut rows = vec![];
    for sa in [false, true] {
        for payer in [false, true] {
            for scope in [0u64, 1, 2, 3, 4, 256] {
                for flags in [0u64, 1, 2, 3, 7] {
                    for rs in [false, true] {
                        for addr_ok in [false, true] {
                            for bal in [99u64, 100] {
                                for dead in [false, true] {
                                    let out = approve_oracle(
                                        sa, payer, scope, flags, rs, addr_ok, bal, dead,
                                    );
                                    rows.push(format!(
                                        "\"{},{},{},{},{},{},{},{} => {}\"",
                                        sa as u8,
                                        payer as u8,
                                        scope,
                                        flags,
                                        rs as u8,
                                        addr_ok as u8,
                                        bal,
                                        dead as u8,
                                        out
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    format!("[\n    {}\n  ]", rows.join(",\n    "))
}

// ---- section: the frame loop ----

/// A scripted run. Frames are (mode, flags); a result is ok or not; `approves` lists the frames
/// that commit an approval of payer and sender before they end.
fn loop_case(
    name: &str,
    rule: &str,
    frames: &[(u64, u64)],
    results: &[(bool, u64)],
    approves: &[usize],
) -> String {
    let n = frames.len();
    let flagged = |i: usize| frames[i].1 & 4 != 0;
    // batch[i] = Some((first, last)) of the batch frame i belongs to
    let mut batch: Vec<Option<(usize, usize)>> = vec![None; n];
    let mut i = 0;
    while i < n {
        if flagged(i) {
            let first = i;
            let mut last = i;
            while last < n && flagged(last) {
                last += 1;
            }
            let last = last.min(n - 1);
            for slot in batch.iter_mut().take(last + 1).skip(first) {
                *slot = Some((first, last));
            }
            i = last + 1;
        } else {
            i += 1;
        }
    }
    let mut skipped = vec![false; n];
    let mut begins: Vec<String> = vec![];
    let mut ends: Vec<String> = vec![];
    let mut statuses: Vec<String> = vec![];
    let mut used: Vec<String> = vec![];
    let mut approved = false;
    let mut payer = false;
    let mut error: Option<&str> = None;
    for i in 0..n {
        if skipped[i] {
            begins.push("skip".into());
            ends.push("-".into());
            statuses.push("2".into());
            used.push("0".into());
            continue;
        }
        if frames[i].0 == 2 && !approved {
            error = Some("SenderBeforeApproval");
            break;
        }
        let opens = matches!(batch[i], Some((first, _)) if first == i);
        begins.push(if opens { "run_open" } else { "run" }.into());
        let (ok, g) = results[i];
        let (entry_a, entry_p) = (approved, payer);
        if approves.contains(&i) {
            approved = true;
            payer = true;
        }
        used.push(if frames[i].0 == 3 {
            "WHOLE".into()
        } else {
            g.to_string()
        });
        if !ok {
            approved = entry_a;
            payer = entry_p;
            if frames[i].0 == 3 {
                error = Some("ClaimFailed");
                break;
            }
            if frames[i].0 == 1 {
                error = Some("VerifyFailed");
                break;
            }
            statuses.push("0".into());
            match batch[i] {
                Some((first, last)) => {
                    ends.push(format!("unroll:{first}"));
                    if i < last && flagged(i) {
                        for s in skipped.iter_mut().take(last + 1).skip(i + 1) {
                            *s = true;
                        }
                    }
                }
                None => ends.push("continue".into()),
            }
        } else {
            statuses.push("1".into());
            ends.push("continue".into());
        }
    }
    let finish = if error.is_some() {
        None
    } else if payer {
        Some("ok")
    } else {
        Some("NoPayer")
    };
    let fr: Vec<String> = frames
        .iter()
        .map(|(m, fl)| format!("[{m}, {fl}]"))
        .collect();
    let rs: Vec<String> = results
        .iter()
        .map(|(ok, g)| format!("[{}, {g}]", ok))
        .collect();
    let ap: Vec<String> = approves.iter().map(|a| a.to_string()).collect();
    let q = |v: &[String]| j_arr(v.iter().map(|s| j_str(s)).collect());
    let expect = match error {
        Some(e) => j_obj(&[("error", j_str(e))]),
        None => j_obj(&[
            ("begins", q(&begins)),
            ("ends", q(&ends)),
            ("statuses", q(&statuses)),
            ("used", q(&used)),
            ("finish", j_opt(finish)),
        ]),
    };
    j_obj(&[
        ("name", j_str(name)),
        ("rule", j_str(rule)),
        ("frames", j_arr(fr)),
        ("results", j_arr(rs)),
        ("approves", j_arr(ap)),
        ("expect", expect),
    ])
}

fn section_loop() -> String {
    let mut c = vec![];
    let ok = |g| (true, g);
    let bad = |g| (false, g);
    // mode: 0 default, 1 verify, 2 sender, 3 proof; flags: 4 is the batch flag
    c.push(loop_case(
        "a-normal-send",
        "C24",
        &[(3, 0), (1, 3), (2, 0)],
        &[ok(0), ok(30_000), ok(70_000)],
        &[1],
    ));
    c.push(loop_case(
        "c24-sender-first-no-approval",
        "C24",
        &[(2, 0)],
        &[ok(0)],
        &[],
    ));
    c.push(loop_case(
        "c24-skipped-sender-before-approval-valid",
        "C24",
        &[(3, 0), (0, 4), (2, 0), (1, 3)],
        &[ok(0), bad(5000), ok(0), ok(100)],
        &[3],
    ));
    c.push(loop_case(
        "c24-sender-before-approval-default-succeeds-invalid",
        "C24",
        &[(3, 0), (0, 4), (2, 0), (1, 3)],
        &[ok(0), ok(5000), ok(0), ok(100)],
        &[3],
    ));
    c.push(loop_case(
        "c24-verify-halt-invalid",
        "C24",
        &[(1, 3)],
        &[bad(40_000)],
        &[],
    ));
    c.push(loop_case(
        "c24-verify-revert-after-approve-unrolled",
        "C24",
        &[(1, 3)],
        &[bad(40_000)],
        &[0],
    ));
    c.push(loop_case(
        "c24-claim-fails",
        "C24",
        &[(3, 0), (1, 3)],
        &[bad(0), ok(0)],
        &[1],
    ));
    c.push(loop_case(
        "c24-no-payer",
        "C24",
        &[(1, 3), (2, 0)],
        &[ok(1), ok(5)],
        &[],
    ));
    c.push(loop_case(
        "c24-no-payer-after-batch-skip",
        "C24",
        &[(0, 4), (1, 3)],
        &[bad(5000), ok(0)],
        &[1],
    ));
    c.push(loop_case(
        "ar10-batch-maximal-run",
        "AR10",
        &[(1, 3), (2, 4), (2, 0), (2, 4), (2, 0), (2, 0)],
        &[ok(1), ok(100), bad(1000), ok(200), bad(1000), ok(300)],
        &[0],
    ));
    c.push(loop_case(
        "ar10-skipped-status-2",
        "AR10",
        &[(1, 3), (2, 4), (2, 0), (2, 4), (2, 0), (2, 0)],
        &[ok(1), bad(700), ok(0), ok(200), ok(300), ok(1)],
        &[0],
    ));
    c.push(loop_case(
        "ar10-skip-runs-through-the-batch",
        "AR10",
        &[(1, 3), (2, 4), (2, 4), (2, 0), (2, 0)],
        &[ok(1), bad(1000), ok(0), ok(0), ok(50)],
        &[0],
    ));
    c.push(loop_case(
        "ar10-terminal-frame-fails",
        "AR10",
        &[(1, 3), (2, 4), (2, 0), (2, 0)],
        &[ok(1), ok(800), bad(1000), ok(7)],
        &[0],
    ));
    c.push(loop_case(
        "ar10-failure-outside-batch",
        "AR10",
        &[(1, 3), (2, 0), (2, 0)],
        &[ok(1), bad(1000), ok(5)],
        &[0],
    ));
    format!("[\n    {}\n  ]", c.join(",\n    "))
}

// ---- section: ML-DSA claims ----

/// A level of ML-DSA and its verifier: the sizes of FIPS 204, the address, the limit that holds (the verifier's gas and the entry
/// access of 100), and the other level's address and a limit that covers it.
struct Lvl {
    tag: &'static str,
    own: Addr,
    limit: u64,
    pk_len: usize,
    sig_len: usize,
    other: Addr,
    other_limit: u64,
}

const L65: Lvl = Lvl {
    tag: "65",
    own: V65,
    limit: 37_900,
    pk_len: 1952,
    sig_len: 3309,
    other: V87,
    other_limit: 120_000,
};

const L87: Lvl = Lvl {
    tag: "87",
    own: V87,
    limit: 57_400,
    pk_len: 2592,
    sig_len: 4627,
    other: V65,
    other_limit: 120_000,
};

// The release's figures for SLH-DSA-SHA2 (the cost measurement's fit): the base gas of each set, the gas of a message word, and the gas of the `0x7715` verifier.
const SLH_B128S: u64 = 31_113;
const SLH_B192S: u64 = 91_255;
const SLH_B256S: u64 = 136_595;
const SLH_PER_WORD: u64 = 30;
const SLH_G: u64 = 31_200;

/// SLH-DSA-SHA2-128s at `0x7715`: FIPS 205's sizes, and the ML-DSA-87 address with a limit that covers it.
const L128S: Lvl = Lvl {
    tag: "128s",
    own: V128S,
    limit: SLH_G + 100,
    pk_len: 32,
    sig_len: 7856,
    other: V87,
    other_limit: 120_000,
};

#[allow(clippy::large_enum_variant)]
enum Key {
    K65(ml_dsa_65::MLDSA65SigningKey),
    K87(ml_dsa_87::MLDSA87SigningKey),
    S128(slh_dsa::SigningKey<slh_dsa::Sha2_128s>),
}

struct Signer {
    pk: Vec<u8>,
    sk: Key,
}

fn signer(l: &Lvl, seed: u8) -> Signer {
    if l.tag == "128s" {
        // SK.seed, SK.prf and PK.seed, 16 bytes each, from the one 48-byte seed.
        let s = [seed; 48];
        let sk = slh_dsa::SigningKey::slh_keygen_internal(&s[..16], &s[16..32], &s[32..]);
        let vk: &slh_dsa::VerifyingKey<slh_dsa::Sha2_128s> = sk.as_ref();
        Signer {
            pk: vk.to_bytes().to_vec(),
            sk: Key::S128(sk),
        }
    } else if l.tag == "65" {
        let kp = ml_dsa_65::generate_key_pair([seed; 32]);
        Signer {
            pk: kp.verification_key.as_ref().to_vec(),
            sk: Key::K65(kp.signing_key),
        }
    } else {
        let kp = ml_dsa_87::generate_key_pair([seed; 32]);
        Signer {
            pk: kp.verification_key.as_ref().to_vec(),
            sk: Key::K87(kp.signing_key),
        }
    }
}

impl Signer {
    fn sign(&self, msg: &[u8]) -> Vec<u8> {
        match &self.sk {
            Key::K65(k) => ml_dsa_65::sign(k, msg, b"", [7u8; 32])
                .expect("sign")
                .as_ref()
                .to_vec(),
            Key::K87(k) => ml_dsa_87::sign(k, msg, b"", [7u8; 32])
                .expect("sign")
                .as_ref()
                .to_vec(),
            // The deterministic variant of FIPS 205: the randomizer comes from the key.
            Key::S128(k) => k
                .try_sign_with_context(msg, &[], None)
                .expect("sign")
                .to_bytes()
                .to_vec(),
        }
    }
    fn key_hash(&self) -> [u8; 32] {
        keccak(&[&self.pk])
    }
}

/// The transaction whose proof frame holds `data`, with a VERIFY frame behind it.
fn claim_tx(verifier: Addr, limit: u64, data: &[u8]) -> T {
    let mut t = good();
    t.frames = vec![
        f(3, 0, Some(verifier), limit, data),
        f(1, 3, None, 40_000, &[]),
    ];
    t
}

/// A valid proof's data for this verifier and limit: the hash does not cover the proof bytes, so
/// it is taken with a placeholder proof of the same length.
fn signed_data(l: &Lvl, s: &Signer, verifier: Addr, limit: u64) -> Vec<u8> {
    let mut d = s.key_hash().to_vec();
    d.extend_from_slice(&[0; 32]);
    d.extend_from_slice(&vec![0u8; l.pk_len + l.sig_len]);
    let sig = sig_hash(&claim_tx(verifier, limit, &d));
    let mut d = s.key_hash().to_vec();
    d.extend_from_slice(&[0; 32]);
    d.extend_from_slice(&s.pk);
    d.extend_from_slice(&s.sign(&sig));
    d
}

/// The claims of one level, with real signatures: the 65 level's names and cases are those of the first file.
fn section_claims(l: &Lvl) -> String {
    let s = signer(l, 1);
    let other = signer(l, 2);
    let (tag, own, limit) = (l.tag, l.own, l.limit);
    let mut cases = vec![];
    let mut add = |name: &str, rule: &str, t: &T, expect: &str| {
        cases.push(j_obj(&[
            ("name", j_str(name)),
            ("rule", j_str(rule)),
            ("tx", j_hex(&enc(t, false))),
            ("sigHash", j_hex(&sig_hash(t))),
            ("expect", j_str(expect)),
        ]));
    };
    let valid = signed_data(l, &s, own, limit);
    add(
        &format!("c16-{tag}-valid"),
        "C16",
        &claim_tx(own, limit, &valid),
        "Holds",
    );
    add(
        &format!("c16-{tag}-gas-exact"),
        "C16",
        &claim_tx(own, limit, &valid),
        "Holds",
    );
    for short in [limit - 1, 100] {
        let d = signed_data(l, &s, own, short);
        add(
            &format!("c16-{tag}-gas-short-{short}"),
            "C16",
            &claim_tx(own, short, &d),
            "Fails",
        );
    }
    let d = signed_data(l, &s, own, 1_000_000);
    add(
        &format!("c16-{tag}-gas-plenty"),
        "C16",
        &claim_tx(own, 1_000_000, &d),
        "Holds",
    );
    let mut d = valid.clone();
    d[0] ^= 1;
    add(
        &format!("c16-{tag}-wrong-key-hash"),
        "C16",
        &claim_tx(own, limit, &d),
        "Fails",
    );
    let mut d = valid.clone();
    d[..32].copy_from_slice(&other.key_hash());
    add(
        &format!("c16-{tag}-other-signers-key-hash"),
        "C16",
        &claim_tx(own, limit, &d),
        "Fails",
    );
    add(
        &format!("c16-{tag}-short-proof"),
        "C16",
        &claim_tx(own, limit, &valid[..valid.len() - 1]),
        "Fails",
    );
    let mut d = valid.clone();
    d.push(0);
    add(
        &format!("c16-{tag}-long-proof"),
        "C16",
        &claim_tx(own, limit, &d),
        "Fails",
    );
    add(
        &format!("c16-{tag}-no-proof"),
        "C16",
        &claim_tx(own, limit, &valid[..64]),
        "Fails",
    );
    // an explicit message the signature is not over, and one it is over
    let msg = [0x5au8; 32];
    let mut d = s.key_hash().to_vec();
    d.extend_from_slice(&[0x6b; 32]);
    d.extend_from_slice(&s.pk);
    d.extend_from_slice(&s.sign(&msg));
    add(
        &format!("c16-{tag}-other-message"),
        "C16",
        &claim_tx(own, limit, &d),
        "Fails",
    );
    let mut d = s.key_hash().to_vec();
    d.extend_from_slice(&msg);
    d.extend_from_slice(&s.pk);
    d.extend_from_slice(&s.sign(&msg));
    add(
        &format!("c16-{tag}-explicit-message-signed"),
        "C16",
        &claim_tx(own, limit, &d),
        "Holds",
    );
    // the other level's address with this level's proof
    add(
        &format!("c16-{tag}-other-level-proof"),
        "C16",
        &claim_tx(l.other, l.other_limit, &valid),
        "Fails",
    );
    for at in [64 + l.pk_len, valid.len() - 1] {
        let mut d = valid.clone();
        d[at] ^= 1;
        add(
            &format!("c16-{tag}-flipped-bit-sig-{at}"),
            "C16",
            &claim_tx(own, limit, &d),
            "Fails",
        );
    }
    for at in [64, 64 + l.pk_len - 1] {
        let mut d = valid.clone();
        d[at] ^= 1;
        add(
            &format!("c16-{tag}-flipped-bit-key-{at}"),
            "C16",
            &claim_tx(own, limit, &d),
            "Fails",
        );
    }
    let mut t = claim_tx(own, limit, &valid);
    t.nonce += 1;
    add(
        &format!("c16-a-{tag}-signature-for-another-nonce"),
        "C16",
        &t,
        "Fails",
    );
    for (name, target) in [
        ("a-contract", APP),
        ("0x81a1", verifier(0x81a1)),
        (
            "a-precompile-address",
            verifier(match l.tag {
                "65" => 0x13,
                "87" => 0x14,
                _ => 0x15,
            }),
        ),
    ] {
        add(
            &format!("c16-{tag}-target-is-{name}"),
            "C16",
            &claim_tx(target, limit, &valid),
            "ContractVerifier",
        );
    }
    format!("[\n    {}\n  ]", cases.join(",\n    "))
}

// ---- section: receipts and activation ----

fn section_receipts() -> String {
    let mut cases = vec![];
    let mut add = |name: &str, cum: u64, payer: Addr, frames: &[(u64, u64, Vec<u8>)]| {
        let fr: Vec<Vec<u8>> = frames
            .iter()
            .map(|(s, g, logs)| {
                item_list(&[
                    item_int(*s),
                    item_list(&[item_int(*g), item_int(0)]),
                    logs.clone(),
                ])
            })
            .collect();
        let bytes = [
            &[0x06u8][..],
            &item_list(&[item_int(cum), item_str(&payer), item_list(&fr)]),
        ]
        .concat();
        let fr_j: Vec<String> = frames
            .iter()
            .map(|(s, g, l)| format!("[{s}, {g}, {}]", j_hex(l)))
            .collect();
        cases.push(j_obj(&[
            ("name", j_str(name)),
            ("rule", j_str("C18")),
            ("cumulativeGasUsed", cum.to_string()),
            ("payer", j_hex(&payer)),
            ("frames", j_arr(fr_j)),
            ("expect", j_hex(&bytes)),
        ]));
    };
    let log = item_list(&[item_list(&[
        item_str(&[7; 20]),
        item_list(&[]),
        item_str(&[1, 2, 3]),
    ])]);
    add(
        "c18-three-frames",
        1_234_567,
        SENDER,
        &[
            (1, 66_300, vec![0xc0]),
            (0, 40_000, log.clone()),
            (1, 5, vec![0xc0]),
        ],
    );
    add("c18-skipped-status-2", 21_000, APP, &[(2, 0, vec![0xc0])]);
    add(
        "c18-cumulative-edges",
        u64::MAX,
        SENDER,
        &[(1, 0x80, vec![0xc0]), (1, 0x7f, log)],
    );
    add("c18-no-frames", 0, SENDER, &[]);
    format!("[\n    {}\n  ]", cases.join(",\n    "))
}

fn section_activation() -> String {
    // entries (rev, time); the ML-DSA settings are not part of the answer
    let sets: [(&str, Vec<(u32, u64)>); 3] = [
        ("one-entry", vec![(1, 1000)]),
        ("two-entries", vec![(1, 100), (2, 200)]),
        ("none", vec![]),
    ];
    let mut cases = vec![];
    for (name, entries) in sets {
        let e: Vec<String> = entries.iter().map(|(r, t)| format!("[{r}, {t}]")).collect();
        let mut times = vec![0u64, 99, 100, 199, 200, 999, 1000, 1001, u64::MAX];
        times.sort();
        let answers: Vec<String> = times
            .iter()
            .map(|t| {
                let best = entries
                    .iter()
                    .filter(|(_, et)| et <= t)
                    .max_by_key(|(_, et)| *et);
                format!(
                    "[{t}, {}]",
                    best.map(|(r, _)| r.to_string())
                        .unwrap_or_else(|| "null".into())
                )
            })
            .collect();
        cases.push(j_obj(&[
            ("name", j_str(name)),
            ("rule", j_str("C25")),
            ("entries", j_arr(e)),
            ("at", j_arr(answers)),
        ]));
    }
    format!("[\n    {}\n  ]", cases.join(",\n    "))
}

// ---- section: the opcodes' values ----

fn section_ops() -> String {
    // A sample transaction and, for each (current frame, param), what TXPARAM answers; and for the
    // frames done so far, what FRAMEPARAM answers. Frame i, once done, succeeded having used 10 * (i + 1).
    let mut t = good();
    t.nonce = 42;
    t.max_fee = word_of(1000);
    t.tip = word_of(3);
    t.frames = vec![
        f(3, 0, Some(V65), 66_300, &proof_data(6)),
        f(1, 3, None, 40_000, &[]),
        {
            let mut x = f(2, 4, Some(APP), 777, &[9, 8, 7]);
            x.value = word_of(5);
            x
        },
        f(2, 0, Some(APP), 1, &[1]),
    ];
    let sig = sig_hash(&t);
    let addr_word = |a: &Addr| {
        let mut w = [0u8; 32];
        w[12..].copy_from_slice(a);
        w
    };
    let mut tx_rows = vec![];
    for cur in [0usize, 2] {
        for p in 0u64..=0x0d {
            let v: Option<[u8; 32]> = match p {
                0 => Some(word_of(6)),
                1 => Some(word_of(42)),
                2 => Some(addr_word(&SENDER)),
                3 => Some(word_of(3)),
                4 => Some(word_of(1000)),
                7 => Some(word_of(0)),
                8 => Some(sig),
                9 => Some(word_of(4)),
                0x0a => Some(word_of(cur as u64 as u128)),
                0x0b => Some(word_of(0)),
                _ => None,
            };
            tx_rows.push(format!(
                "[{cur}, {p}, {}]",
                v.map(|w| j_hex(&w)).unwrap_or_else(|| "null".into())
            ));
        }
    }
    let mut fp_rows = vec![];
    let done = 3usize; // the current frame is 3
    for idx in 0usize..5 {
        for p in 0u64..=0x0c {
            let fr = t.frames.get(idx);
            let v: Option<[u8; 32]> = fr.and_then(|fr| {
                let target = fr.target.unwrap_or(t.sender);
                match p {
                    0 => Some(addr_word(&target)),
                    1 => Some(word_of(fr.exec as u128)),
                    2 => Some(word_of(fr.mode as u128)),
                    3 => Some(word_of(fr.flags as u128)),
                    4 => Some(word_of(fr.data.len() as u128)),
                    5 => (idx < done).then(|| word_of(1)),
                    6 => Some(word_of((fr.flags & 3) as u128)),
                    7 => Some(word_of(((fr.flags >> 2) & 1) as u128)),
                    8 => Some(fr.value),
                    9 => Some(word_of(0)),
                    0x0a => (idx < done).then(|| {
                        word_of(if fr.mode == 3 {
                            fr.exec as u128
                        } else {
                            10 * (idx as u128 + 1)
                        })
                    }),
                    0x0b => (idx < done).then(|| word_of(0)),
                    _ => None,
                }
            });
            fp_rows.push(format!(
                "[{idx}, {p}, {}]",
                v.map(|w| j_hex(&w)).unwrap_or_else(|| "null".into())
            ));
        }
    }
    // framedata from the current frame: data, or null for a halt
    let mut fd_rows = vec![];
    for cur in [0usize, 2] {
        for idx in 0usize..5 {
            let v = if t.frames[cur].mode == 3 {
                None
            } else {
                t.frames
                    .get(idx)
                    .filter(|x| x.mode != 3)
                    .map(|x| j_hex(&x.data))
            };
            fd_rows.push(format!(
                "[{cur}, {idx}, {}]",
                v.unwrap_or_else(|| "null".into())
            ));
        }
    }
    format!(
        "{{\"tx\": {}, \"txparam\": [\n      {}\n    ], \"frameparamAfterThreeFrames\": [\n      {}\n    ], \"framedata\": [\n      {}\n    ]}}",
        j_hex(&enc(&t, false)),
        tx_rows.join(",\n      "),
        fp_rows.join(",\n      "),
        fd_rows.join(",\n      ")
    )
}

fn main() {
    let mldsa = "{\"time\": 0, \"base44\": 24057, \"base65\": 37380, \"perWord\": 6, \"time87\": 0, \"base87\": 56743, \"mldsa65Gas\": 37800, \"mldsa87Gas\": 57300}";
    let settings = format!("\"settings\": {mldsa}");
    // `claims` writes the ML-DSA-65 claims and `claims87` the ML-DSA-87 claims (real signatures, large); no argument writes the rest.
    match std::env::args().nth(1).as_deref() {
        Some("claims") => {
            println!(
                "{{\n  {settings},\n  \"claims\": {}\n}}",
                section_claims(&L65)
            );
            return;
        }
        Some("claims87") => {
            println!(
                "{{\n  {settings},\n  \"claims\": {}\n}}",
                section_claims(&L87)
            );
            return;
        }
        Some("claims-slh128s") => {
            // The key's 48 bytes: `signer` takes the seed 1 for the valid claims.
            let seed = hex(&[1u8; 48]);
            println!(
                "{{\n  \"seed\": \"{seed}\",\n  \"settings\": {{\"mldsa\": {mldsa}, \"ostiaSlhDsa\": {{\"time\": 0, \"base128s\": {SLH_B128S}, \"base192s\": {SLH_B192S}, \"base256s\": {SLH_B256S}, \"perWord\": {SLH_PER_WORD}}}, \"verifiers\": {{\"0x7713\": 37800, \"0x7714\": 57300, \"0x7715\": {SLH_G}}}}},\n  \"claims\": {}\n}}",
                section_claims(&L128S)
            );
            return;
        }
        Some("verifiers") => {
            let rows = ostia_frames::VERIFIERS.map(|r| {
                let a = hex(&r.address);
                let s = r.scheme;
                format!("  {{\"address\": \"0x{}\", \"precompile\": \"0x{:x}\", \"keyLen\": {}, \"sigLen\": {}}}", a.trim_start_matches('0'), s.id.precompile().unwrap(), s.key_len, s.sig_len)
            });
            println!("[\n{}\n]", rows.join(",\n"));
            return;
        }
        _ => {}
    }
    println!("{{");
    println!("  {settings},");
    println!("  \"chainId\": {CHAIN_ID},");
    println!("  \"hash\": {},", section_hash());
    println!("  \"decode\": {},", section_decode());
    println!("  \"static\": {},", section_static());
    println!("  \"fees\": {},", section_fees());
    println!("  \"settle\": {},", section_settle());
    println!("  \"approve\": {},", section_approve());
    println!("  \"frameLoop\": {},", section_loop());
    println!("  \"receipts\": {},", section_receipts());
    println!("  \"activation\": {},", section_activation());
    println!("  \"opcodes\": {}", section_ops());
    println!("}}");
}
