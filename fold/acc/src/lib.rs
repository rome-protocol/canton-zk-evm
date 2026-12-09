// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The leaf's slots, the accumulator, the fold's public values, the circuit's two templates and
//! the verifier's check of a window (`fold/SPEC.md` sections 2 to 9), as a crate of its own that
//! holds only this file: `formal/` proves it (`formal/README.md`). The crate `zk-fold` depends on it
//! and re-exports it.
//!
//! Every value is a Goldilocks element held as its canonical `u64`. The hash the accumulator uses
//! is a parameter, [`Family`].

#![forbid(unsafe_code)]

use core::fmt;
use core::ops::Range;

/// Four field elements: a digest, an accumulator, or a 32-byte key as four words.
pub type Words = [u64; 4];

/// The Goldilocks prime, 2^64 - 2^32 + 1.
pub const P: u64 = 0xFFFF_FFFF_0000_0001;

/// The accumulator before the first leaf.
pub const ACC_0: Words = [0; 4];

/// The fewest leaves a window holds: ZisK's recurser always folds two proofs.
pub const MIN_LEAVES: usize = 2;

/// The free inputs each operand of a fold takes.
pub const FREE_INPUTS: usize = 4;

/// The accumulator before the proof's first leaf.
pub const ACC_IN: Range<usize> = 0..4;
/// The accumulator after its last leaf.
pub const ACC_OUT: Range<usize> = 4..8;
/// The number of its leaves.
pub const COUNT: usize = 8;
/// The leaves' program key.
pub const PROGRAM_VK: Range<usize> = 9..13;
/// The root of the release's final circuit, which the leaves were checked under.
pub const ROOT_C: Range<usize> = 13..17;
/// The outputs a fold writes; the recurser writes zeros after them.
pub const N_PUBLICS_AGG: usize = 17;

/// The 64 outputs of a proof, as ZisK's verifier reports them.
pub type Outputs = [u64; 64];

/// The number of elements one step of the accumulator hashes.
pub const STEP_INPUT: usize = 4 + 64;

/// A hash family of ZisK's STARKs, as the fold uses it (`fold/SPEC.md` section 5): the leaf hash of
/// a Merkle tree (ZisK's "linear hash"), over Goldilocks elements, giving four.
pub trait Family {
    /// The family's name as ZisK's verifier writes it (`vadcop_vk`, a proof's `hash`).
    fn name(&self) -> &'static str;

    /// The linear hash of `input`, every element canonical: four canonical elements.
    fn linear_hash(&self, input: &[u64]) -> Words;
}

/// Why a fold cannot be made, or why a fold is refused for a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The window holds fewer than two blocks.
    TooFewLeaves,
    /// The second proof does not start where the first ends.
    NotConsecutive,
    /// The proofs, or the proof and the window, have different program keys or roots.
    OtherKeys,
    /// The proof's count is not the number of the window's blocks.
    OtherCount,
    /// The proof does not start at the first accumulator.
    NotFromStart,
    /// The proof's accumulator is not the one of the window's block hashes.
    OtherBlocks,
    /// The proof has a value after its layout.
    OutsideLayout,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Refusal::TooFewLeaves => "a window holds at least two blocks",
            Refusal::NotConsecutive => "the second proof does not start where the first ends",
            Refusal::OtherKeys => "the folded proof was made for another program key or root",
            Refusal::OtherCount => "the folded proof's count is not the number of blocks",
            Refusal::NotFromStart => "the folded proof does not start at the first accumulator",
            Refusal::OtherBlocks => "the folded proof is not the fold of these block hashes",
            Refusal::OutsideLayout => "the folded proof has a value outside its layout",
        })
    }
}

/// `x` as its canonical element.
fn canonical(x: u64) -> u64 {
    if x >= P {
        x - P
    } else {
        x
    }
}

/// The sum of two elements in the field.
fn add(a: u64, b: u64) -> u64 {
    let s = u128::from(canonical(a)) + u128::from(canonical(b));
    (if s >= u128::from(P) {
        s - u128::from(P)
    } else {
        s
    }) as u64
}

/// Whether the four elements of `a` from `i` and the four of `b` from `j` are equal in the field.
fn same_at(a: &Outputs, i: usize, b: &Outputs, j: usize) -> bool {
    canonical(a[i]) == canonical(b[j])
        && canonical(a[i + 1]) == canonical(b[j + 1])
        && canonical(a[i + 2]) == canonical(b[j + 2])
        && canonical(a[i + 3]) == canonical(b[j + 3])
}

/// Whether the four elements of `a` from `i` and the four of `w` are equal in the field.
fn same_words(a: &Outputs, i: usize, w: &Words) -> bool {
    canonical(a[i]) == canonical(w[0])
        && canonical(a[i + 1]) == canonical(w[1])
        && canonical(a[i + 2]) == canonical(w[2])
        && canonical(a[i + 3]) == canonical(w[3])
}

/// Byte `j` of the 256 bytes a proof of the block with hash `block_hash` commits: `0x20`, the 32
/// bytes of the hash, then zeros.
fn leaf_byte(block_hash: &[u8; 32], j: usize) -> u64 {
    if j == 0 {
        0x20
    } else if j <= 32 {
        u64::from(block_hash[j - 1])
    } else {
        0
    }
}

/// The 64 public slots a proof of the block with hash `block_hash` carries: the byte 0x20, the 32
/// bytes of the hash and zeros, packed four bytes to a slot, little-endian.
pub fn leaf_slots(block_hash: &[u8; 32]) -> Outputs {
    let mut out = [0u64; 64];
    let mut k = 0;
    while k < 64 {
        out[k] = leaf_byte(block_hash, 4 * k)
            + 256 * leaf_byte(block_hash, 4 * k + 1)
            + 65536 * leaf_byte(block_hash, 4 * k + 2)
            + 16777216 * leaf_byte(block_hash, 4 * k + 3);
        k += 1;
    }
    out
}

