// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! RLP, the transactions root and the header check behave as they did before they moved into the
//! crate `zk-rlp` (`rlp/`), which `formal/` proves. `tests/rlp_old/` holds the three files as they
//! were then (iterators, closures, slices carried through loops); every input of a large generated
//! family must give the same answer from the code in use, a refusal's text included: byte strings
//! that are encodings written well, badly and not at all, lists nested past the depth limit, tries
//! of up to 300 values, and headers with their transaction lists.

mod common;

use common::reth_block;
use sha3::{Digest, Keccak256};

pub fn keccak(b: &[u8]) -> [u8; 32] {
    Keccak256::digest(b).into()
}

#[allow(dead_code)]
#[path = "rlp_old/block.rs"]
mod block;
#[allow(dead_code)]
#[path = "rlp_old/rlp.rs"]
mod rlp;
#[allow(dead_code)]
#[path = "rlp_old/trie.rs"]
mod trie;

use zk_sidecar::{block as new_block, rlp as new_rlp, trie as new_trie};

/// A fixed pseudo-random generator (xorshift64*), so that a failure repeats.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n)
            .map(|_| match self.below(4) {
                0 => self.below(0x80) as u8,
                1 => 0,
                _ => self.next() as u8,
            })
            .collect()
    }
}

/// The lengths at which RLP changes shape.
const LENGTHS: [usize; 14] = [0, 1, 2, 5, 31, 32, 54, 55, 56, 57, 255, 256, 300, 1000];

/// A length, written long or short, with leading zeros or without, as the generator likes.
fn loose_header(r: &mut Rng, short: u8, len: usize, canonical: bool) -> Vec<u8> {
    let be: Vec<u8> = {
        let b = (len as u64).to_be_bytes();
        b[b.iter().position(|&x| x != 0).unwrap_or(8)..].to_vec()
    };
    if canonical {
        return if len < 56 {
            vec![short + len as u8]
        } else {
            [vec![short + 55 + be.len() as u8], be].concat()
        };
    }
    match r.below(4) {
        0 if len < 56 => vec![short + len as u8],
        1 => {
            // the long form for any length, with up to two leading zeros
            let zeros = r.below(3) as usize;
            let be = [vec![0; zeros], if be.is_empty() { vec![0] } else { be }].concat();
            [vec![short + 55 + be.len() as u8], be].concat()
        }
        _ => {
            let be = if be.is_empty() { vec![0] } else { be };
            [vec![short + 55 + be.len() as u8], be].concat()
        }
    }
}

/// An encoding of a random item tree. With `loose`, lengths may be written badly and a single
/// byte below 0x80 may carry a string header.
fn gen_item(r: &mut Rng, depth: usize, loose: bool) -> Vec<u8> {
    let canonical = |r: &mut Rng| !loose || r.below(5) != 0;
    if depth == 0 || r.below(3) == 0 {
        let len = if r.below(3) == 0 {
            LENGTHS[r.below(LENGTHS.len() as u64) as usize]
        } else {
            r.below(70) as usize
        };
        let payload = r.bytes(len);
        if len == 1 && payload[0] < 0x80 && canonical(r) {
            return payload;
        }
        let c = canonical(r);
        return [loose_header(r, 0x80, len, c), payload].concat();
    }
    let count = r.below(6) as usize;
    let mut payload = Vec::new();
    for _ in 0..count {
        payload.extend(gen_item(r, depth - 1, loose));
    }
    if r.below(30) == 0 {
        let n = 1 + r.below(3) as usize;
        payload.extend(r.bytes(n));
    }
    let c = canonical(r);
    [loose_header(r, 0xc0, payload.len(), c), payload].concat()
}

/// Damages an encoding: flips, cuts, adds, or swaps a header byte.
fn damage(r: &mut Rng, mut b: Vec<u8>) -> Vec<u8> {
    match r.below(7) {
        0 if !b.is_empty() => {
            let i = r.below(b.len() as u64) as usize;
            b[i] ^= 1 << r.below(8);
        }
        1 if !b.is_empty() => b.truncate(r.below(b.len() as u64) as usize),
        2 => {
            let n = 1 + r.below(4) as usize;
            b.extend(r.bytes(n))
        }
        3 if !b.is_empty() => b[0] = r.next() as u8,
        4 if !b.is_empty() => {
            let i = r.below(b.len() as u64) as usize;
            b[i] = [0, 0x7f, 0x80, 0xb7, 0xb8, 0xbf, 0xc0, 0xf7, 0xf8, 0xff][r.below(10) as usize];
        }
        5 => b.insert(
            0,
            [0xb8, 0xf8, 0xb9, 0xf9, 0x81, 0xff, 0xbf][r.below(7) as usize],
        ),
        _ => {}
    }
    b
}

