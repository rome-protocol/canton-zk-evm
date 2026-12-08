// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The frame transaction's types and its RLP codec.

use crate::error::{Error, RlpError};
use crate::rlp::{self, Item};
use crate::u256::{Word, U256};
use crate::{Keccak, FRAME_TX_TYPE, MAX_FRAMES, MAX_PARTS};

pub type Address = [u8; 20];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Mode {
    Default = 0,
    Verify = 1,
    Sender = 2,
    Proof = 3,
}

impl Mode {
    fn from_u64(v: u64) -> Option<Mode> {
        match v {
            0 => Some(Mode::Default),
            1 => Some(Mode::Verify),
            2 => Some(Mode::Sender),
            3 => Some(Mode::Proof),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    pub mode: Mode,
    /// Bits 0-1 the approval scope, bit 2 the atomic batch.
    pub flags: u8,
    /// `None` is the empty string: the sender.
    pub target: Option<Address>,
    pub exec_limit: u64,
    pub state_limit: u64,
    pub value: U256,
    pub data: &'a [u8],
}

impl Frame<'static> {
    pub const EMPTY: Frame<'static> = Frame {
        mode: Mode::Default,
        flags: 0,
        target: None,
        exec_limit: 0,
        state_limit: 0,
        value: U256::ZERO,
        data: &[],
    };
}

pub struct FrameTx<'a> {
    pub chain_id: U256,
    /// The number of items in `nonce_keys`; the static rules require 0. The items are not kept.
    pub nonce_keys_len: u32,
    pub nonce: u64,
    pub sender: Address,
    pub n_frames: usize,
    pub frames: [Frame<'a>; MAX_FRAMES],
    pub max_fee: U256,
    pub max_priority_fee_per_gas: U256,
    pub blob_count: usize,
    /// The blob list's payload as received, fed to the hashes unchanged.
    pub blob_raw: &'a [u8],
}

impl<'a> FrameTx<'a> {
    /// A transaction with no frames, for callers that fill the fields in.
    pub fn new(chain_id: U256, nonce: u64, sender: Address) -> FrameTx<'a> {
        FrameTx {
            chain_id,
            nonce_keys_len: 0,
            nonce,
            sender,
            n_frames: 0,
            frames: [Frame::EMPTY; MAX_FRAMES],
            max_fee: U256::ZERO,
            max_priority_fee_per_gas: U256::ZERO,
            blob_count: 0,
            blob_raw: &[],
        }
    }

    pub fn frames(&self) -> &[Frame<'a>] {
        &self.frames[..self.n_frames.min(MAX_FRAMES)]
    }

    /// The frame's target, or the sender when it is `None`, in every mode.
    pub fn resolved_target(&self, i: usize) -> Address {
        match self.frames.get(i).and_then(|f| f.target) {
            Some(t) => t,
            None => self.sender,
        }
    }
}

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

// ---- encode: the pieces of an encoding, never one buffer ----

const SCRATCH: usize = MAX_FRAMES * 128 + 256;

#[derive(Clone, Copy)]
enum Seg<'a> {
    Scratch(usize, usize),
    Data(&'a [u8]),
}

/// An encoding as pieces: small headers made in a scratch array, and slices of the transaction's
/// own bytes. The hash is fed the pieces, so the core never builds a preimage in one buffer.
pub(crate) struct Parts<'a> {
    scratch: [u8; SCRATCH],
    used: usize,
    run_start: usize,
    segs: [Seg<'a>; MAX_PARTS],
    n: usize,
}

