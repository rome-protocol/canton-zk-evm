// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The block half of `verify`: a header and a transaction list against the hash a proof commits to.
//!
//! The check is the crate `zk-rlp` (`rlp/src/header.rs`), which `formal/` proves, with Keccak-256
//! from `sha3`; this file gives its refusals their texts.

use crate::Sha3;
use zk_rlp::header::Refused;

/// What `verify` reads from a checked header.
#[derive(Debug)]
pub struct Block {
    pub parent: [u8; 32],
    pub number: u64,
    pub state_root: [u8; 32],
    pub timestamp: u64,
    pub gas_limit: u64,
    pub gas_used: u64,
    pub tx_count: usize,
}

/// Checks that `header` hashes to `hash`, has no ommers and no withdrawals, and that `txs` is the
/// block's transaction list (the list as it sits in the block's own encoding, or nothing for no
/// transactions) whose root is the header's. The header and the transaction list must both be
/// written in canonical RLP; otherwise they are refused.
pub fn check(hash: &[u8; 32], header: &[u8], txs: &[u8]) -> Result<Block, &'static str> {
    match zk_rlp::header::check::<Sha3>(hash, header, txs) {
        Ok(b) => Ok(Block {
            parent: b.parent,
            number: b.number,
            state_root: b.state_root,
            timestamp: b.timestamp,
            gas_limit: b.gas_limit,
            gas_used: b.gas_used,
            tx_count: b.tx_count,
        }),
        Err(Refused::NotTheHash) => Err("the header does not hash to the proven block hash"),
        Err(Refused::Malformed) => Err("the header is malformed"),
        Err(Refused::Ommers) => Err("the block has ommers"),
        Err(Refused::Withdrawals) => Err("the block has withdrawals"),
        Err(Refused::Transactions) => {
            Err("the transactions do not match the header's transactions root")
        }
    }
}
