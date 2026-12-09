// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The leaf's slots, the accumulator, the fold's public values and the checks behave as they did
//! before they moved into the crate `zk-fold-acc` (`acc/src/lib.rs`), which `formal/` proves.
//! `old_*` are those functions as they were written then (iterators, closures, `core::array::from_fn`,
//! a `&dyn Family`), kept here as the reference; a large generated family of inputs, with the edges of
//! the field, must give the same answer from the code in use, the same refusal included, over BLAKE3
//! and over the stand-in family.

mod common;

use common::*;
use core::ops::Range;
use zk_fold::*;

const OLD_ACC_IN: Range<usize> = 0..4;
const OLD_ACC_OUT: Range<usize> = 4..8;
const OLD_COUNT: usize = 8;
const OLD_PROGRAM_VK: Range<usize> = 9..13;
const OLD_ROOT_C: Range<usize> = 13..17;
const OLD_N_PUBLICS_AGG: usize = 17;
const OLD_STEP_INPUT: usize = 4 + 64;

fn old_canonical(x: u64) -> u64 {
    if x >= P {
        x - P
    } else {
        x
    }
}

fn old_add(a: u64, b: u64) -> u64 {
    let s = u128::from(old_canonical(a)) + u128::from(old_canonical(b));
    (if s >= u128::from(P) {
        s - u128::from(P)
    } else {
        s
    }) as u64
}

fn old_same(a: &[u64], b: &[u64]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(&x, &y)| old_canonical(x) == old_canonical(y))
}

fn old_leaf_slots(block_hash: &[u8; 32]) -> Outputs {
    let mut bytes = [0u8; 4 * 64];
    bytes[0] = 0x20;
    bytes[1..33].copy_from_slice(block_hash);
    core::array::from_fn(|k| {
        u64::from(u32::from_le_bytes(
            bytes[4 * k..4 * k + 4].try_into().unwrap(),
        ))
    })
}

fn old_step(family: &dyn Family, acc: &Words, slots: &Outputs) -> Words {
    let mut input = [0u64; OLD_STEP_INPUT];
    input[..4].copy_from_slice(acc);
    input[4..].copy_from_slice(slots);
    for x in &mut input {
        *x = old_canonical(*x);
    }
    family.linear_hash(&input)
}

fn old_prefixes(family: &dyn Family, block_hashes: &[[u8; 32]]) -> Vec<Words> {
    let mut out = Vec::with_capacity(block_hashes.len() + 1);
    out.push(ACC_0);
    for h in block_hashes {
        let next = old_step(family, out.last().unwrap(), &old_leaf_slots(h));
        out.push(next);
    }
    out
}

fn old_accumulator(family: &dyn Family, block_hashes: &[[u8; 32]]) -> Words {
    *old_prefixes(family, block_hashes).last().unwrap()
}

fn old_outputs(
    acc_in: &Words,
    acc_out: &Words,
    count: u64,
    program_vk: &Words,
    root_c: &Words,
) -> Outputs {
    let mut out = [0u64; 64];
    out[OLD_ACC_IN].copy_from_slice(acc_in);
    out[OLD_ACC_OUT].copy_from_slice(acc_out);
    out[OLD_COUNT] = count;
    out[OLD_PROGRAM_VK].copy_from_slice(program_vk);
    out[OLD_ROOT_C].copy_from_slice(root_c);
    out
}

fn old_window_outputs(
    family: &dyn Family,
    block_hashes: &[[u8; 32]],
    program_vk: &Words,
    root_c: &Words,
) -> Option<Outputs> {
    (block_hashes.len() >= MIN_LEAVES).then(|| {
        let acc = old_accumulator(family, block_hashes);
        old_outputs(&ACC_0, &acc, block_hashes.len() as u64, program_vk, root_c)
    })
}

fn old_normalize(
    family: &dyn Family,
    publics: &Outputs,
    acc_in: &Words,
    program_vk: &Words,
    root_c: &Words,
) -> Outputs {
    let acc_in = acc_in.map(old_canonical);
    old_outputs(
        &acc_in,
        &old_step(family, &acc_in, publics),
        1,
        program_vk,
        root_c,
    )
}

fn old_words(o: &Outputs, at: Range<usize>) -> Words {
    core::array::from_fn(|i| old_canonical(o[at.start + i]))
}

