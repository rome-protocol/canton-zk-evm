// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The leaf's slots, the keys as words, the accumulator, the fold's public values, the circuit's
//! two templates and the verifier's check of a window (`SPEC.md` sections 2 to 9).

use core::fmt;
use core::ops::Range;

use crate::Family;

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

/// Whether two runs of elements are equal in the field.
fn same(a: &[u64], b: &[u64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| canonical(x) == canonical(y))
}

/// A 32-byte key (a program key, a final-circuit root or a fold root, as the sidecar's lines
/// write them) as four words, each the big-endian `u64` of 8 bytes in order. `None` when a word
/// is not below `P`, so the key has no field form.
pub fn key_words(bytes: &[u8; 32]) -> Option<Words> {
    let words: Words =
        core::array::from_fn(|i| u64::from_be_bytes(bytes[8 * i..8 * i + 8].try_into().unwrap()));
    words.iter().all(|&w| w < P).then_some(words)
}

/// The 32 bytes of a key given as four words.
pub fn key_bytes(words: &Words) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (chunk, w) in out.chunks_mut(8).zip(words) {
        chunk.copy_from_slice(&w.to_be_bytes());
    }
    out
}

/// The 64 public slots a proof of the block with hash `block_hash` carries: the byte 0x20, the 32
/// bytes of the hash and zeros, packed four bytes to a slot, little-endian.
pub fn leaf_slots(block_hash: &[u8; 32]) -> Outputs {
    let mut bytes = [0u8; 4 * 64];
    bytes[0] = 0x20;
    bytes[1..33].copy_from_slice(block_hash);
    core::array::from_fn(|k| {
        u64::from(u32::from_le_bytes(
            bytes[4 * k..4 * k + 4].try_into().unwrap(),
        ))
    })
}

/// One step of the accumulator: the linear hash of the accumulator and a leaf's 64 public slots.
pub fn step(family: &dyn Family, acc: &Words, slots: &Outputs) -> Words {
    let mut input = [0u64; STEP_INPUT];
    input[..4].copy_from_slice(acc);
    input[4..].copy_from_slice(slots);
    for x in &mut input {
        *x = canonical(*x);
    }
    family.linear_hash(&input)
}

/// The accumulators of the blocks whose hashes are `block_hashes`: `acc_0` to `acc_n`.
pub fn prefixes(family: &dyn Family, block_hashes: &[[u8; 32]]) -> Vec<Words> {
    let mut out = Vec::with_capacity(block_hashes.len() + 1);
    out.push(ACC_0);
    for h in block_hashes {
        let next = step(family, out.last().unwrap(), &leaf_slots(h));
        out.push(next);
    }
    out
}

/// The accumulator of the blocks whose hashes are `block_hashes`, in order.
pub fn accumulator(family: &dyn Family, block_hashes: &[[u8; 32]]) -> Words {
    *prefixes(family, block_hashes).last().unwrap()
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
    out[ACC_IN].copy_from_slice(acc_in);
    out[ACC_OUT].copy_from_slice(acc_out);
    out[COUNT] = count;
    out[PROGRAM_VK].copy_from_slice(program_vk);
    out[ROOT_C].copy_from_slice(root_c);
    out
}

/// The outputs a fold of the window `block_hashes` carries. `None` for fewer than two blocks,
/// which no fold proves.
pub fn window_outputs(
    family: &dyn Family,
    block_hashes: &[[u8; 32]],
    program_vk: &Words,
    root_c: &Words,
) -> Option<Outputs> {
    (block_hashes.len() >= MIN_LEAVES).then(|| {
        let acc = accumulator(family, block_hashes);
        outputs(&ACC_0, &acc, block_hashes.len() as u64, program_vk, root_c)
    })
}

/// The circuit's `NormalizePublics`: a leaf with these public slots, given the accumulator before
/// it as its free input, as a window of one. It is a function of any 64 field elements and
/// refuses nothing: the recurser computes it for a fold's outputs too, and uses it for a leaf only.
pub fn normalize(
    family: &dyn Family,
    publics: &Outputs,
    acc_in: &Words,
    program_vk: &Words,
    root_c: &Words,
) -> Outputs {
    let acc_in = acc_in.map(canonical);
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
    if !same(&a[ACC_OUT], &b[ACC_IN]) {
        return Err(Refusal::NotConsecutive);
    }
    if !same(&a[PROGRAM_VK], &b[PROGRAM_VK]) || !same(&a[ROOT_C], &b[ROOT_C]) {
        return Err(Refusal::OtherKeys);
    }
    Ok(outputs(
        &words(a, ACC_IN),
        &words(b, ACC_OUT),
        add(a[COUNT], b[COUNT]),
        &words(a, PROGRAM_VK),
        &words(a, ROOT_C),
    ))
}

/// Four outputs as canonical elements.
fn words(o: &Outputs, at: Range<usize>) -> Words {
    core::array::from_fn(|i| canonical(o[at.start + i]))
}

/// What a verifier checks of the outputs of a folded proof, once the proof has verified as a fold
/// under the fold root of the range that covers the window: that they are the fold of the window
/// `block_hashes` under `program_vk` and `root_c`.
pub fn check_window(
    family: &dyn Family,
    outputs: &Outputs,
    block_hashes: &[[u8; 32]],
    program_vk: &Words,
    root_c: &Words,
) -> Result<(), Refusal> {
    if block_hashes.len() < MIN_LEAVES {
        return Err(Refusal::TooFewLeaves);
    }
    if outputs[N_PUBLICS_AGG..].iter().any(|&x| canonical(x) != 0) {
        return Err(Refusal::OutsideLayout);
    }
    if !same(&outputs[PROGRAM_VK], program_vk) || !same(&outputs[ROOT_C], root_c) {
        return Err(Refusal::OtherKeys);
    }
    if canonical(outputs[COUNT]) != block_hashes.len() as u64 {
        return Err(Refusal::OtherCount);
    }
    if !same(&outputs[ACC_IN], &ACC_0) {
        return Err(Refusal::NotFromStart);
    }
    if !same(&outputs[ACC_OUT], &accumulator(family, block_hashes)) {
        return Err(Refusal::OtherBlocks);
    }
    Ok(())
}