impl<'a> Parts<'a> {
    pub(crate) fn new() -> Parts<'a> {
        Parts {
            scratch: [0; SCRATCH],
            used: 0,
            run_start: 0,
            segs: [Seg::Data(&[]); MAX_PARTS],
            n: 0,
        }
    }

    fn push(&mut self, s: Seg<'a>) -> Result<(), Error> {
        if self.n == MAX_PARTS {
            return Err(Error::BufferTooSmall);
        }
        self.segs[self.n] = s;
        self.n += 1;
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Error> {
        if self.used > self.run_start {
            let s = Seg::Scratch(self.run_start, self.used);
            self.run_start = self.used;
            self.push(s)?;
        }
        Ok(())
    }

    fn put(&mut self, b: &[u8]) -> Result<(), Error> {
        if self.used + b.len() > SCRATCH {
            return Err(Error::BufferTooSmall);
        }
        self.scratch[self.used..self.used + b.len()].copy_from_slice(b);
        self.used += b.len();
        Ok(())
    }

    pub(crate) fn put_data(&mut self, d: &'a [u8]) -> Result<(), Error> {
        if d.is_empty() {
            return Ok(());
        }
        self.flush()?;
        self.push(Seg::Data(d))
    }

    fn put_header(&mut self, base: u8, payload_len: usize) -> Result<(), Error> {
        if payload_len < 56 {
            self.put(&[base + payload_len as u8])
        } else {
            let be = (payload_len as u64).to_be_bytes();
            let skip = be.iter().take_while(|b| **b == 0).count();
            self.put(&[base + 55 + (8 - skip) as u8])?;
            self.put(&be[skip..])
        }
    }

    pub(crate) fn put_list_header(&mut self, payload_len: usize) -> Result<(), Error> {
        self.put_header(0xc0, payload_len)
    }

    /// A short byte string (an integer's bytes, an address): at most 55 bytes.
    fn put_small(&mut self, b: &[u8]) -> Result<(), Error> {
        if b.len() != 1 || b[0] >= 0x80 {
            self.put(&[0x80 + b.len() as u8])?;
        }
        self.put(b)
    }

    fn put_uint(&mut self, v: u64) -> Result<(), Error> {
        let be = v.to_be_bytes();
        let skip = be.iter().take_while(|b| **b == 0).count();
        self.put_small(&be[skip..])
    }

    fn put_u256(&mut self, v: &U256) -> Result<(), Error> {
        let be = v.to_be_bytes();
        let skip = be.iter().take_while(|b| **b == 0).count();
        self.put_small(&be[skip..])
    }

    /// A byte string of any length; its bytes go in as a slice of the caller's data.
    pub(crate) fn put_bytes(&mut self, d: &'a [u8]) -> Result<(), Error> {
        if d.len() == 1 && d[0] < 0x80 {
            return self.put(d);
        }
        self.put_header(0x80, d.len())?;
        self.put_data(d)
    }

    pub(crate) fn finish(&mut self) -> Result<(), Error> {
        self.flush()
    }

    pub(crate) fn len(&self) -> usize {
        let mut t = 0;
        for s in &self.segs[..self.n] {
            t += match s {
                Seg::Scratch(a, b) => b - a,
                Seg::Data(d) => d.len(),
            };
        }
        t
    }

    pub(crate) fn copy_to(&self, out: &mut [u8]) -> Result<usize, Error> {
        let total = self.len();
        if out.len() < total {
            return Err(Error::BufferTooSmall);
        }
        let mut at = 0;
        for s in &self.segs[..self.n] {
            let b: &[u8] = match s {
                Seg::Scratch(a, z) => &self.scratch[*a..*z],
                Seg::Data(d) => d,
            };
            out[at..at + b.len()].copy_from_slice(b);
            at += b.len();
        }
        Ok(total)
    }

    pub(crate) fn hash(&self, keccak: Keccak) -> Word {
        let mut arr: [&[u8]; MAX_PARTS] = [&[]; MAX_PARTS];
        for (slot, s) in arr.iter_mut().zip(&self.segs[..self.n]) {
            *slot = match s {
                Seg::Scratch(a, z) => &self.scratch[*a..*z],
                Seg::Data(d) => d,
            };
        }
        keccak(&arr[..self.n])
    }
}

pub(crate) fn header_len(payload_len: usize) -> usize {
    if payload_len < 56 {
        1
    } else {
        1 + (8 - (payload_len as u64).leading_zeros() as usize / 8)
    }
}

fn small_len(b: &[u8]) -> usize {
    if b.len() == 1 && b[0] < 0x80 {
        1
    } else {
        1 + b.len()
    }
}

pub(crate) fn uint_len(v: u64) -> usize {
    let be = v.to_be_bytes();
    let skip = be.iter().take_while(|b| **b == 0).count();
    small_len(&be[skip..])
}

fn u256_len(v: &U256) -> usize {
    let be = v.to_be_bytes();
    let skip = be.iter().take_while(|b| **b == 0).count();
    small_len(&be[skip..])
}

