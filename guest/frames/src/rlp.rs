// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Strict canonical RLP reading: no leading zero in an integer, no non-minimal length, no
//! trailing byte. Nothing here allocates.

use crate::error::RlpError;
use crate::u256::U256;

#[derive(Clone, Copy)]
pub(crate) enum Item<'a> {
    Str(&'a [u8]),
    List(&'a [u8]),
}

fn long_len(rest: &[u8], n: usize) -> Result<usize, RlpError> {
    if rest.len() < n {
        return Err(RlpError::Truncated);
    }
    let bytes = &rest[..n];
    if bytes[0] == 0 {
        return Err(RlpError::NonCanonicalLength);
    }
    let mut v: u64 = 0;
    for x in bytes {
        v = (v << 8) | *x as u64;
    }
    if v < 56 {
        return Err(RlpError::NonCanonicalLength);
    }
    usize::try_from(v).map_err(|_| RlpError::TooLong)
}

/// Reads one item from the front of `buf`: the item and what follows it.
pub(crate) fn read_item(buf: &[u8]) -> Result<(Item<'_>, &[u8]), RlpError> {
    let Some(&b) = buf.first() else {
        return Err(RlpError::Truncated);
    };
    if b < 0x80 {
        return Ok((Item::Str(&buf[..1]), &buf[1..]));
    }
    let (list, hdr, len) = if b <= 0xb7 {
        (false, 1, (b - 0x80) as usize)
    } else if b <= 0xbf {
        let n = (b - 0xb7) as usize;
        (false, 1 + n, long_len(&buf[1..], n)?)
    } else if b <= 0xf7 {
        (true, 1, (b - 0xc0) as usize)
    } else {
        let n = (b - 0xf7) as usize;
        (true, 1 + n, long_len(&buf[1..], n)?)
    };
    if buf.len() < hdr || len > buf.len() - hdr {
        return Err(RlpError::Truncated);
    }
    let payload = &buf[hdr..hdr + len];
    if !list && b == 0x81 && payload[0] < 0x80 {
        return Err(RlpError::NonCanonicalLength);
    }
    let rest = &buf[hdr + len..];
    Ok((
        if list {
            Item::List(payload)
        } else {
            Item::Str(payload)
        },
        rest,
    ))
}

/// The next item of a list payload, which must be there.
pub(crate) fn next<'a>(buf: &mut &'a [u8]) -> Result<Item<'a>, RlpError> {
    if buf.is_empty() {
        return Err(RlpError::WrongShape);
    }
    let (item, rest) = read_item(buf)?;
    *buf = rest;
    Ok(item)
}

pub(crate) fn next_str<'a>(buf: &mut &'a [u8]) -> Result<&'a [u8], RlpError> {
    match next(buf)? {
        Item::Str(s) => Ok(s),
        Item::List(_) => Err(RlpError::WrongShape),
    }
}

pub(crate) fn next_list<'a>(buf: &mut &'a [u8]) -> Result<&'a [u8], RlpError> {
    match next(buf)? {
        Item::List(p) => Ok(p),
        Item::Str(_) => Err(RlpError::WrongShape),
    }
}

/// An integer's bytes: no leading zero (zero is the empty string).
pub(crate) fn canonical_int(s: &[u8]) -> Result<&[u8], RlpError> {
    if s.first() == Some(&0) {
        return Err(RlpError::NonCanonicalInt);
    }
    Ok(s)
}

/// An unsigned integer of at most 64 bits; `Ok(None)` if it has more bytes than that.
pub(crate) fn next_u64(buf: &mut &[u8]) -> Result<Option<u64>, RlpError> {
    let s = canonical_int(next_str(buf)?)?;
    if s.len() > 8 {
        return Ok(None);
    }
    let mut v = 0u64;
    for x in s {
        v = (v << 8) | *x as u64;
    }
    Ok(Some(v))
}

/// From at most 32 big-endian bytes, leading zeros or not (empty is zero); `None` if longer.
fn from_be_slice(b: &[u8]) -> Option<U256> {
    if b.len() > 32 {
        return None;
    }
    let mut w = [0u8; 32];
    w[32 - b.len()..].copy_from_slice(b);
    Some(U256::from_be_bytes(&w))
}

pub(crate) fn next_u256(buf: &mut &[u8]) -> Result<U256, RlpError> {
    let s = canonical_int(next_str(buf)?)?;
    from_be_slice(s).ok_or(RlpError::TooLong)
}

pub(crate) fn expect_end(buf: &[u8]) -> Result<(), RlpError> {
    if buf.is_empty() {
        Ok(())
    } else {
        Err(RlpError::WrongShape)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items() {
        let (i, rest) = read_item(&[0x05, 0xff]).unwrap();
        assert!(matches!(i, Item::Str(&[5])));
        assert_eq!(rest, &[0xff]);
        assert!(matches!(read_item(&[0x80]).unwrap().0, Item::Str(&[])));
        assert!(matches!(
            read_item(&[0xc2, 1, 2]).unwrap().0,
            Item::List(&[1, 2])
        ));
    }

    #[test]
    fn refuses_non_canonical() {
        assert_eq!(
            read_item(&[0x81, 0x05]).err(),
            Some(RlpError::NonCanonicalLength)
        );
        assert!(read_item(&[0x81, 0x80]).is_ok());
        // long form below 56 bytes
        assert_eq!(
            read_item(&[0xb8, 0x01, 0x80]).err(),
            Some(RlpError::NonCanonicalLength)
        );
        // length with a leading zero
        assert_eq!(
            read_item(&[0xb9, 0x00, 0x38]).err(),
            Some(RlpError::NonCanonicalLength)
        );
        assert_eq!(read_item(&[0x82, 1]).err(), Some(RlpError::Truncated));
        assert_eq!(read_item(&[]).err(), Some(RlpError::Truncated));
        assert_eq!(
            read_item(&[0xbf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]).err(),
            Some(RlpError::Truncated)
        );
    }

    #[test]
    fn integers() {
        let mut b: &[u8] = &[0x80];
        assert_eq!(next_u64(&mut b), Ok(Some(0)));
        let mut b: &[u8] = &[0x00];
        assert_eq!(next_u64(&mut b), Err(RlpError::NonCanonicalInt));
        let mut b: &[u8] = &[0x82, 0x00, 0x01];
        assert_eq!(next_u64(&mut b), Err(RlpError::NonCanonicalInt));
        let mut b: &[u8] = &[0x89, 1, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(next_u64(&mut b), Ok(None));
    }
}
