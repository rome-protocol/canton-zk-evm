// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! A 256-bit unsigned integer, the only wide integer the rules need.

use core::cmp::Ordering;

pub type Word = [u8; 32];

/// Little-endian `u64` limbs. The order is numeric.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct U256(pub [u64; 4]);

impl U256 {
    pub const ZERO: U256 = U256([0; 4]);
    pub const MAX: U256 = U256([u64::MAX; 4]);

    pub const fn from_u64(v: u64) -> U256 {
        U256([v, 0, 0, 0])
    }

    pub fn from_be_bytes(b: &Word) -> U256 {
        let mut l = [0u64; 4];
        for (i, limb) in l.iter_mut().enumerate() {
            let at = 24 - 8 * i;
            let mut w = [0u8; 8];
            w.copy_from_slice(&b[at..at + 8]);
            *limb = u64::from_be_bytes(w);
        }
        U256(l)
    }

    pub fn to_be_bytes(&self) -> Word {
        let mut out = [0u8; 32];
        for (i, limb) in self.0.iter().enumerate() {
            let at = 24 - 8 * i;
            out[at..at + 8].copy_from_slice(&limb.to_be_bytes());
        }
        out
    }

    pub fn is_zero(&self) -> bool {
        self.0 == [0; 4]
    }

    pub fn to_u64(&self) -> Option<u64> {
        if self.0[1] == 0 && self.0[2] == 0 && self.0[3] == 0 {
            Some(self.0[0])
        } else {
            None
        }
    }

    pub fn checked_add(&self, o: &U256) -> Option<U256> {
        let mut out = [0u64; 4];
        let mut carry = false;
        for (i, slot) in out.iter_mut().enumerate() {
            let (a, c1) = self.0[i].overflowing_add(o.0[i]);
            let (b, c2) = a.overflowing_add(carry as u64);
            *slot = b;
            carry = c1 || c2;
        }
        if carry {
            None
        } else {
            Some(U256(out))
        }
    }

    pub fn checked_sub(&self, o: &U256) -> Option<U256> {
        if self < o {
            return None;
        }
        let mut out = [0u64; 4];
        let mut borrow = false;
        for (i, slot) in out.iter_mut().enumerate() {
            let (a, b1) = self.0[i].overflowing_sub(o.0[i]);
            let (b, b2) = a.overflowing_sub(borrow as u64);
            *slot = b;
            borrow = b1 || b2;
        }
        Some(U256(out))
    }

    pub fn checked_mul_u64(&self, o: u64) -> Option<U256> {
        let mut out = [0u64; 4];
        let mut carry: u128 = 0;
        for (i, slot) in out.iter_mut().enumerate() {
            let p = (self.0[i] as u128) * (o as u128) + carry;
            *slot = p as u64;
            carry = p >> 64;
        }
        if carry != 0 {
            None
        } else {
            Some(U256(out))
        }
    }

    /// Rounds down. A zero divisor gives zero (no caller divides by zero: gas is at least 12,000
    /// after the static rules).
    pub fn div_u64(&self, d: u64) -> U256 {
        if d == 0 {
            return U256::ZERO;
        }
        let mut out = [0u64; 4];
        let mut rem: u128 = 0;
        for i in (0..4).rev() {
            let cur = (rem << 64) | self.0[i] as u128;
            out[i] = (cur / d as u128) as u64;
            rem = cur % d as u128;
        }
        U256(out)
    }

    /// `min(self * n, cap)` over unbounded integers. A product that does not fit in 256 bits is
    /// above `cap`, which fits, so the result is `cap`: there is no overflow case.
    pub fn min_mul_u64(&self, n: u64, cap: &U256) -> U256 {
        match self.checked_mul_u64(n) {
            Some(p) if p < *cap => p,
            _ => *cap,
        }
    }

    /// From at most 32 big-endian bytes, leading zeros or not (empty is zero); `None` if longer.
    pub fn from_be_slice(b: &[u8]) -> Option<U256> {
        if b.len() > 32 {
            return None;
        }
        let mut w = [0u8; 32];
        w[32 - b.len()..].copy_from_slice(b);
        Some(U256::from_be_bytes(&w))
    }
}

impl Ord for U256 {
    fn cmp(&self, o: &Self) -> Ordering {
        for i in (0..4).rev() {
            match self.0[i].cmp(&o.0[i]) {
                Ordering::Equal => {}
                x => return x,
            }
        }
        Ordering::Equal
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

    #[test]
    fn slices() {
        assert_eq!(U256::from_be_slice(&[]), Some(U256::ZERO));
        assert_eq!(U256::from_be_slice(&[1, 0]), Some(U256::from_u64(256)));
        assert_eq!(U256::from_be_slice(&[0u8; 33]), None);
    }
}
