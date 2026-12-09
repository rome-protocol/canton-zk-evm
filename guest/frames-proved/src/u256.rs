// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! A 256-bit unsigned integer, the only wide integer the rules need. Every operation is straight-line code over
//! the four limbs, so that Lean reads it as it is.

use core::cmp::Ordering;

pub type Word = [u8; 32];

/// Little-endian `u64` limbs. The order is numeric.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct U256(pub [u64; 4]);

/// The big-endian bytes of one limb, written at `at..at + 8`.
fn put64(out: &mut Word, at: usize, v: u64) {
    out[at] = (v / 72_057_594_037_927_936) as u8;
    out[at + 1] = ((v / 281_474_976_710_656) % 256) as u8;
    out[at + 2] = ((v / 1_099_511_627_776) % 256) as u8;
    out[at + 3] = ((v / 4_294_967_296) % 256) as u8;
    out[at + 4] = ((v / 16_777_216) % 256) as u8;
    out[at + 5] = ((v / 65_536) % 256) as u8;
    out[at + 6] = ((v / 256) % 256) as u8;
    out[at + 7] = (v % 256) as u8;
}

/// The limb whose big-endian bytes are `b[at..at + 8]`.
fn get64(b: &Word, at: usize) -> u64 {
    (b[at] as u64) * 72_057_594_037_927_936
        + (b[at + 1] as u64) * 281_474_976_710_656
        + (b[at + 2] as u64) * 1_099_511_627_776
        + (b[at + 3] as u64) * 4_294_967_296
        + (b[at + 4] as u64) * 16_777_216
        + (b[at + 5] as u64) * 65_536
        + (b[at + 6] as u64) * 256
        + (b[at + 7] as u64)
}

impl U256 {
    pub const ZERO: U256 = U256([0, 0, 0, 0]);
    pub const MAX: U256 = U256([
        0xffff_ffff_ffff_ffff,
        0xffff_ffff_ffff_ffff,
        0xffff_ffff_ffff_ffff,
        0xffff_ffff_ffff_ffff,
    ]);

    pub const fn from_u64(v: u64) -> U256 {
        U256([v, 0, 0, 0])
    }

    pub fn from_be_bytes(b: &Word) -> U256 {
        U256([get64(b, 24), get64(b, 16), get64(b, 8), get64(b, 0)])
    }

    pub fn to_be_bytes(&self) -> Word {
        let mut out = [0u8; 32];
        put64(&mut out, 24, self.0[0]);
        put64(&mut out, 16, self.0[1]);
        put64(&mut out, 8, self.0[2]);
        put64(&mut out, 0, self.0[3]);
        out
    }

    pub fn is_zero(&self) -> bool {
        self.0[0] == 0 && self.0[1] == 0 && self.0[2] == 0 && self.0[3] == 0
    }

    pub fn to_u64(&self) -> Option<u64> {
        if self.0[1] == 0 && self.0[2] == 0 && self.0[3] == 0 {
            Some(self.0[0])
        } else {
            None
        }
    }

    /// `self < o`, numerically.
    pub fn less_than(&self, o: &U256) -> bool {
        if self.0[3] != o.0[3] {
            self.0[3] < o.0[3]
        } else if self.0[2] != o.0[2] {
            self.0[2] < o.0[2]
        } else if self.0[1] != o.0[1] {
            self.0[1] < o.0[1]
        } else {
            self.0[0] < o.0[0]
        }
    }

    /// `self >= o`, numerically.
    pub fn at_least(&self, o: &U256) -> bool {
        !self.less_than(o)
    }

    pub fn checked_add(&self, o: &U256) -> Option<U256> {
        let s0 = self.0[0] as u128 + o.0[0] as u128;
        let s1 = self.0[1] as u128 + o.0[1] as u128 + s0 / 18_446_744_073_709_551_616;
        let s2 = self.0[2] as u128 + o.0[2] as u128 + s1 / 18_446_744_073_709_551_616;
        let s3 = self.0[3] as u128 + o.0[3] as u128 + s2 / 18_446_744_073_709_551_616;
        if s3 >= 18_446_744_073_709_551_616 {
            None
        } else {
            Some(U256([
                (s0 % 18_446_744_073_709_551_616) as u64,
                (s1 % 18_446_744_073_709_551_616) as u64,
                (s2 % 18_446_744_073_709_551_616) as u64,
                s3 as u64,
            ]))
        }
    }

