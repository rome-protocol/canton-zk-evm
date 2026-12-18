// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// The 0x81a3 claim check in ZisK (tests/leansphincs_cost/measure.sh). Input: n u8, then the claim (6,854 bytes for a well-formed one, whatever the vector holds otherwise). It runs
// `claim::verify_claim` n times (0 gives the fixed cost of the program) and commits the number of checks that accepted.
#![no_main]
ziskos::entrypoint!(main);

use core::hint::black_box;
use ostia_leansphincs::claim::verify_claim;

fn main() {
    let input = ziskos::io::read_slice();
    let (n, claim) = (input[0], &input[1..]);
    let mut accepted = 0u32;
    for _ in 0..n {
        accepted += u32::from(verify_claim(black_box(claim)));
    }
    ziskos::io::commit_slice(&accepted.to_le_bytes());
}
