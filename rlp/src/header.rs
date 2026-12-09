// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The block half of `verify`: a header and a transaction list against the hash a proof commits to.

use crate::rlp::{self, Item, Span};
use crate::trie::ordered_root;
use crate::Keccak;
use alloc::vec::Vec;

/// What `verify` reads from a checked header.
pub struct Block {
    pub parent: [u8; 32],
    pub number: u64,
    pub state_root: [u8; 32],
    pub timestamp: u64,
    pub gas_limit: u64,
    pub gas_used: u64,
    pub tx_count: usize,
}

/// Why a header and its transactions are refused.
pub enum Refused {
    /// The header does not hash to the proven block hash.
    NotTheHash,
    /// The header is not a canonical list of at least 15 items of the shapes a header has.
    Malformed,
    /// The block has ommers.
    Ommers,
    /// The block has withdrawals.
    Withdrawals,
    /// The transactions are not the header's transactions, or are not written in canonical RLP.
    Transactions,
}

/// The 32 bytes of a string item of `b`.
fn word(b: &[u8], item: Item) -> Option<[u8; 32]> {
    if item.is_list {
        return None;
    }
    match <[u8; 32]>::try_from(&b[item.head..item.end]) {
        Ok(a) => Some(a),
        Err(_) => None,
    }
}

/// The number a string item of `b` holds, big-endian: at most 8 bytes, none of them a leading zero.
fn number(b: &[u8], item: Item) -> Option<u64> {
    if item.is_list || item.end - item.head > 8 || (item.end > item.head && b[item.head] == 0) {
        return None;
    }
    let mut n: u64 = 0;
    let mut i = item.head;
    while i < item.end {
        n = n * 256 + (b[i] as u64);
        i += 1;
    }
    Some(n)
}

fn word_or(b: &[u8], item: Item) -> Result<[u8; 32], Refused> {
    match word(b, item) {
        Some(w) => Ok(w),
        None => Err(Refused::Malformed),
    }
}

fn number_or(b: &[u8], item: Item) -> Result<u64, Refused> {
    match number(b, item) {
        Some(n) => Ok(n),
        None => Err(Refused::Malformed),
    }
}

/// Checks that `hdr` (the header) hashes to `hash`, has no ommers and no withdrawals, and that `txs` is the
/// block's transaction list (the list as it sits in the block's own encoding, or nothing for no
/// transactions) whose root is the header's. The header and the transaction list must both be
/// written in canonical RLP; otherwise they are refused.
pub fn check<K: Keccak>(hash: &[u8; 32], hdr: &[u8], txs: &[u8]) -> Result<Block, Refused> {
    if !rlp::same(&K::keccak(hdr), hash) {
        return Err(Refused::NotTheHash);
    }
    // The header must be written in the one canonical way: read again and written again, it has
    // to come out as the same bytes.
    if !rlp::is_canonical(hdr) {
        return Err(Refused::Malformed);
    }
    let items = match rlp::list(hdr) {
        None => return Err(Refused::Malformed),
        Some(items) => items,
    };
    if items.len() < 15 {
        return Err(Refused::Malformed);
    }
    // parent, ommers, coinbase, state root, transactions root, receipts root, bloom, difficulty,
    // number, gas limit, gas used, timestamp, ... and from Shanghai on, the withdrawals root at 16
    let ommers = word_or(hdr, items[1])?;
    let tx_root = word_or(hdr, items[4])?;
    if !rlp::same(&ommers, &K::keccak(&[0xc0])) {
        return Err(Refused::Ommers);
    }
    if items.len() > 16 {
        let withdrawals = word_or(hdr, items[16])?;
        if !rlp::same(&withdrawals, &K::keccak(&[0x80])) {
            return Err(Refused::Withdrawals);
        }
    }
    let parent = word_or(hdr, items[0])?;
    let state_root = word_or(hdr, items[3])?;
    let number = number_or(hdr, items[8])?;
    let gas_limit = number_or(hdr, items[9])?;
    let gas_used = number_or(hdr, items[10])?;
    let timestamp = number_or(hdr, items[11])?;
    // The input is empty for a block with no transactions, and otherwise the list as it sits in the
    // block's own encoding. The list is read again and written again in the one canonical way,
    // and must come out as the same bytes; so there is one input for each block, not several.
    let list: Vec<Item> = if txs.is_empty() {
        Vec::new()
    } else {
        match rlp::list(txs) {
            None => return Err(Refused::Transactions),
            Some(l) => l,
        }
    };
    if !txs.is_empty() && list.is_empty() {
        return Err(Refused::Transactions);
    }
    // A typed transaction sits in the list as a byte string holding its encoding; an old-style one
    // as a list. The trie holds the string's contents and the list's own encoding. An old-style one
    // (a list, so its encoding starts at 0xc0 or above) must itself be canonical.
    let mut values: Vec<Span> = Vec::new();
    let mut again: Vec<u8> = Vec::new();
    let mut ok = true;
    let mut i = 0;
    while i < list.len() {
        let t = list[i];
        let value = if t.is_list {
            Span {
                start: t.start,
                end: t.end,
            }
        } else {
            Span {
                start: t.head,
                end: t.end,
            }
        };
        values.push(value);
        if value.end > value.start && txs[value.start] >= 0xc0 {
            if rlp::is_canonical(&txs[value.start..value.end]) {
                again.extend_from_slice(&txs[value.start..value.end]);
            } else {
                ok = false;
            }
        } else {
            again.extend_from_slice(&rlp::string(&txs[value.start..value.end]));
        }
        i += 1;
    }
    if !ok {
        return Err(Refused::Transactions);
    }
    if !txs.is_empty() && !rlp::same(&rlp::list_of(&again), txs) {
        return Err(Refused::Transactions);
    }
    if !rlp::same(&ordered_root::<K>(txs, &values), &tx_root) {
        return Err(Refused::Transactions);
    }
    Ok(Block {
        parent,
        number,
        state_root,
        timestamp,
        gas_limit,
        gas_used,
        tx_count: values.len(),
    })
}