fn same_rlp(b: &[u8]) {
    assert_eq!(
        new_rlp::is_canonical(b),
        rlp::is_canonical(b),
        "is_canonical {b:02x?}"
    );
    let (new, old) = (new_rlp::read(b), rlp::read(b));
    assert_eq!(new.is_some(), old.is_some(), "read {b:02x?}");
    if let (Some((n, nrest)), Some((o, orest))) = (new, old) {
        assert_eq!(
            (n.raw, n.payload, n.is_list, nrest),
            (o.raw, o.payload, o.is_list, orest),
            "read {b:02x?}"
        );
    }
    let (new, old) = (new_rlp::list(b), rlp::list(b));
    assert_eq!(new.is_some(), old.is_some(), "list {b:02x?}");
    if let (Some(n), Some(o)) = (new, old) {
        assert_eq!(n.len(), o.len(), "list {b:02x?}");
        for (n, o) in n.iter().zip(&o) {
            assert_eq!(
                (n.raw, n.payload, n.is_list),
                (o.raw, o.payload, o.is_list),
                "list {b:02x?}"
            );
        }
    }
    assert_eq!(new_rlp::string(b), rlp::string(b));
    assert_eq!(new_rlp::list_of(b), rlp::list_of(b));
}

#[test]
fn reading_and_writing_rlp_is_what_it_was() {
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    let mut canonical = 0;
    for n in 0..200_000 {
        let depth = [1, 2, 3, 6, 9, 11][(n % 6) as usize];
        let b = gen_item(&mut r, depth, n % 3 != 0);
        if rlp::is_canonical(&b) {
            canonical += 1;
        }
        same_rlp(&b);
        let d = damage(&mut r, b);
        same_rlp(&d);
        let n = r.below(12) as usize;
        let t = r.bytes(n);
        same_rlp(&t);
    }
    assert!(canonical > 10_000, "only {canonical} of the generated inputs were canonical: the generator does not reach the accepting side");
}

#[test]
fn every_short_input_reads_as_it_did() {
    // every byte string of up to two bytes, and the three-byte ones whose first byte is a header
    for a in 0..=255u8 {
        same_rlp(&[a]);
        for b in 0..=255u8 {
            same_rlp(&[a, b]);
            if a >= 0xb7 {
                for c in [0, 1, 0x7f, 0x80, 0xff] {
                    same_rlp(&[a, b, c]);
                }
            }
        }
    }
    same_rlp(&[]);
}

#[test]
fn the_transactions_root_is_what_it_was() {
    let mut r = Rng(0xD1B5_4A32_D192_ED03);
    for count in (0..=300usize).chain([511, 512, 513]) {
        for _ in 0..3 {
            let values: Vec<Vec<u8>> = (0..count)
                .map(|_| {
                    let n = [0, 1, 20, 31, 32, 33, 100, 200][r.below(8) as usize];
                    r.bytes(n)
                })
                .collect();
            let refs: Vec<&[u8]> = values.iter().map(|v| v.as_slice()).collect();
            assert_eq!(
                new_trie::ordered_root(&refs),
                trie::ordered_root(&refs),
                "{count} values"
            );
        }
    }
}

/// The word of a header item: a hash, or something else of its length.
fn word(r: &mut Rng, good: &[u8; 32]) -> Vec<u8> {
    match r.below(12) {
        0 => new_rlp::string(&r.bytes(31)),
        1 => new_rlp::string(&r.bytes(33)),
        2 => new_rlp::list_of(&new_rlp::string(good)),
        3 => new_rlp::string(&r.bytes(32)),
        _ => new_rlp::string(good),
    }
}

/// A number field: usually a good one, sometimes with a leading zero, too long, a list or empty.
fn number_field(r: &mut Rng) -> Vec<u8> {
    match r.below(12) {
        0 => new_rlp::string(&[0]),
        1 => new_rlp::string(&[0, 5]),
        2 => new_rlp::string(&r.bytes(9)),
        3 => new_rlp::list_of(&[]),
        4 => new_rlp::string(&[]),
        5 => new_rlp::string(&[0xff; 8]),
        _ => {
            let n = r.next() >> r.below(64);
            let be = n.to_be_bytes();
            new_rlp::string(&be[be.iter().position(|&x| x != 0).unwrap_or(8)..])
        }
    }
}

