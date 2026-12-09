// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The signature hash's preimage, `0x06 || rlp(tx')`, as pieces: small headers made in a buffer of their own, and slices of the
//! transaction's own bytes. The hash is fed the pieces, so the rules never build a preimage in one buffer.

use crate::anchors::claim_len;
use crate::error::FrameError;
use crate::types::{Data, Frame, FrameTx, Mode};
use crate::u256::{Word, U256};

/// Bytes made by the rules: at most 128 (a frame's head holds at most 110).
#[derive(Clone, Copy)]
pub struct Buf {
    pub b: [u8; 128],
    pub n: usize,
}

impl Buf {
    pub fn new() -> Buf {
        Buf { b: [0; 128], n: 0 }
    }

    /// Appends `s`; false, and nothing appended, when there is no room.
    pub fn put(&mut self, s: &[u8]) -> bool {
        if self.n > 128 || s.len() > 128 - self.n {
            return false;
        }
        let mut j = 0;
        while j < s.len() {
            self.b[self.n + j] = s[j];
            j += 1;
        }
        self.n += s.len();
        true
    }

    /// Appends the bytes of `o`.
    pub fn put_buf(&mut self, o: &Buf) -> bool {
        if o.n > 128 {
            return false;
        }
        self.put(&o.b[..o.n])
    }
}

impl Default for Buf {
    fn default() -> Self {
        Self::new()
    }
}

/// The eight big-endian bytes of `v`.
fn be8(v: u64) -> [u8; 8] {
    [
        (v / 72_057_594_037_927_936) as u8,
        ((v / 281_474_976_710_656) % 256) as u8,
        ((v / 1_099_511_627_776) % 256) as u8,
        ((v / 4_294_967_296) % 256) as u8,
        ((v / 16_777_216) % 256) as u8,
        ((v / 65_536) % 256) as u8,
        ((v / 256) % 256) as u8,
        (v % 256) as u8,
    ]
}

/// The number of leading zero bytes.
fn skip_zeros(be: &[u8]) -> usize {
    let mut k = 0;
    while k < be.len() && be[k] == 0 {
        k += 1;
    }
    k
}

/// The RLP string of `b`, which has at most 55 bytes (an integer, an address, a claim's length): the byte itself when it is one byte
/// below 0x80, else the length and the bytes.
pub fn str_short(b: &[u8]) -> Buf {
    let mut s = Buf::new();
    if b.len() == 1 && b[0] < 0x80 {
        let _ = s.put(b);
    } else if b.len() < 56 {
        let _ = s.put(&[0x80 + b.len() as u8]);
        let _ = s.put(b);
    }
    s
}

/// An unsigned integer as an RLP string: its bytes with no leading zero, zero as the empty string.
pub fn uint(v: u64) -> Buf {
    let be = be8(v);
    let k = skip_zeros(&be);
    str_short(&be[k..])
}

/// A 256-bit integer as an RLP string.
pub fn u256(v: &U256) -> Buf {
    let be = v.to_be_bytes();
    let k = skip_zeros(&be);
    str_short(&be[k..])
}

/// The header of an RLP list (or of a string) whose payload has `len` bytes.
pub fn header(is_list: bool, len: u64) -> Buf {
    let base: u8 = if is_list { 0xc0 } else { 0x80 };
    let mut h = Buf::new();
    if len < 56 {
        let _ = h.put(&[base + len as u8]);
    } else {
        let be = be8(len);
        let k = skip_zeros(&be);
        let _ = h.put(&[base + 55 + (8 - k) as u8]);
        let _ = h.put(&be[k..]);
    }
    h
}

/// What goes before the bytes of a string of any length: nothing for one byte below 0x80, else the header.
pub fn bytes_head<D: Data>(d: D) -> Buf {
    if d.len() == 1 && d.byte(0) < 0x80 {
        Buf::new()
    } else {
        header(false, d.len() as u64)
    }
}

/// One frame: `head`, then `data`, then `tail`.
pub struct FrameEnc<D> {
    pub head: Buf,
    pub data: D,
    pub tail: Buf,
}

fn pad_err(ok: bool) -> Result<(), FrameError> {
    if ok {
        Ok(())
    } else {
        Err(FrameError::BufferTooSmall)
    }
}

