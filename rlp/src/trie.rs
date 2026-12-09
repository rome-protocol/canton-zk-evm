// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The root of an Ethereum "ordered" trie: the one the transactions root is. The key of item `i` is
//! the RLP of `i`; the value is the item's bytes.

use crate::rlp::{be_bytes, list_of, string, Span};
use crate::Keccak;
use alloc::vec::Vec;

/// The root of the trie of the values `data[spans[0]]`, `data[spans[1]]`, ... in order.
pub fn ordered_root<K: Keccak>(data: &[u8], spans: &Vec<Span>) -> [u8; 32] {
    if spans.is_empty() {
        return K::keccak(&[0x80]);
    }
    let mut keys: Vec<Vec<u8>> = Vec::new();
    let mut all: Vec<usize> = Vec::new();
    let mut i = 0;
    while i < spans.len() {
        keys.push(nibbles(&string(&be_bytes(i as u64))));
        all.push(i);
        i += 1;
    }
    K::keccak(&node::<K>(&keys, data, spans, &all, 0))
}

fn nibbles(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        out.push(bytes[i] / 16);
        out.push(bytes[i] % 16);
        i += 1;
    }
    out
}

/// The hex-prefix form of a path.
fn hex_prefix(path: &[u8], leaf: bool) -> Vec<u8> {
    let flag: u8 = if leaf { 2 } else { 0 };
    let mut out = Vec::new();
    let mut i = 0;
    if path.len() % 2 == 1 {
        out.push((flag + 1) * 16 + path[0]);
        i = 1;
    } else {
        out.push(flag * 16);
    }
    while i + 1 < path.len() {
        out.push(path[i] * 16 + path[i + 1]);
        i += 2;
    }
    out
}

/// How a node is referred to by its parent: itself if it is short, its hash otherwise.
fn reference<K: Keccak>(encoded: Vec<u8>) -> Vec<u8> {
    if encoded.len() < 32 {
        encoded
    } else {
        string(&K::keccak(&encoded))
    }
}

/// The nibble `d` of the key of item `i`.
fn nibble_of(keys: &Vec<Vec<u8>>, i: usize, d: usize) -> u8 {
    keys[i][d]
}

/// The encoding of the node for the items `idxs`, whose keys all agree on the first `depth` nibbles.
/// The keys are the RLP of distinct numbers, so none is the start of another.
fn node<K: Keccak>(
    keys: &Vec<Vec<u8>>,
    data: &[u8],
    spans: &Vec<Span>,
    idxs: &Vec<usize>,
    depth: usize,
) -> Vec<u8> {
    if idxs.len() == 1 {
        let i = idxs[0];
        let mut leaf = string(&hex_prefix(&keys[i][depth..], true));
        leaf.extend_from_slice(&string(&data[spans[i].start..spans[i].end]));
        return list_of(&leaf);
    }
    let mut shared = 0;
    let mut agree = true;
    while agree && depth + shared < keys[idxs[0]].len() {
        let want = nibble_of(keys, idxs[0], depth + shared);
        let mut j = 0;
        while agree && j < idxs.len() {
            if nibble_of(keys, idxs[j], depth + shared) != want {
                agree = false;
            }
            j += 1;
        }
        if agree {
            shared += 1;
        }
    }
    if shared > 0 {
        let child = reference::<K>(node::<K>(keys, data, spans, idxs, depth + shared));
        let mut ext = string(&hex_prefix(&keys[idxs[0]][depth..depth + shared], false));
        ext.extend_from_slice(&child);
        return list_of(&ext);
    }
    let mut slots = branch_slots::<K>(keys, data, spans, idxs, depth, 0, Vec::new());
    slots.push(0x80);
    list_of(&slots)
}

/// The items of `idxs` whose key has the nibble `nibble` at `depth`.
fn group_of(keys: &Vec<Vec<u8>>, idxs: &Vec<usize>, depth: usize, nibble: u8) -> Vec<usize> {
    let mut group = Vec::new();
    let mut j = 0;
    while j < idxs.len() {
        if nibble_of(keys, idxs[j], depth) == nibble {
            group.push(idxs[j]);
        }
        j += 1;
    }
    group
}

/// The slots of a branch node from the slot `nibble` on, after `slots` (one slot for each nibble
/// below it): the reference to the node of the items with that nibble, or an empty slot.
fn branch_slots<K: Keccak>(
    keys: &Vec<Vec<u8>>,
    data: &[u8],
    spans: &Vec<Span>,
    idxs: &Vec<usize>,
    depth: usize,
    nibble: u8,
    slots: Vec<u8>,
) -> Vec<u8> {
    if nibble >= 16 {
        return slots;
    }
    let group = group_of(keys, idxs, depth, nibble);
    let mut slots = slots;
    if group.is_empty() {
        slots.push(0x80);
    } else {
        slots.extend_from_slice(&reference::<K>(node::<K>(
            keys,
            data,
            spans,
            &group,
            depth + 1,
        )));
    }
    branch_slots::<K>(keys, data, spans, idxs, depth, nibble + 1, slots)
}
