// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Just enough RLP: read one item or one list, and write strings and lists.
//!
//! A block header and a transaction list must be written in canonical RLP: `is_canonical` reads an
//! item and writes it again, and accepts it only if the result is the same bytes.
//!
//! The code is the crate `zk-rlp` (`rlp/src/rlp.rs`), which `formal/` proves; this file gives its
//! items as slices of the input again.

/// One RLP item: its whole encoding, its payload, and whether it is a list.
pub struct Item<'a> {
    pub raw: &'a [u8],
    pub payload: &'a [u8],
    pub is_list: bool,
}

fn view(b: &[u8], item: zk_rlp::rlp::Item) -> Item<'_> {
    Item {
        raw: &b[item.start..item.end],
        payload: &b[item.head..item.end],
        is_list: item.is_list,
    }
}

/// Reads the item at the front of `b`; returns it and what follows it.
pub fn read(b: &[u8]) -> Option<(Item<'_>, &[u8])> {
    let item = zk_rlp::rlp::read(b)?;
    Some((view(b, item), &b[item.end..]))
}

/// The items of `b`, which must be exactly one list.
pub fn list(b: &[u8]) -> Option<Vec<Item<'_>>> {
    let items = zk_rlp::rlp::list(b)?;
    Some(items.into_iter().map(|item| view(b, item)).collect())
}

/// Whether `b` is exactly one item and is written in the one canonical way throughout: the shortest
/// form of every length, no leading zero in a length, and a single byte below 0x80 as itself.
/// Items are read again and written again, and the result must equal the input.
pub fn is_canonical(b: &[u8]) -> bool {
    zk_rlp::rlp::is_canonical(b)
}

/// The encoding of a byte string.
pub fn string(b: &[u8]) -> Vec<u8> {
    zk_rlp::rlp::string(b)
}

/// The encoding of a list whose items, already encoded, are `items` one after the other.
pub fn list_of(items: &[u8]) -> Vec<u8> {
    zk_rlp::rlp::list_of(items)
}