fn bytes_len(d: &[u8]) -> usize {
    if d.len() == 1 && d[0] < 0x80 {
        1
    } else {
        header_len(d.len()) + d.len()
    }
}

/// The claim and the proof of a proof frame's `data`.
pub(crate) fn split_proof(data: &[u8]) -> (&[u8], &[u8]) {
    let at = data.len().min(64);
    data.split_at(at)
}

fn frame_payload_len(f: &Frame<'_>, elide: bool) -> usize {
    let limits = uint_len(f.exec_limit) + uint_len(f.state_limit);
    let data = if elide && f.mode == Mode::Proof {
        let (claim, proof) = split_proof(f.data);
        let p = bytes_len(claim) + uint_len(proof.len() as u64);
        header_len(p) + p
    } else {
        bytes_len(f.data)
    };
    uint_len(f.mode as u64)
        + uint_len(f.flags as u64)
        + if f.target.is_some() { 21 } else { 1 }
        + 1
        + limits
        + u256_len(&f.value)
        + data
}

/// Builds the payload's encoding as pieces: `0x06 || rlp(payload)`. With `elide`, each proof
/// frame's `data` is replaced by `[claim, len(proof)]` (the signature hash's form).
pub(crate) fn build<'a>(tx: &FrameTx<'a>, elide: bool) -> Result<Parts<'a>, Error> {
    if tx.nonce_keys_len != 0 {
        return Err(Error::NonceKeysNotEmpty);
    }
    if tx.n_frames > MAX_FRAMES {
        return Err(Error::FrameCount);
    }
    let frames = tx.frames();
    let mut frames_payload = 0;
    for f in frames {
        let p = frame_payload_len(f, elide);
        frames_payload += header_len(p) + p;
    }
    let fees_payload = u256_len(&tx.max_fee) + u256_len(&tx.max_priority_fee_per_gas);
    let payload = u256_len(&tx.chain_id)
        + 1
        + uint_len(tx.nonce)
        + 21
        + header_len(frames_payload)
        + frames_payload
        + header_len(fees_payload)
        + fees_payload
        + header_len(tx.blob_raw.len())
        + tx.blob_raw.len();

    let mut o = Parts::new();
    o.put(&[FRAME_TX_TYPE])?;
    o.put_list_header(payload)?;
    o.put_u256(&tx.chain_id)?;
    o.put(&[0xc0])?;
    o.put_uint(tx.nonce)?;
    o.put(&[0x94])?;
    o.put(&tx.sender)?;
    o.put_list_header(frames_payload)?;
    for f in frames {
        o.put_list_header(frame_payload_len(f, elide))?;
        o.put_uint(f.mode as u64)?;
        o.put_uint(f.flags as u64)?;
        match &f.target {
            Some(t) => {
                o.put(&[0x94])?;
                o.put(t)?;
            }
            None => o.put(&[0x80])?,
        }
        o.put_list_header(uint_len(f.exec_limit) + uint_len(f.state_limit))?;
        o.put_uint(f.exec_limit)?;
        o.put_uint(f.state_limit)?;
        o.put_u256(&f.value)?;
        if elide && f.mode == Mode::Proof {
            let (claim, proof) = split_proof(f.data);
            let p = bytes_len(claim) + uint_len(proof.len() as u64);
            o.put_list_header(p)?;
            o.put_bytes(claim)?;
            o.put_uint(proof.len() as u64)?;
        } else {
            o.put_bytes(f.data)?;
        }
    }
    o.put_list_header(fees_payload)?;
    o.put_u256(&tx.max_fee)?;
    o.put_u256(&tx.max_priority_fee_per_gas)?;
    o.put_list_header(tx.blob_raw.len())?;
    o.put_data(tx.blob_raw)?;
    o.finish()?;
    Ok(o)
}

/// The length of the encoding; 0 for a transaction that cannot be encoded (a non-empty
/// `nonce_keys` is not kept, so it has no encoding).
pub fn encoded_len(tx: &FrameTx<'_>) -> usize {
    build(tx, false).map(|p| p.len()).unwrap_or(0)
}

/// The encoding into `out`; the caller sizes `out`. Returns the bytes written.
pub fn encode(tx: &FrameTx<'_>, out: &mut [u8]) -> Result<usize, Error> {
    build(tx, false)?.copy_to(out)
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
        assert_eq!(u256_len(&U256::MAX), 33);
    }
}