    pub fn checked_sub(&self, o: &U256) -> Option<U256> {
        if self.less_than(o) {
            return None;
        }
        // Each limb is taken from 2^64 plus itself, so that the difference never goes below zero; what is
        // left above 2^64 says that nothing was borrowed.
        let d0 = 18_446_744_073_709_551_616 + self.0[0] as u128 - o.0[0] as u128;
        let b0 = 1 - d0 / 18_446_744_073_709_551_616;
        let d1 = 18_446_744_073_709_551_616 + self.0[1] as u128 - o.0[1] as u128 - b0;
        let b1 = 1 - d1 / 18_446_744_073_709_551_616;
        let d2 = 18_446_744_073_709_551_616 + self.0[2] as u128 - o.0[2] as u128 - b1;
        let b2 = 1 - d2 / 18_446_744_073_709_551_616;
        let d3 = 18_446_744_073_709_551_616 + self.0[3] as u128 - o.0[3] as u128 - b2;
        Some(U256([
            (d0 % 18_446_744_073_709_551_616) as u64,
            (d1 % 18_446_744_073_709_551_616) as u64,
            (d2 % 18_446_744_073_709_551_616) as u64,
            (d3 % 18_446_744_073_709_551_616) as u64,
        ]))
    }

    pub fn checked_mul_u64(&self, o: u64) -> Option<U256> {
        let p0 = self.0[0] as u128 * o as u128;
        let p1 = self.0[1] as u128 * o as u128 + p0 / 18_446_744_073_709_551_616;
        let p2 = self.0[2] as u128 * o as u128 + p1 / 18_446_744_073_709_551_616;
        let p3 = self.0[3] as u128 * o as u128 + p2 / 18_446_744_073_709_551_616;
        if p3 >= 18_446_744_073_709_551_616 {
            None
        } else {
            Some(U256([
                (p0 % 18_446_744_073_709_551_616) as u64,
                (p1 % 18_446_744_073_709_551_616) as u64,
                (p2 % 18_446_744_073_709_551_616) as u64,
                p3 as u64,
            ]))
        }
    }

    /// Rounds down. A zero divisor gives zero (no caller divides by zero: gas is at least 12,000
    /// after the static rules).
    pub fn div_u64(&self, d: u64) -> U256 {
        if d == 0 {
            return U256::ZERO;
        }
        let d = d as u128;
        let c3 = self.0[3] as u128;
        let c2 = (c3 % d) * 18_446_744_073_709_551_616 + self.0[2] as u128;
        let c1 = (c2 % d) * 18_446_744_073_709_551_616 + self.0[1] as u128;
        let c0 = (c1 % d) * 18_446_744_073_709_551_616 + self.0[0] as u128;
        U256([
            (c0 / d) as u64,
            (c1 / d) as u64,
            (c2 / d) as u64,
            (c3 / d) as u64,
        ])
    }

    /// `min(self * n, cap)` over unbounded integers. A product that does not fit in 256 bits is
    /// above `cap`, which fits, so the result is `cap`: there is no overflow case.
    pub fn min_mul_u64(&self, n: u64, cap: &U256) -> U256 {
        match self.checked_mul_u64(n) {
            Some(p) => {
                if p.less_than(cap) {
                    p
                } else {
                    *cap
                }
            }
            None => *cap,
        }
    }
}

impl Ord for U256 {
    fn cmp(&self, o: &Self) -> Ordering {
        if self.less_than(o) {
            Ordering::Less
        } else if o.less_than(self) {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    }
}

impl PartialOrd for U256 {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_round_trip_and_order() {
        let mut b = [0u8; 32];
        b[0] = 1;
        b[31] = 2;
        let v = U256::from_be_bytes(&b);
        assert_eq!(v.to_be_bytes(), b);
        assert_eq!(v.0[3], 1 << 56);
        assert!(U256::from_u64(5) < U256::from_u64(6));
        assert!(U256([0, 0, 0, 1]) > U256([u64::MAX, u64::MAX, u64::MAX, 0]));
    }

    #[test]
    fn add_sub_carry_and_overflow() {
        let a = U256([u64::MAX, 0, 0, 0]);
        assert_eq!(a.checked_add(&U256::from_u64(1)), Some(U256([0, 1, 0, 0])));
        assert_eq!(U256::MAX.checked_add(&U256::from_u64(1)), None);
        assert_eq!(
            U256([0, 1, 0, 0]).checked_sub(&U256::from_u64(1)),
            Some(U256([u64::MAX, 0, 0, 0]))
        );
        assert_eq!(U256::ZERO.checked_sub(&U256::from_u64(1)), None);
    }

    #[test]
    fn mul_div_and_min_mul() {
        assert_eq!(
            U256::from_u64(u64::MAX).checked_mul_u64(u64::MAX),
            Some(U256([1, u64::MAX - 1, 0, 0]))
        );
        assert_eq!(U256::MAX.checked_mul_u64(2), None);
        assert_eq!(U256::MAX.checked_mul_u64(1), Some(U256::MAX));
        assert_eq!(U256([0, 1, 0, 0]).div_u64(2), U256([1 << 63, 0, 0, 0]));
        assert_eq!(U256::from_u64(7).div_u64(2), U256::from_u64(3));
        let cap = U256::from_u64(100);
        assert_eq!(U256::from_u64(3).min_mul_u64(10, &cap), U256::from_u64(30));
        assert_eq!(U256::from_u64(30).min_mul_u64(10, &cap), cap);
        assert_eq!(U256::MAX.min_mul_u64(3, &cap), cap);
    }
}