/// One step of the accumulator: the linear hash of the accumulator and a leaf's 64 public slots,
/// 68 elements, each as its canonical element.
pub fn step<F: Family + ?Sized>(family: &F, acc: &Words, slots: &Outputs) -> Words {
    let mut input = [0u64; 68];
    let mut i = 0;
    while i < 68 {
        input[i] = canonical(if i < 4 { acc[i] } else { slots[i - 4] });
        i += 1;
    }
    family.linear_hash(&input)
}

/// The accumulator of the blocks whose hashes are `block_hashes`, in order.
pub fn accumulator<F: Family + ?Sized>(family: &F, block_hashes: &[[u8; 32]]) -> Words {
    let mut acc = ACC_0;
    let mut i = 0;
    while i < block_hashes.len() {
        acc = step(family, &acc, &leaf_slots(&block_hashes[i]));
        i += 1;
    }
    acc
}

/// Output `i` of a proof with these values and zeros after them.
fn output_at(
    i: usize,
    acc_in: &Words,
    acc_out: &Words,
    count: u64,
    program_vk: &Words,
    root_c: &Words,
) -> u64 {
    if i < 4 {
        acc_in[i]
    } else if i < 8 {
        acc_out[i - 4]
    } else if i == 8 {
        count
    } else if i < 13 {
        program_vk[i - 9]
    } else if i < 17 {
        root_c[i - 13]
    } else {
        0
    }
}

/// The outputs with these values and zeros after them.
pub fn outputs(
    acc_in: &Words,
    acc_out: &Words,
    count: u64,
    program_vk: &Words,
    root_c: &Words,
) -> Outputs {
    let mut out = [0u64; 64];
    let mut i = 0;
    while i < 64 {
        out[i] = output_at(i, acc_in, acc_out, count, program_vk, root_c);
        i += 1;
    }
    out
}

/// The outputs a fold of the window `block_hashes` carries. `None` for fewer than two blocks,
/// which no fold proves.
pub fn window_outputs<F: Family + ?Sized>(
    family: &F,
    block_hashes: &[[u8; 32]],
    program_vk: &Words,
    root_c: &Words,
) -> Option<Outputs> {
    if block_hashes.len() >= MIN_LEAVES {
        let acc = accumulator(family, block_hashes);
        Some(outputs(
            &ACC_0,
            &acc,
            block_hashes.len() as u64,
            program_vk,
            root_c,
        ))
    } else {
        None
    }
}

/// The circuit's `NormalizePublics`: a leaf with these public slots, given the accumulator before
/// it as its free input, as a window of one. It is a function of any 64 field elements and
/// refuses nothing: the recurser computes it for a fold's outputs too, and uses it for a leaf only.
pub fn normalize<F: Family + ?Sized>(
    family: &F,
    publics: &Outputs,
    acc_in: &Words,
    program_vk: &Words,
    root_c: &Words,
) -> Outputs {
    let acc_in = [
        canonical(acc_in[0]),
        canonical(acc_in[1]),
        canonical(acc_in[2]),
        canonical(acc_in[3]),
    ];
    outputs(
        &acc_in,
        &step(family, &acc_in, publics),
        1,
        program_vk,
        root_c,
    )
}

/// The circuit's `AggregatePublics`: `a` then `b`, each a normalized leaf or the outputs of a
/// fold, as one. It hashes nothing. The free inputs are not used.
pub fn aggregate(a: &Outputs, b: &Outputs) -> Result<Outputs, Refusal> {
    if !same_at(a, 4, b, 0) {
        return Err(Refusal::NotConsecutive);
    }
    if !same_at(a, 9, b, 9) || !same_at(a, 13, b, 13) {
        return Err(Refusal::OtherKeys);
    }
    Ok(outputs(
        &words(a, 0),
        &words(b, 4),
        add(a[8], b[8]),
        &words(a, 9),
        &words(a, 13),
    ))
}

/// Four outputs from `at` as canonical elements.
fn words(o: &Outputs, at: usize) -> Words {
    [
        canonical(o[at]),
        canonical(o[at + 1]),
        canonical(o[at + 2]),
        canonical(o[at + 3]),
    ]
}

/// Whether outputs 17 to 63 are all zero in the field.
fn tail_is_zero(o: &Outputs) -> bool {
    let mut i = 17;
    while i < 64 {
        if canonical(o[i]) != 0 {
            return false;
        }
        i += 1;
    }
    true
}

/// What a verifier checks of the outputs of a folded proof, once the proof has verified as a fold
/// under the fold root of the range that covers the window: that they are the fold of the window
/// `block_hashes` under `program_vk` and `root_c`.
pub fn check_window<F: Family + ?Sized>(
    family: &F,
    outputs: &Outputs,
    block_hashes: &[[u8; 32]],
    program_vk: &Words,
    root_c: &Words,
) -> Result<(), Refusal> {
    if block_hashes.len() < MIN_LEAVES {
        return Err(Refusal::TooFewLeaves);
    }
    if !tail_is_zero(outputs) {
        return Err(Refusal::OutsideLayout);
    }
    if !same_words(outputs, 9, program_vk) || !same_words(outputs, 13, root_c) {
        return Err(Refusal::OtherKeys);
    }
    if canonical(outputs[8]) != block_hashes.len() as u64 {
        return Err(Refusal::OtherCount);
    }
    if !same_words(outputs, 0, &ACC_0) {
        return Err(Refusal::NotFromStart);
    }
    if !same_words(outputs, 4, &accumulator(family, block_hashes)) {
        return Err(Refusal::OtherBlocks);
    }
    Ok(())
}
