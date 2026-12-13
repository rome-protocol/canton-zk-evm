#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# The input of guest/keccak-route/sha256f, and the output it must give, worked out here with a SHA-256 compression function written in Python (a fourth implementation,
# beside the crate's, the routed copy's and the accelerator's). The pairs of state and block and the fold are the guest's (see its src/main.rs).
#   keccak_route_sha256f.py OUT_INPUT OUT_EXPECTED N SEED
import hashlib, struct, sys

M32 = 0xFFFFFFFF
M = (1 << 64) - 1
IV = [0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A, 0x510E527F, 0x9B05688C, 0x1F83D9AB, 0x5BE0CD19]
K = [0x428A2F98, 0x71374491, 0xB5C0FBCF, 0xE9B5DBA5, 0x3956C25B, 0x59F111F1, 0x923F82A4, 0xAB1C5ED5, 0xD807AA98, 0x12835B01, 0x243185BE, 0x550C7DC3, 0x72BE5D74, 0x80DEB1FE,
     0x9BDC06A7, 0xC19BF174, 0xE49B69C1, 0xEFBE4786, 0x0FC19DC6, 0x240CA1CC, 0x2DE92C6F, 0x4A7484AA, 0x5CB0A9DC, 0x76F988DA, 0x983E5152, 0xA831C66D, 0xB00327C8, 0xBF597FC7,
     0xC6E00BF3, 0xD5A79147, 0x06CA6351, 0x14292967, 0x27B70A85, 0x2E1B2138, 0x4D2C6DFC, 0x53380D13, 0x650A7354, 0x766A0ABB, 0x81C2C92E, 0x92722C85, 0xA2BFE8A1, 0xA81A664B,
     0xC24B8B70, 0xC76C51A3, 0xD192E819, 0xD6990624, 0xF40E3585, 0x106AA070, 0x19A4C116, 0x1E376C08, 0x2748774C, 0x34B0BCB5, 0x391C0CB3, 0x4ED8AA4A, 0x5B9CCA4F, 0x682E6FF3,
     0x748F82EE, 0x78A5636F, 0x84C87814, 0x8CC70208, 0x90BEFFFA, 0xA4506CEB, 0xBEF9A3F7, 0xC67178F2]


def ror(x, n):
    return ((x >> n) | (x << (32 - n))) & M32


def compress(state, block):
    w = list(struct.unpack(">16I", block))
    for t in range(16, 64):
        s0 = ror(w[t - 15], 7) ^ ror(w[t - 15], 18) ^ (w[t - 15] >> 3)
        s1 = ror(w[t - 2], 17) ^ ror(w[t - 2], 19) ^ (w[t - 2] >> 10)
        w.append((w[t - 16] + s0 + w[t - 7] + s1) & M32)
    a, b, c, d, e, f, g, h = state
    for t in range(64):
        t1 = (h + (ror(e, 6) ^ ror(e, 11) ^ ror(e, 25)) + ((e & f) ^ (~e & M32 & g)) + K[t] + w[t]) & M32
        t2 = ((ror(a, 2) ^ ror(a, 13) ^ ror(a, 22)) + ((a & b) ^ (a & c) ^ (b & c))) & M32
        h, g, f, e, d, c, b, a = g, f, e, (d + t1) & M32, c, b, a, (t1 + t2) & M32
    return [(x + y) & M32 for x, y in zip(state, [a, b, c, d, e, f, g, h])]


def splitmix(seed):
    s = seed
    while True:
        s = (s + 0x9E3779B97F4A7C15) & M
        z = s
        z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & M
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & M
        yield z ^ (z >> 31)


def pairs(n, seed):
    # 12 u64 words: the state's 8 words (u32, two to a word, low first) and the block's 64 bytes (8 little-endian words)
    yield [0] * 12
    yield [M] * 12
    for bit in range(768):
        w = [0] * 12
        w[bit // 64] = 1 << (bit % 64)
        yield w
    g = splitmix(seed)
    for _ in range(n):
        yield [next(g) for _ in range(12)]


def split(words):
    state = [x for w in words[:4] for x in (w & M32, w >> 32)]
    return state, b"".join(struct.pack("<Q", w) for w in words[4:])


def main():
    out_in, out_exp, n, seed = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4])
    payload = b"KRC1" + struct.pack("<IQ", n, seed)
    b = struct.pack("<Q", len(payload)) + payload
    open(out_in, "wb").write(b + bytes(-len(b) % 8))
    # FIPS 180-4's own example, SHA-256("abc"), so this reference is itself checked
    assert b"".join(struct.pack(">I", x) for x in compress(IV, b"abc" + b"\x80" + bytes(52) + struct.pack(">Q", 24))) == hashlib.sha256(b"abc").digest()
    h, count = 0xCBF29CE484222325, 0
    for words in pairs(n, seed):
        state, block = split(words)
        for x in compress(state, block):
            h = ((h ^ x) * 0x00000100000001B3) & M
        count += 1
    open(out_exp, "wb").write(struct.pack("<IQ", count, h))
    print("sha256f: %d pairs, fold %016x" % (count, h))


main()