/// The RLP of a frame: `[mode, flags, target, [exec, state], value, data]`. With `elide`, a proof frame's `data` is replaced by
/// `[claim, len(proof)]`, `claim` being its first 64 bytes.
pub fn frame_enc<D: Data>(f: Frame<D>, elide: bool) -> Result<FrameEnc<D>, FrameError> {
    let mut body = Buf::new();
    pad_err(body.put_buf(&uint(f.mode as u64)))?;
    pad_err(body.put_buf(&uint(f.flags as u64)))?;
    match f.target {
        Some(t) => {
            pad_err(body.put(&[0x94]))?;
            pad_err(body.put(&t))?;
        }
        None => pad_err(body.put(&[0x80]))?,
    }
    let exec = uint(f.exec_limit);
    let state = uint(f.state_limit);
    pad_err(body.put_buf(&header(true, (exec.n + state.n) as u64)))?;
    pad_err(body.put_buf(&exec))?;
    pad_err(body.put_buf(&state))?;
    pad_err(body.put_buf(&u256(&f.value)))?;
    let mut tail = Buf::new();
    let data: D = if elide && f.mode == Mode::Proof {
        let c = claim_len(f.data.len());
        let claim = f.data.prefix(c);
        let claim_head = bytes_head(claim);
        let len = uint((f.data.len() - c) as u64);
        pad_err(body.put_buf(&header(true, (claim_head.n + c + len.n) as u64)))?;
        pad_err(body.put_buf(&claim_head))?;
        pad_err(tail.put_buf(&len))?;
        claim
    } else {
        pad_err(body.put_buf(&bytes_head(f.data)))?;
        f.data
    };
    let payload = body.n as u128 + data.len() as u128 + tail.n as u128;
    if payload > 0xffff_ffff_ffff_ffff {
        return Err(FrameError::BufferTooSmall);
    }
    let mut head = header(true, payload as u64);
    pad_err(head.put_buf(&body))?;
    Ok(FrameEnc { head, data, tail })
}

/// The pieces of a preimage: each piece is its `head.b[..head.n]` and then its `data`.
#[derive(Clone, Copy)]
pub struct Piece<D> {
    pub head: Buf,
    pub data: D,
}

#[derive(Clone, Copy)]
pub struct Parts<D> {
    pub pieces: [Piece<D>; 130],
    pub count: usize,
}

impl<D: Data> Parts<D> {
    pub fn new() -> Parts<D> {
        let piece = Piece {
            head: Buf::new(),
            data: D::empty(),
        };
        Parts {
            pieces: [piece; 130],
            count: 0,
        }
    }

    /// Adds a piece; false when there is no room.
    pub fn push(&mut self, head: Buf, data: D) -> bool {
        if self.count >= 130 {
            return false;
        }
        self.pieces[self.count] = Piece { head, data };
        self.count += 1;
        true
    }
}

impl<D: Data> Default for Parts<D> {
    fn default() -> Self {
        Self::new()
    }
}

/// The length of every frame's encoding, together; `None` if one cannot be made.
fn frames_len_over<D: Data>(frames: [Frame<D>; 64], count: usize, elide: bool) -> Option<u128> {
    let mut frames_len = 0u128;
    let mut failed = false;
    let mut i = 0;
    while i < count && i < 64 {
        match frame_enc(frames[i], elide) {
            Ok(fe) => {
                frames_len += fe.head.n as u128 + fe.data.len() as u128 + fe.tail.n as u128;
            }
            Err(_) => {
                failed = true;
            }
        }
        i += 1;
    }
    if failed {
        None
    } else {
        Some(frames_len)
    }
}

/// Adds the pieces of every frame; false if one cannot be made or there is no room.
fn push_frames<D: Data>(
    frames: [Frame<D>; 64],
    count: usize,
    elide: bool,
    mut parts: Parts<D>,
) -> (bool, Parts<D>) {
    let mut ok = true;
    let mut j = 0;
    while j < count && j < 64 {
        match frame_enc(frames[j], elide) {
            Ok(fe) => {
                ok = ok && parts.push(fe.head, fe.data);
                if fe.tail.n > 0 {
                    ok = ok && parts.push(fe.tail, D::empty());
                }
            }
            Err(_) => {
                ok = false;
            }
        }
        j += 1;
    }
    (ok, parts)
}

