// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// SHA-256's compression three ways on the same pairs of state and block, inside the emulator: sha2 0.11.0's own function (the crates.io crate, `soft`), the same function in
// the vendored copy, which the routing sends to ZisK's accelerator (`routed`), and the accelerator called directly through ziskos. They must agree on every pair.
// The pairs are the edge pairs (all zeros, all ones, each of the 768 bits of state and block set alone) and n pairs from SplitMix64.
// Input: "KRC1", n u32, seed u64. Output: the count of pairs u32 and a 64-bit fold of every output word (tests/keccak_route_sha256f.py works out the same fold on its own).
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
    // `words` is the pair as 12 little-endian u64 words: the 8 state words (u32) in the first 4, then the block (64 bytes) in the next 8.
    fn pair(&mut self, words: [u64; 12]) {
        let mut state = [0u32; 8];
        for i in 0..4 {
            state[2 * i] = words[i] as u32;
            state[2 * i + 1] = (words[i] >> 32) as u32;
        }
        let mut block = [0u8; 64];
        for j in 0..8 {
            block[8 * j..8 * j + 8].copy_from_slice(&words[4 + j].to_le_bytes());
        }
        let mut soft = state;
        sha2_soft::block_api::compress256(&mut soft, &[block]);
        let mut routed = state;
        sha2_routed::block_api::compress256(&mut routed, &[block]);
        let mut s = [words[0], words[1], words[2], words[3]];
        let b = [words[4], words[5], words[6], words[7], words[8], words[9], words[10], words[11]];
        ziskos::syscalls::syscall_sha256_f(&mut s, &b);
        let mut accel = [0u32; 8];
        for i in 0..4 {
            accel[2 * i] = s[i] as u32;
            accel[2 * i + 1] = (s[i] >> 32) as u32;
        }
        assert_eq!(soft, routed, "the routed function differs from the crate's own on pair {}", self.count);
        assert_eq!(soft, accel, "the accelerator differs from the crate's own function on pair {}", self.count);
        for w in soft {
            self.h = (self.h ^ u64::from(w)).wrapping_mul(0x0000_0100_0000_01B3);
        }
        self.count += 1;
    }
}

fn main() {
    let input = ziskos::io::read_slice();
    assert_eq!(&input[..4], b"KRC1");
    let n = u32::from_le_bytes(input[4..8].try_into().unwrap());
    let seed = u64::from_le_bytes(input[8..16].try_into().unwrap());
    let mut f = Fold { h: 0xCBF2_9CE4_8422_2325, count: 0 };
    f.pair([0; 12]);
    f.pair([u64::MAX; 12]);
    for bit in 0..768 {
        let mut w = [0u64; 12];
        w[bit / 64] = 1 << (bit % 64);
        f.pair(w);
    }
    let mut rng = SplitMix64(seed);
    for _ in 0..n {
        let mut w = [0u64; 12];
        for x in w.iter_mut() {
            *x = rng.next();
        }
        f.pair(w);
    }
    let mut out = Vec::new();
    out.extend_from_slice(&f.count.to_le_bytes());
    out.extend_from_slice(&f.h.to_le_bytes());
    ziskos::io::commit_slice(&out);
}