fn old_aggregate(a: &Outputs, b: &Outputs) -> Result<Outputs, Refusal> {
    if !old_same(&a[OLD_ACC_OUT], &b[OLD_ACC_IN]) {
        return Err(Refusal::NotConsecutive);
    }
    if !old_same(&a[OLD_PROGRAM_VK], &b[OLD_PROGRAM_VK])
        || !old_same(&a[OLD_ROOT_C], &b[OLD_ROOT_C])
    {
        return Err(Refusal::OtherKeys);
    }
    Ok(old_outputs(
        &old_words(a, OLD_ACC_IN),
        &old_words(b, OLD_ACC_OUT),
        old_add(a[OLD_COUNT], b[OLD_COUNT]),
        &old_words(a, OLD_PROGRAM_VK),
        &old_words(a, OLD_ROOT_C),
    ))
}

fn old_check_window(
    family: &dyn Family,
    outputs: &Outputs,
    block_hashes: &[[u8; 32]],
    program_vk: &Words,
    root_c: &Words,
) -> Result<(), Refusal> {
    if block_hashes.len() < MIN_LEAVES {
        return Err(Refusal::TooFewLeaves);
    }
    if outputs[OLD_N_PUBLICS_AGG..]
        .iter()
        .any(|&x| old_canonical(x) != 0)
    {
        return Err(Refusal::OutsideLayout);
    }
    if !old_same(&outputs[OLD_PROGRAM_VK], program_vk) || !old_same(&outputs[OLD_ROOT_C], root_c) {
        return Err(Refusal::OtherKeys);
    }
    if old_canonical(outputs[OLD_COUNT]) != block_hashes.len() as u64 {
        return Err(Refusal::OtherCount);
    }
    if !old_same(&outputs[OLD_ACC_IN], &ACC_0) {
        return Err(Refusal::NotFromStart);
    }
    if !old_same(
        &outputs[OLD_ACC_OUT],
        &old_accumulator(family, block_hashes),
    ) {
        return Err(Refusal::OtherBlocks);
    }
    Ok(())
}

/// A fixed generator (SplitMix64), so that a failure names its case and runs again.
struct Gen(u64);

impl Gen {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    /// An element: the edges of the field and of `u64`, or any value.
    fn value(&mut self) -> u64 {
        const EDGES: [u64; 14] = [
            0,
            1,
            2,
            255,
            256,
            u32::MAX as u64,
            u32::MAX as u64 + 1,
            P - 2,
            P - 1,
            P,
            P + 1,
            P + 2,
            u64::MAX - 1,
            u64::MAX,
        ];
        if self.below(3) == 0 {
            EDGES[self.below(EDGES.len() as u64) as usize]
        } else {
            self.next()
        }
    }
    fn words(&mut self) -> Words {
        core::array::from_fn(|_| self.value())
    }
    fn outputs(&mut self) -> Outputs {
        core::array::from_fn(|_| self.value())
    }
    fn hash(&mut self) -> [u8; 32] {
        match self.below(6) {
            0 => [0; 32],
            1 => [0xff; 32],
            2 => {
                let mut h = [0u8; 32];
                h[self.below(32) as usize] = self.next() as u8;
                h
            }
            _ => core::array::from_fn(|_| self.next() as u8),
        }
    }
    fn window(&mut self) -> Vec<[u8; 32]> {
        let n = self.below(10) as usize;
        (0..n).map(|_| self.hash()).collect()
    }
}

/// `x`, or `x` moved by `p` where the field allows it, or another value: a word that is the same
/// in the field, or one that is not.
fn nudge(g: &mut Gen, x: u64) -> u64 {
    match g.below(5) {
        0 => x,
        1 if x < u64::MAX - P => x + P,
        2 if x >= P => x - P,
        3 => x.wrapping_add(1),
        _ => g.value(),
    }
}

const CASES: usize = 3000;

