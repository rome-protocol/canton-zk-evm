// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
pragma circom 2.1.0;
pragma custom_templates;

// One step of the accumulator (fold/SPEC.md section 6) with the circom library's own LinearHash of
// the BLAKE3 family, unmodified, called as ZisK's recurser hash example calls it: the accumulator
// and a leaf's 64 public slots in, four out.
include "hash/blake3/linearhash.circom";

template Step() {
    signal input prev[4];
    signal input slots[64];
    signal output next[4];

    component h = LinearHash(68, 2, 1);
    for (var i = 0; i < 4; i++) {
        h.in[i][0] <== prev[i];
    }
    for (var i = 0; i < 64; i++) {
        h.in[4 + i][0] <== slots[i];
    }
    next <== h.out;
}

component main = Step();