/// Builds the preimage's pieces: `0x06 || rlp(payload)`. With `elide`, each proof frame's `data` is replaced by `[claim, len(proof)]` (the
/// signature hash's form). `Err(NonceKeysNotEmpty)` if `nonce_keys` is not empty, `Err(FrameCount)` for more than 64 frames.
pub fn build<D: Data>(tx: &FrameTx<D>, elide: bool) -> Result<Parts<D>, FrameError> {
    if tx.nonce_keys_len != 0 {
        return Err(FrameError::NonceKeysNotEmpty);
    }
    if tx.n_frames > 64 {
        return Err(FrameError::FrameCount);
    }
    let frames_len = match frames_len_over(tx.frames, tx.count(), elide) {
        Some(l) => l,
        None => return Err(FrameError::BufferTooSmall),
    };
    if frames_len > 0xffff_ffff_ffff_ffff {
        return Err(FrameError::BufferTooSmall);
    }
    let chain = u256(&tx.chain_id);
    let nonce = uint(tx.nonce);
    let frames_head = header(true, frames_len as u64);
    let fee_a = u256(&tx.max_fee);
    let fee_b = u256(&tx.max_priority_fee_per_gas);
    let fees_head = header(true, (fee_a.n + fee_b.n) as u64);
    let blob_head = header(true, tx.blob_raw.len() as u64);
    let payload = chain.n as u128
        + 1
        + nonce.n as u128
        + 21
        + frames_head.n as u128
        + frames_len
        + fees_head.n as u128
        + fee_a.n as u128
        + fee_b.n as u128
        + blob_head.n as u128
        + tx.blob_raw.len() as u128;
    if payload > 0xffff_ffff_ffff_ffff {
        return Err(FrameError::BufferTooSmall);
    }
    let mut first = Buf::new();
    let mut ok = first.put(&[0x06]);
    ok = ok && first.put_buf(&header(true, payload as u64));
    ok = ok && first.put_buf(&chain);
    ok = ok && first.put(&[0xc0]);
    ok = ok && first.put_buf(&nonce);
    ok = ok && first.put(&[0x94]);
    ok = ok && first.put(&tx.sender);
    ok = ok && first.put_buf(&frames_head);
    let mut parts = Parts::new();
    ok = ok && parts.push(first, D::empty());
    let (pushed, mut parts) = push_frames(tx.frames, tx.count(), elide, parts);
    ok = ok && pushed;
    let mut last = Buf::new();
    ok = ok && last.put_buf(&fees_head);
    ok = ok && last.put_buf(&fee_a);
    ok = ok && last.put_buf(&fee_b);
    ok = ok && last.put_buf(&blob_head);
    ok = ok && parts.push(last, tx.blob_raw);
    if ok {
        Ok(parts)
    } else {
        Err(FrameError::BufferTooSmall)
    }
}

/// What an engine passes in to hash a preimage: keccak-256 of the pieces' bytes in order, each piece's `head.b[..head.n]` and then its `data`.
pub trait PartsHash<D> {
    fn keccak_parts(&self, p: &Parts<D>) -> Word;
}

/// `keccak(0x06 || rlp(tx'))`, where `tx'` is the transaction with each proof frame's `data` replaced by `[claim (64 bytes), len(proof)]`.
/// It covers every field but the proof bytes.
pub fn sig_hash<D: Data, E: PartsHash<D>>(e: &E, tx: &FrameTx<D>) -> Result<Word, FrameError> {
    match build(tx, true) {
        Ok(p) => Ok(e.keccak_parts(&p)),
        Err(x) => Err(x),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(b: &Buf) -> &[u8] {
        &b.b[..b.n]
    }

    #[test]
    fn integers_are_minimal_rlp_strings() {
        assert_eq!(bytes(&uint(0)), [0x80]);
        assert_eq!(bytes(&uint(0x7f)), [0x7f]);
        assert_eq!(bytes(&uint(0x80)), [0x81, 0x80]);
        assert_eq!(bytes(&uint(0x0100)), [0x82, 1, 0]);
        assert_eq!(
            bytes(&uint(u64::MAX)),
            [0x88, 255, 255, 255, 255, 255, 255, 255, 255]
        );
        assert_eq!(bytes(&u256(&U256::ZERO)), [0x80]);
        let mut max = [0xffu8; 33];
        max[0] = 0xa0;
        assert_eq!(bytes(&u256(&U256::MAX)), max);
    }

    #[test]
    fn headers() {
        assert_eq!(bytes(&header(true, 0)), [0xc0]);
        assert_eq!(bytes(&header(true, 55)), [0xf7]);
        assert_eq!(bytes(&header(true, 56)), [0xf8, 56]);
        assert_eq!(bytes(&header(false, 56)), [0xb8, 56]);
        assert_eq!(bytes(&header(true, 256)), [0xf9, 1, 0]);
        assert_eq!(
            bytes(&header(true, u64::MAX)),
            [0xff, 255, 255, 255, 255, 255, 255, 255, 255]
        );
        assert_eq!(bytes(&bytes_head(&[0x7f][..])), [] as [u8; 0]);
        assert_eq!(bytes(&bytes_head(&[0x80][..])), [0x81]);
    }

    #[test]
    fn a_buffer_takes_what_fits() {
        let mut b = Buf::new();
        assert!(b.put(&[1; 128]));
        assert!(!b.put(&[2]));
        assert_eq!(b.n, 128);
        let mut c = Buf::new();
        assert!(!c.put(&[0; 129]));
        assert_eq!(c.n, 0);
    }
}
