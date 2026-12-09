// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The root of an Ethereum "ordered" trie: the one the transactions root is. The key of item `i` is
//! the RLP of `i`; the value is the item's bytes.
//!
//! The code is the crate `zk-rlp` (`rlp/src/trie.rs`), which `formal/` proves; this file hands it the
//! values as one buffer and their places in it.

use crate::Sha3;
use zk_rlp::rlp::Span;

/// The root of the trie of `values`, in order.
pub fn ordered_root(values: &[&[u8]]) -> [u8; 32] {
    let mut data = Vec::new();
    let mut spans = Vec::new();
    for v in values {
        spans.push(Span {
            start: data.len(),
            end: data.len() + v.len(),
        });
        data.extend_from_slice(v);
    }
    zk_rlp::trie::ordered_root::<Sha3>(&data, &spans)
}
