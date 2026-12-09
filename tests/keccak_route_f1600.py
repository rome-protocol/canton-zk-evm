#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
# The input of guest/keccak-route/f1600, and the output it must give, worked out here with a Keccak-f[1600] written in Python (a fourth implementation, beside
# the crate's, the routed copy's and the accelerator's). The states and the fold are the guest's (see its src/main.rs).
#   keccak_route_f1600.py OUT_INPUT OUT_EXPECTED N SEED
import struct, sys

M = (1 << 64) - 1
RC = [0x0000000000000001, 0x0000000000008082, 0x800000000000808A, 0x8000000080008000, 0x000000000000808B, 0x0000000080000001, 0x8000000080008081, 0x8000000000008009,
      0x000000000000008A, 0x0000000000000088, 0x0000000080008009, 0x000000008000000A, 0x000000008000808B, 0x800000000000008B, 0x8000000000008089, 0x8000000000008003,
      0x8000000000008002, 0x8000000000000080, 0x000000000000800A, 0x800000008000000A, 0x8000000080008081, 0x8000000000008080, 0x0000000080000001, 0x8000000080008008]
ROT = [[0, 36, 3, 41, 18], [1, 44, 10, 45, 2], [62, 6, 43, 15, 61], [28, 55, 25, 21, 56], [27, 20, 39, 8, 14]]  # ROT[x][y]


def rol(v, n):
    n %= 64
    return ((v << n) | (v >> (64 - n))) & M if n else v


def keccak_f(a):
    a = list(a)
    for rnd in range(24):
        c = [a[x] ^ a[x + 5] ^ a[x + 10] ^ a[x + 15] ^ a[x + 20] for x in range(5)]
        d = [c[(x - 1) % 5] ^ rol(c[(x + 1) % 5], 1) for x in range(5)]
        for i in range(25):
            a[i] ^= d[i % 5]
        b = [0] * 25
        for x in range(5):
            for y in range(5):
                b[y + 5 * ((2 * x + 3 * y) % 5)] = rol(a[x + 5 * y], ROT[x][y])
        for y in range(5):
            for x in range(5):
                a[x + 5 * y] = b[x + 5 * y] ^ ((~b[(x + 1) % 5 + 5 * y]) & b[(x + 2) % 5 + 5 * y])
        a[0] ^= RC[rnd]
    return a


def splitmix(seed):
    s = seed
    while True:
        s = (s + 0x9E3779B97F4A7C15) & M
        z = s
        z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & M
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & M
        yield z ^ (z >> 31)


def states(n, seed):
    yield [0] * 25
    yield [M] * 25
    for bit in range(1600):
        s = [0] * 25
        s[bit // 64] = 1 << (bit % 64)
        yield s
    for bit in range(1600):
        s = [M] * 25
        s[bit // 64] &= ~(1 << (bit % 64)) & M
        yield s
    for lane in range(25):
        s = [0] * 25
        s[lane] = M
        yield s
    g = splitmix(seed)
    for _ in range(n):
        yield [next(g) for _ in range(25)]


def main():
    out_in, out_exp, n, seed = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4])
    payload = b"KRF1" + struct.pack("<IQ", n, seed)
    b = struct.pack("<Q", len(payload)) + payload
    open(out_in, "wb").write(b + bytes(-len(b) % 8))
    # the Keccak team's published value for Keccak-f[1600] on the zero state (first two lanes), so this reference is itself checked
    assert keccak_f([0] * 25)[:2] == [0xF1258F7940E1DDE7, 0x84D5CCF933C0478A]
    h, count = 0xCBF29CE484222325, 0
    for s in states(n, seed):
        for w in keccak_f(s):
            h = ((h ^ w) * 0x00000100000001B3) & M
        count += 1
    open(out_exp, "wb").write(struct.pack("<IQ", count, h))
    print("f1600: %d states, fold %016x" % (count, h))


main()
