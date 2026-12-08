// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Just enough RLP: read one item or one list, and write strings and lists.
//!
//! An item is not a slice but its places in the buffer it was read from (`Item`), so that no loop
//! here holds a borrow from one turn to the next. A block header and a transaction list must be
//! written in canonical RLP: `is_canonical` reads an item and writes it again, and accepts it only
//! if the result is the same bytes.

use alloc::vec::Vec;

/// One RLP item read from the buffer `b`: its whole encoding is `b[start..end]`, its payload
/// `b[head..end]` (for a byte below 0x80, which is its own encoding, `head == start`), and `is_list`
/// says whether it is a list.
#[derive(Clone, Copy)]
pub struct Item {
    pub is_list: bool,
    pub start: usize,
    pub head: usize,
    pub end: usize,
}

/// A stretch `data[start..end]` of a buffer.
#[derive(Clone, Copy)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

/// How many lists may sit inside one another before `is_canonical` gives up. The header and an
/// old-style transaction are each one list of strings, so real input is one list deep; the limit
/// only bounds the recursion, so that the check cannot be used to exhaust the stack.
pub const MAX_DEPTH: usize = 8;

/// Whether the two byte strings are equal.
pub fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    let mut equal = true;
    while equal && i < a.len() {
        if a[i] != b[i] {
            equal = false;
        }
        i += 1;
    }
    equal
}

/// The big-endian bytes of `n`, without a leading zero (none for 0).
pub fn be_bytes(n: u64) -> Vec<u8> {
    let mut out = Vec::new();
    // the place value of byte `k` of eight, from 2^56 down to 1
    let mut place: u64 = 72_057_594_037_927_936;
    let mut k: u32 = 0;
    while k < 8 {
        let byte = ((n / place) % 256) as u8;
        if !out.is_empty() || byte != 0 {
            out.push(byte);
        }
        place /= 256;
        k += 1;
    }
    out
}

/// The kind of the item at `b[p]`, the length of its header and the length its header declares for
/// its payload; `None` when nothing is left before `limit` (at most `b.len()`) or a header is cut
/// short. A length is read in whatever form it is written (a long form for a short length, a
/// leading zero): `is_canonical` refuses those.
fn header_at(b: &[u8], p: usize, limit: usize) -> Option<(bool, usize, u64)> {
    if p >= limit {
        return None;
    }
    let first = b[p];
    if first < 0x80 {
        Some((false, 0, 1))
    } else if first <= 0xb7 {
        Some((false, 1, (first - 0x80) as u64))
    } else if first <= 0xbf || first >= 0xf8 {
        let long = if first <= 0xbf { 0xb7 } else { 0xf7 };
        let size = (first - long) as usize;
        if size > 8 || limit - p < 1 + size {
            return None;
        }
        let mut len: u64 = 0;
        let mut i = 1;
        while i <= size {
            len = len * 256 + (b[p + i] as u64);
            i += 1;
        }
        Some((first > 0xbf, 1 + size, len))
    } else {
        Some((true, 1, (first - 0xc0) as u64))
    }
}

/// Reads the item at `b[p]`, which must end by `limit` (at most `b.len()`).
pub fn read_at(b: &[u8], p: usize, limit: usize) -> Option<Item> {
    match header_at(b, p, limit) {
        None => None,
        Some((is_list, head, len)) => {
            // a length that the rest of the input cannot hold (and one the address space cannot) is no item
            if len > (limit - p - head) as u64 {
                None
            } else {
                let len = len as usize;
                Some(Item {
                    is_list,
                    start: p,
                    head: p + head,
                    end: p + head + len,
                })
            }
        }
    }
}

/// Reads the item at the front of `b`.
pub fn read(b: &[u8]) -> Option<Item> {
    read_at(b, 0, b.len())
}

/// The items of `b`, which must be exactly one list.
pub fn list(b: &[u8]) -> Option<Vec<Item>> {
    match read(b) {
        None => None,
        Some(outer) => {
            if !outer.is_list || outer.end != b.len() {
                return None;
            }
            let mut items = Vec::new();
            let mut p = outer.head;
            let mut ok = true;
            while ok && p < outer.end {
                match read_at(b, p, outer.end) {
                    None => {
                        ok = false;
                    }
                    Some(item) => {
                        items.push(item);
                        p = item.end;
                    }
                }
            }
            if ok {
                Some(items)
            } else {
                None
            }
        }
    }
}

/// Whether `item`, read from `b`, is written in the one canonical way throughout. A list nested
/// more than `depth` deep is refused.
fn canonical_item(b: &[u8], item: Item, depth: usize) -> bool {
    if !item.is_list {
        return same(&string(&b[item.head..item.end]), &b[item.start..item.end]);
    }
    let mut ok = true;
    let mut p = item.head;
    while ok && p < item.end {
        match read_at(b, p, item.end) {
            None => {
                ok = false;
            }
            Some(child) => {
                if depth == 0 || !canonical_item(b, child, depth - 1) {
                    ok = false;
                }
                p = child.end;
            }
        }
    }
    ok && same(&list_of(&b[item.head..item.end]), &b[item.start..item.end])
}

/// Whether `b` is exactly one item and is written in the one canonical way throughout: the shortest
/// form of every length, no leading zero in a length, and a single byte below 0x80 as itself.
/// Items are read again and written again, and the result must equal the input.
pub fn is_canonical(b: &[u8]) -> bool {
    match read(b) {
        None => false,
        Some(item) => item.end == b.len() && canonical_item(b, item, MAX_DEPTH),
    }
}

fn with_length(short: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    if payload.len() < 56 {
        out.push(short + payload.len() as u8);
    } else {
        let size = be_bytes(payload.len() as u64);
        out.push(short + 55 + size.len() as u8);
        out.extend_from_slice(&size);
    }
    out.extend_from_slice(payload);
    out
}

/// The encoding of a byte string.
pub fn string(b: &[u8]) -> Vec<u8> {
    if b.len() == 1 && b[0] < 0x80 {
        let mut out = Vec::new();
        out.push(b[0]);
        out
    } else {
        with_length(0x80, b)
    }
}

/// The encoding of a list whose items, already encoded, are `items` one after the other.
pub fn list_of(items: &[u8]) -> Vec<u8> {
    with_length(0xc0, items)
}
