// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The frame transaction's types (in `ostia-frames-proved`) and its RLP codec.

use crate::error::{Error, RlpError};
use crate::rlp::{self, Item};
#[cfg(test)]
use crate::u256::U256;
use crate::{FRAME_TX_TYPE, MAX_FRAMES};
use ostia_frames_proved::anchors::claim_len;
use ostia_frames_proved::preimage::{build, header, uint};

pub use ostia_frames_proved::types::{Address, Mode};

/// A frame, with its `data` borrowed from the bytes it was decoded from (or from the caller).
pub type Frame<'a> = ostia_frames_proved::types::Frame<&'a [u8]>;

/// A frame transaction, with its `data` and blob list borrowed.
pub type FrameTx<'a> = ostia_frames_proved::types::FrameTx<&'a [u8]>;

// ---- decode ----

/// Decodes `0x06 || rlp(payload)`. Strict canonical RLP. It does not apply the static rules and
/// not the profile.
pub fn decode<'a>(envelope: &'a [u8]) -> Result<FrameTx<'a>, Error> {
    if envelope.first() != Some(&FRAME_TX_TYPE) {
        return Err(Error::WrongType);
    }
    let (item, rest) = rlp::read_item(&envelope[1..]).map_err(Error::Rlp)?;
    if !rest.is_empty() {
        return Err(Error::Rlp(RlpError::TrailingBytes));
    }
    let Item::List(mut p) = item else {
        return Err(Error::Rlp(RlpError::WrongShape));
    };
    let p = &mut p;
    let chain_id = rlp::next_u256(p).map_err(Error::Rlp)?;
    let keys = rlp::next_list(p).map_err(Error::Rlp)?;
    let nonce_keys_len = count_keys(keys)?;
    let nonce = rlp::next_u64(p)
        .map_err(Error::Rlp)?
        .ok_or(Error::NonceTooHigh)?;
    let sender_s = rlp::next_str(p).map_err(Error::Rlp)?;
    let sender: Address = sender_s
        .try_into()
        .map_err(|_| Error::Rlp(RlpError::WrongShape))?;
    let mut frames_p = rlp::next_list(p).map_err(Error::Rlp)?;
    let mut fees_p = rlp::next_list(p).map_err(Error::Rlp)?;
    let blob_raw = rlp::next_list(p).map_err(Error::Rlp)?;
    rlp::expect_end(p).map_err(Error::Rlp)?;

    let mut tx = FrameTx::new(chain_id, nonce, sender);
    tx.nonce_keys_len = nonce_keys_len;
    while !frames_p.is_empty() {
        if tx.n_frames == MAX_FRAMES {
            return Err(Error::FrameCount);
        }
        let mut fp = rlp::next_list(&mut frames_p).map_err(Error::Rlp)?;
        tx.frames[tx.n_frames] = decode_frame(&mut fp)?;
        tx.n_frames += 1;
    }
    tx.max_fee = rlp::next_u256(&mut fees_p).map_err(Error::Rlp)?;
    tx.max_priority_fee_per_gas = rlp::next_u256(&mut fees_p).map_err(Error::Rlp)?;
    rlp::expect_end(fees_p).map_err(Error::Rlp)?;
    let mut b = blob_raw;
    while !b.is_empty() {
        rlp::next_str(&mut b).map_err(Error::Rlp)?;
        tx.blob_count += 1;
    }
    tx.blob_raw = blob_raw;
    Ok(tx)
}

fn count_keys(mut keys: &[u8]) -> Result<u32, Error> {
    let mut n = 0u32;
    while !keys.is_empty() {
        let k = rlp::next_str(&mut keys).map_err(Error::Rlp)?;
        rlp::canonical_int(k).map_err(Error::Rlp)?;
        n = n.saturating_add(1);
    }
    Ok(n)
}

fn decode_frame<'a>(fp: &mut &'a [u8]) -> Result<Frame<'a>, Error> {
    let mode = rlp::next_u64(fp)
        .map_err(Error::Rlp)?
        .and_then(Mode::from_u64)
        .ok_or(Error::InvalidMode)?;
    let flags = rlp::next_u64(fp).map_err(Error::Rlp)?;
    let flags = match flags {
        Some(f) if f <= 7 => f as u8,
        _ => return Err(Error::InvalidFlags),
    };
    let t = rlp::next_str(fp).map_err(Error::Rlp)?;
    let target = match t.len() {
        0 => None,
        20 => {
            let mut a = [0u8; 20];
            a.copy_from_slice(t);
            Some(a)
        }
        _ => return Err(Error::Rlp(RlpError::WrongShape)),
    };
    let mut lim = rlp::next_list(fp).map_err(Error::Rlp)?;
    let exec_limit = rlp::next_u64(&mut lim)
        .map_err(Error::Rlp)?
        .ok_or(Error::TotalFrameGasOverflow)?;
    let state_limit = rlp::next_u64(&mut lim)
        .map_err(Error::Rlp)?
        .ok_or(Error::TotalFrameGasOverflow)?;
    rlp::expect_end(lim).map_err(Error::Rlp)?;
    let value = rlp::next_u256(fp).map_err(Error::Rlp)?;
    let data = rlp::next_str(fp).map_err(Error::Rlp)?;
    rlp::expect_end(fp).map_err(Error::Rlp)?;
    Ok(Frame {
        mode,
        flags,
        target,
        exec_limit,
        state_limit,
        value,
        data,
    })
}

// ---- encode ----

pub(crate) fn header_len(payload_len: usize) -> usize {
    header(true, payload_len as u64).n
}

pub(crate) fn uint_len(v: u64) -> usize {
    uint(v).n
}

/// The claim and the proof of a proof frame's `data`.
pub(crate) fn split_proof(data: &[u8]) -> (&[u8], &[u8]) {
    data.split_at(claim_len(data.len()))
}

/// The length of the encoding; 0 for a transaction that cannot be encoded (a non-empty
/// `nonce_keys` is not kept, so it has no encoding).
pub fn encoded_len(tx: &FrameTx<'_>) -> usize {
    match build(tx, false) {
        Ok(p) => p.pieces[..p.count]
            .iter()
            .map(|q| q.head.n + q.data.len())
            .sum(),
        Err(_) => 0,
    }
}

/// The encoding into `out`; the caller sizes `out`. Returns the bytes written.
pub fn encode(tx: &FrameTx<'_>, out: &mut [u8]) -> Result<usize, Error> {
    let p = build(tx, false)?;
    let total: usize = p.pieces[..p.count]
        .iter()
        .map(|q| q.head.n + q.data.len())
        .sum();
    if out.len() < total {
        return Err(Error::BufferTooSmall);
    }
    let mut at = 0;
    for q in &p.pieces[..p.count] {
        out[at..at + q.head.n].copy_from_slice(&q.head.b[..q.head.n]);
        at += q.head.n;
        out[at..at + q.data.len()].copy_from_slice(q.data);
        at += q.data.len();
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_lengths() {
        assert_eq!(header_len(0), 1);
        assert_eq!(header_len(55), 1);
        assert_eq!(header_len(56), 2);
        assert_eq!(header_len(255), 2);
        assert_eq!(header_len(256), 3);
        assert_eq!(header_len(65_535), 3);
        assert_eq!(header_len(65_536), 4);
    }

    #[test]
    fn integers_are_minimal() {
        assert_eq!(uint_len(0), 1);
        assert_eq!(uint_len(0x7f), 1);
        assert_eq!(uint_len(0x80), 2);
        assert_eq!(uint_len(0x0100), 3);
        assert_eq!(ostia_frames_proved::preimage::u256(&U256::MAX).n, 33);
    }
}
