// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// Keccak-f[1600] three ways on the same states, inside the emulator: the crate's own software function (the crates.io libcrux-sha3, `soft`), the same function in
// the vendored copy, which the routing sends to ZisK's accelerator (`routed`), and the accelerator called directly through ziskos. They must agree on every state.
// The states are the edge states (all zero, all ones, each single bit set, each single bit cleared from all ones, each lane alone all ones) and n states from SplitMix64.
// Input: "KRF1", n u32, seed u64. Output: the count of states u32 and a 64-bit fold of every output word (tests/keccak_route_f1600.py works out the same fold on its own).
#![no_main]
ziskos::entrypoint!(main);

struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

struct Fold {
    h: u64,
    count: u32,
}

impl Fold {
    fn state(&mut self, input: [u64; 25]) {
        let mut soft = input;
        libcrux_sha3_soft::keccakf1600_for_test(&mut soft);
        let mut routed = input;
        libcrux_sha3_routed::keccakf1600_for_test(&mut routed);
        let mut accel = input;
        // SAFETY: a pointer to 25 aligned, valid, exclusively borrowed words, which is what the accelerator's call takes.
        unsafe { ziskos::syscalls::syscall_keccak_f(&mut accel as *mut [u64; 25]) };
        assert_eq!(soft, routed, "the routed function differs from the crate's own on state {}", self.count);
        assert_eq!(soft, accel, "the accelerator differs from the crate's own function on state {}", self.count);
        for w in soft {
            self.h = (self.h ^ w).wrapping_mul(0x0000_0100_0000_01B3);
        }
        self.count += 1;
    }
}

fn main() {
    let input = ziskos::io::read_slice();
    assert_eq!(&input[..4], b"KRF1");
    let n = u32::from_le_bytes(input[4..8].try_into().unwrap());
    let seed = u64::from_le_bytes(input[8..16].try_into().unwrap());
    let mut f = Fold { h: 0xCBF2_9CE4_8422_2325, count: 0 };
    f.state([0; 25]);
    f.state([u64::MAX; 25]);
    for bit in 0..1600 {
        let mut s = [0u64; 25];
        s[bit / 64] = 1 << (bit % 64);
        f.state(s);
    }
    for bit in 0..1600 {
        let mut s = [u64::MAX; 25];
        s[bit / 64] &= !(1 << (bit % 64));
        f.state(s);
    }
    for lane in 0..25 {
        let mut s = [0u64; 25];
        s[lane] = u64::MAX;
        f.state(s);
    }
    let mut rng = SplitMix64(seed);
    for _ in 0..n {
        let mut s = [0u64; 25];
        for w in s.iter_mut() {
            *w = rng.next();
        }
        f.state(s);
    }
    let mut out = Vec::new();
    out.extend_from_slice(&f.count.to_le_bytes());
    out.extend_from_slice(&f.h.to_le_bytes());
    ziskos::io::commit_slice(&out);
}