fn run(family: &dyn Family, seed: u64) {
    let mut g = Gen(seed);
    for case in 0..CASES {
        let h = g.hash();
        assert_eq!(leaf_slots(&h), old_leaf_slots(&h), "leaf_slots {case}");

        let (acc, slots) = (g.words(), g.outputs());
        assert_eq!(
            step(family, &acc, &slots),
            old_step(family, &acc, &slots),
            "step {case}"
        );

        let w = g.window();
        assert_eq!(
            accumulator(family, &w),
            old_accumulator(family, &w),
            "accumulator {case}"
        );
        assert_eq!(
            prefixes(family, &w),
            old_prefixes(family, &w),
            "prefixes {case}"
        );
        let (vk, root) = (g.words(), g.words());
        assert_eq!(
            window_outputs(family, &w, &vk, &root),
            old_window_outputs(family, &w, &vk, &root),
            "window_outputs {case}"
        );

        let (count, ai, ao) = (g.value(), g.words(), g.words());
        assert_eq!(
            outputs(&ai, &ao, count, &vk, &root),
            old_outputs(&ai, &ao, count, &vk, &root),
            "outputs {case}"
        );
        let (publics, free) = (g.outputs(), g.words());
        assert_eq!(
            normalize(family, &publics, &free, &vk, &root),
            old_normalize(family, &publics, &free, &vk, &root),
            "normalize {case}"
        );

        // aggregate: arbitrary pairs, and pairs that join, with every part of the join nudged.
        let (a, mut b) = (g.outputs(), g.outputs());
        assert_eq!(aggregate(&a, &b), old_aggregate(&a, &b), "aggregate {case}");
        for i in 0..4 {
            b[i] = nudge(&mut g, a[4 + i]);
            b[9 + i] = nudge(&mut g, a[9 + i]);
            b[13 + i] = nudge(&mut g, a[13 + i]);
        }
        assert_eq!(
            aggregate(&a, &b),
            old_aggregate(&a, &b),
            "aggregate joined {case}"
        );

        // check_window: the window's own outputs, then one part changed at a time.
        let n = 2 + g.below(7) as usize;
        let w: Vec<[u8; 32]> = (0..n).map(|_| g.hash()).collect();
        let mut o = window_outputs(family, &w, &vk, &root).unwrap();
        assert_eq!(
            check_window(family, &o, &w, &vk, &root),
            old_check_window(family, &o, &w, &vk, &root),
            "check_window own {case}"
        );
        assert_eq!(check_window(family, &o, &w, &vk, &root), Ok(()));
        for _ in 0..3 {
            let at = g.below(64) as usize;
            o[at] = nudge(&mut g, o[at]);
        }
        let (mut vk2, mut root2) = (vk, root);
        if g.below(4) == 0 {
            let i = g.below(4) as usize;
            vk2[i] = nudge(&mut g, vk2[i]);
            root2[i] = nudge(&mut g, root2[i]);
        }
        let w2: Vec<[u8; 32]> = if g.below(5) == 0 {
            w[..g.below(n as u64 + 1) as usize].to_vec()
        } else {
            w.clone()
        };
        assert_eq!(
            check_window(family, &o, &w2, &vk2, &root2),
            old_check_window(family, &o, &w2, &vk2, &root2),
            "check_window changed {case}"
        );
        // an arbitrary output as well
        let o2 = g.outputs();
        assert_eq!(
            check_window(family, &o2, &w, &vk, &root),
            old_check_window(family, &o2, &w, &vk, &root),
            "check_window arbitrary {case}"
        );
    }
}

#[test]
fn the_code_in_use_gives_the_old_answers_over_blake3() {
    run(zk_fold::family::FIXED, 1);
}

#[test]
fn the_code_in_use_gives_the_old_answers_over_the_stand_in() {
    run(&StandIn, 2);
}

#[test]
fn the_refusal_texts_and_the_positions_are_as_they_were() {
    assert_eq!(ACC_IN, OLD_ACC_IN);
    assert_eq!(ACC_OUT, OLD_ACC_OUT);
    assert_eq!(COUNT, OLD_COUNT);
    assert_eq!(PROGRAM_VK, OLD_PROGRAM_VK);
    assert_eq!(ROOT_C, OLD_ROOT_C);
    assert_eq!(N_PUBLICS_AGG, OLD_N_PUBLICS_AGG);
    assert_eq!(STEP_INPUT, OLD_STEP_INPUT);
    assert_eq!(
        Refusal::TooFewLeaves.to_string(),
        "a window holds at least two blocks"
    );
    assert_eq!(
        Refusal::OutsideLayout.to_string(),
        "the folded proof has a value outside its layout"
    );
}