/// A transaction list and the root the header should carry for it: typed transactions as byte
/// strings, old-style ones as lists, now and then written badly.
fn transactions(r: &mut Rng) -> (Vec<u8>, [u8; 32]) {
    let count = [0usize, 1, 1, 2, 3, 5, 17][r.below(7) as usize];
    let mut values: Vec<Vec<u8>> = Vec::new();
    let mut items: Vec<u8> = Vec::new();
    for _ in 0..count {
        if r.below(3) == 0 {
            // old-style: a list of strings
            let mut fields = Vec::new();
            for _ in 0..r.below(10) {
                let len = r.below(40) as usize;
                let f = r.bytes(len);
                fields.extend(if r.below(10) == 0 {
                    [vec![0x81], f.clone()].concat()
                } else {
                    new_rlp::string(&f)
                });
            }
            let tx = new_rlp::list_of(&fields);
            items.extend(&tx);
            values.push(tx);
        } else {
            // typed: a byte string whose first byte is the type, below 0xc0 so that it is read as typed
            let n = 1 + r.below(150) as usize;
            let mut tx = r.bytes(n);
            tx[0] = r.below(0xc0) as u8;
            items.extend(new_rlp::string(&tx));
            values.push(tx);
        }
    }
    let refs: Vec<&[u8]> = values.iter().map(|v| v.as_slice()).collect();
    let root = trie::ordered_root(&refs);
    let mut txs = if count == 0 {
        vec![]
    } else {
        new_rlp::list_of(&items)
    };
    if r.below(8) == 0 {
        txs = damage(r, txs);
    }
    (
        txs,
        if r.below(10) == 0 {
            keccak(&root)
        } else {
            root
        },
    )
}

fn header_for(r: &mut Rng, tx_root: &[u8; 32]) -> Vec<u8> {
    let hash = |r: &mut Rng| -> [u8; 32] { r.bytes(32).try_into().unwrap() };
    let h = hash(r);
    let no_ommers = if r.below(10) == 0 {
        hash(r)
    } else {
        keccak(&[0xc0])
    };
    let no_withdrawals = if r.below(10) == 0 {
        hash(r)
    } else {
        keccak(&[0x80])
    };
    let mut items: Vec<Vec<u8>> = vec![
        word(r, &h),
        word(r, &no_ommers),
        new_rlp::string(&r.bytes(20)),
        word(r, &h),
        word(r, tx_root),
        word(r, &h),
        new_rlp::string(&r.bytes(256)),
        new_rlp::string(&[]),
        number_field(r),
        number_field(r),
        number_field(r),
        number_field(r),
        new_rlp::string(&r.bytes(8)),
        word(r, &h),
        new_rlp::string(&r.bytes(8)),
    ];
    // 15 to 18 items: the withdrawals root at 16 (index 15 is the base fee)
    match r.below(5) {
        0 => items.truncate(14),
        1 => {}
        2 => items.push(number_field(r)),
        3 => {
            items.push(number_field(r));
            items.push(word(r, &no_withdrawals));
        }
        _ => {
            items.push(number_field(r));
            items.push(word(r, &no_withdrawals));
            items.push(number_field(r));
        }
    }
    let mut header = new_rlp::list_of(&items.concat());
    if r.below(10) == 0 {
        header = damage(r, header);
    }
    header
}

#[test]
fn the_header_check_is_what_it_was() {
    let mut r = Rng(0xA076_1D64_78BD_642F);
    let (mut ok, mut refused) = (0, std::collections::BTreeMap::new());
    let check = |hash: &[u8; 32], header: &[u8], txs: &[u8]| {
        let (new, old) = (
            new_block::check(hash, header, txs),
            block::check(hash, header, txs),
        );
        assert_eq!(
            format!("{new:?}"),
            format!("{old:?}"),
            "header {header:02x?} transactions {txs:02x?}"
        );
        new
    };
    for _ in 0..40_000 {
        let (txs, root) = transactions(&mut r);
        let header = header_for(&mut r, &root);
        let mut hash = keccak(&header);
        if r.below(20) == 0 {
            hash[0] ^= 1;
        }
        match check(&hash, &header, &txs) {
            Ok(_) => ok += 1,
            Err(e) => *refused.entry(e).or_insert(0) += 1,
        }
    }
    // the real block, and the real block with each of its bytes changed
    let b = reth_block();
    assert!(check(&b.hash, &b.header, &b.txs).is_ok());
    for i in 0..b.header.len() {
        let mut header = b.header.clone();
        header[i] ^= 0x01;
        let _ = check(&keccak(&header), &header, &b.txs);
        header[i] = header[i].wrapping_add(0x7f);
        let _ = check(&keccak(&header), &header, &b.txs);
    }
    for i in 0..b.txs.len() {
        let mut txs = b.txs.clone();
        txs[i] ^= 0x01;
        let _ = check(&b.hash, &b.header, &txs);
    }
    assert!(ok > 300, "only {ok} of the generated blocks were accepted: the generator does not reach the accepting side");
    for why in [
        "the header does not hash to the proven block hash",
        "the header is malformed",
        "the block has ommers",
        "the block has withdrawals",
        "the transactions do not match the header's transactions root",
    ] {
        assert!(
            refused.get(why).copied().unwrap_or(0) > 100,
            "too few refusals for {why:?}: {refused:?}"
        );
    }
}
