// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Which key a proof is accepted under: the decisions that pin a proof to a listed key and a key to
//! a range of blocks, with no input or output of their own.
//!
//! The list of keys (`Key`), whether a list is acceptable (`check_keys`, which `Config::with_keys`
//! runs), which listed key a proof's program key and root name (`pinned`, `select_fold`), whether
//! that key belongs to the block (`range_check`) and what a proof's first public value says it is
//! (`leaf_gate`, `fold_gate`).
//!
//! The file uses `core` only: no allocation, no iterator adapter, no closure, no `crate::` path,
//! no string. That is on purpose. `formal/` translates this very file to Lean with Charon and
//! Aeneas and proves what the sidecar relies on (`formal/README.md`), so it must stay in this plain
//! form, and a change to it fails `tests/static.sh` until the proof is redone.

/// The most keys one sidecar lists: a PLONK range, a STARK range and a fold range for each of the
/// program switches a chain goes through, with room to spare.
pub const MAX_KEYS: usize = 8;

/// The ZisK release a chain's proofs were made with. It picks the verifying key the proof is
/// checked under. There is no default: a deployment names its release (a missing release is an
/// error, not a guess).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Release {
    V1_3_1,
    V1_3_2,
    V1_4_0,
}

/// What a key's proofs are: a block proved with the wrapped PLONK proof, a block proved with a
/// STARK, or a window of blocks proved by a folded STARK. The first two are the leaf kinds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// The wrapped PLONK proof, checked by `verify` and `verify2`.
    Plonk,
    /// A STARK of one block, checked by `verify3`.
    Stark,
    /// A folded STARK of a window of blocks, under the fold circuit's root.
    Fold {
        /// The verifying key of the fold circuit.
        fold_root: [u8; 32],
    },
}

/// The kind of a key without a fold root: what `Config::keys_of` and `covered_by` select by.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    Plonk,
    Stark,
    Fold,
}

/// One program the sidecar accepts proofs of: its key, the root of the ZisK release's final
/// circuit, the release, and the blocks it is valid for. The release picks the PLONK key the proof
/// is checked under; the program key and root are the pins the proof must carry. A key valid for
/// all blocks (the default) is accepted whatever the block's number; one with a range is accepted
/// only for the blocks in it, so a program switch at block N lists the old key `..N` and the new
/// one `N..`, and a block proven under the key that does not belong to its number is refused.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Key {
    /// The key of the program whose proofs are accepted.
    pub program_vk: [u8; 32],
    /// The root of the ZisK release's final circuit.
    pub root_c: [u8; 32],
    /// The ZisK release the proofs are made with.
    pub release: Release,
    /// What the proofs are: PLONK (the default), STARK or a fold.
    pub kind: Kind,
    /// The first block number the key is valid for.
    pub first_block: u64,
    /// The block number the key is no longer valid from (exclusive); none means it has no end.
    pub until_block: Option<u64>,
}

impl Key {
    /// Whether the key names a block range.
    pub fn has_range(&self) -> bool {
        self.first_block != 0 || self.until_block.is_some()
    }

    /// Whether the key is a leaf kind (PLONK or STARK).
    pub fn is_leaf(&self) -> bool {
        !matches!(self.kind, Kind::Fold { .. })
    }

    /// Whether the key is valid for block `number`.
    pub fn covers(&self, number: u64) -> bool {
        number >= self.first_block
            && match self.until_block {
                None => true,
                Some(u) => number < u,
            }
    }
}

/// Whether two 32-byte values are equal.
fn same32(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut i = 0;
    while i < 32 && a[i] == b[i] {
        i += 1;
    }
    i == 32
}

/// Whether two kinds are equal (a fold kind by its fold root too).
fn same_kind(a: &Kind, b: &Kind) -> bool {
    match (a, b) {
        (Kind::Plonk, Kind::Plonk) | (Kind::Stark, Kind::Stark) => true,
        (Kind::Fold { fold_root: x }, Kind::Fold { fold_root: y }) => same32(x, y),
        _ => false,
    }
}

/// Whether the key is of the class (a fold key whatever its fold root).
fn in_class(k: &Key, class: Class) -> bool {
    matches!(
        (&k.kind, class),
        (Kind::Plonk, Class::Plonk)
            | (Kind::Stark, Class::Stark)
            | (Kind::Fold { .. }, Class::Fold)
    )
}

// The loops of this file are written in one form, so that the Lean translation has no early exit
// to deal with: a counter runs up to the first place that fits, or to the end of the list, and the
// caller reads what it stopped at.

/// Whether a listed key of the class covers block `number`.
pub fn covered_by(keys: &[Key], class: Class, number: u64) -> bool {
    let mut i = 0;
    while i < keys.len() && !(in_class(&keys[i], class) && keys[i].covers(number)) {
        i += 1;
    }
    i < keys.len()
}

/// Whether the key is of the class and carries the program key and root.
fn carries(k: &Key, class: Class, vk: &[u8; 32], root: &[u8; 32]) -> bool {
    in_class(k, class) && same32(&k.program_vk, vk) && same32(&k.root_c, root)
}

/// The index of the first listed key of the class whose program key and root are the two given,
/// if there is one. A proof is accepted under a key of its kind that carries its pins, and under
/// no other.
pub fn pinned(keys: &[Key], class: Class, vk: &[u8; 32], root: &[u8; 32]) -> Option<usize> {
    let mut i = 0;
    while i < keys.len() && !carries(&keys[i], class, vk, root) {
        i += 1;
    }
    if i < keys.len() {
        Some(i)
    } else {
        None
    }
}

/// What the block's number says about the key a proof was accepted under.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RangeVerdict {
    /// The key covers the block.
    Covered,
    /// The key does not, and a key of the other class does: the proof is of the wrong kind for
    /// the block.
    InOther,
    /// No key of either class covers it, or the key does not and no key of the other class does.
    NotValid,
}

/// Whether `key` (the key a proof was accepted under) is the one that belongs to block `number`.
/// `other` is the class whose range the refusal names when the block lies there.
pub fn range_check(keys: &[Key], key: &Key, other: Class, number: u64) -> RangeVerdict {
    if key.covers(number) {
        RangeVerdict::Covered
    } else if covered_by(keys, other, number) {
        RangeVerdict::InOther
    } else {
        RangeVerdict::NotValid
    }
}

/// Why no fold key takes a window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FoldRefusal {
    /// No fold key with the window's fold root, program key and root covers its first block.
    NoKey,
    /// The key that covers the first block does not cover the last.
    CrossesSwitch,
}

/// Whether the key is a fold key with this fold root that carries the program key and root.
fn takes_fold(k: &Key, fold_root: &[u8; 32], vk: &[u8; 32], root: &[u8; 32]) -> bool {
    let this_fold = match &k.kind {
        Kind::Fold { fold_root: r } => same32(r, fold_root),
        _ => false,
    };
    this_fold && same32(&k.program_vk, vk) && same32(&k.root_c, root)
}

/// The index of the fold key that takes the window of blocks `first..=last` under the given fold
/// root, program key and root: the first listed fold key with those three that covers `first`,
/// which must cover `last` too.
pub fn select_fold(
    keys: &[Key],
    fold_root: &[u8; 32],
    vk: &[u8; 32],
    root: &[u8; 32],
    first: u64,
    last: u64,
) -> Result<usize, FoldRefusal> {
    let mut i = 0;
    while i < keys.len() && !(takes_fold(&keys[i], fold_root, vk, root) && keys[i].covers(first)) {
        i += 1;
    }
    if i >= keys.len() {
        Err(FoldRefusal::NoKey)
    } else if keys[i].covers(last) {
        Ok(i)
    } else {
        Err(FoldRefusal::CrossesSwitch)
    }
}

/// What `Config::with_keys` found wrong with a list: the rule it breaks and the entries involved,
/// by their place in the list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KeysError {
    /// The list is empty.
    Empty,
    /// The list has more than `MAX_KEYS` entries.
    TooMany,
    /// A STARK or fold entry names a release other than 1.4.0.
    NotStarkRelease(usize),
    /// An entry has the program key and kind of an earlier one.
    Duplicate(usize),
    /// An entry has no range, in a list that gives every entry one.
    NoRange(usize),
    /// The ranges of two entries of the same group (the leaf kinds, or the fold keys) overlap.
    Overlap(usize, usize),
    /// A fold entry's range is not inside one STARK range with the same program key and root.
    FoldOutside(usize),
}

/// Whether the blocks from `first` on reach before the end `until` (none is no end).
fn before_end(first: u64, until: Option<u64>) -> bool {
    match until {
        None => true,
        Some(u) => first < u,
    }
}

/// Whether the ranges `[first, until)` of the two keys have a block in common, as far as the ends
/// and starts go; an open end is no end. (A range with `until <= first` is empty and covers no
/// block, but is still compared by its ends.)
fn overlap(a: &Key, b: &Key) -> bool {
    before_end(a.first_block, b.until_block) && before_end(b.first_block, a.until_block)
}

/// Whether the end `f` is no later than the end `s` (none is no end).
fn ends_within(f: Option<u64>, s: Option<u64>) -> bool {
    match (f, s) {
        (_, None) => true,
        (None, Some(_)) => false,
        (Some(a), Some(b)) => a <= b,
    }
}

/// Whether an earlier entry than `i` has the program key and kind of entry `i`.
fn has_earlier_twin(keys: &[Key], i: usize) -> bool {
    let mut j = 0;
    while j < i
        && !(same32(&keys[j].program_vk, &keys[i].program_vk)
            && same_kind(&keys[j].kind, &keys[i].kind))
    {
        j += 1;
    }
    j < i
}

/// What is wrong with entry `i` by itself or against the entries before it: a STARK or fold kind
/// under a release other than 1.4.0, or the program key and kind of an earlier entry.
fn entry_error(keys: &[Key], i: usize) -> Option<KeysError> {
    if !matches!(keys[i].kind, Kind::Plonk) && !matches!(keys[i].release, Release::V1_4_0) {
        Some(KeysError::NotStarkRelease(i))
    } else if has_earlier_twin(keys, i) {
        Some(KeysError::Duplicate(i))
    } else {
        None
    }
}

/// A STARK or fold entry is under release 1.4.0, and an entry is unique by its program key and
/// kind (a fold's kind includes its fold root).
fn check_entries(keys: &[Key]) -> Result<(), KeysError> {
    let mut i = 0;
    while i < keys.len() && entry_error(keys, i).is_none() {
        i += 1;
    }
    if i < keys.len() {
        if let Some(error) = entry_error(keys, i) {
            return Err(error);
        }
    }
    Ok(())
}

/// Whether some entry is of the class.
fn any_in_class(keys: &[Key], class: Class) -> bool {
    let mut i = 0;
    while i < keys.len() && !in_class(&keys[i], class) {
        i += 1;
    }
    i < keys.len()
}

/// The first entry without a range, or the length of the list.
fn first_unranged(keys: &[Key]) -> usize {
    let mut i = 0;
    while i < keys.len() && keys[i].has_range() {
        i += 1;
    }
    i
}

/// A list that mixes the PLONK and STARK kinds, or has a fold entry, gives every entry a range.
fn check_ranges(keys: &[Key]) -> Result<(), KeysError> {
    let fold = any_in_class(keys, Class::Fold);
    let plonk = any_in_class(keys, Class::Plonk);
    let stark = any_in_class(keys, Class::Stark);
    if fold | (plonk & stark) {
        let i = first_unranged(keys);
        if i < keys.len() {
            return Err(KeysError::NoRange(i));
        }
    }
    Ok(())
}

/// Whether some entry of the group (the leaf kinds if `leaf`, else the fold keys) has a range.
fn any_ranged_in_group(keys: &[Key], leaf: bool) -> bool {
    let mut i = 0;
    while i < keys.len() && !(keys[i].is_leaf() == leaf && keys[i].has_range()) {
        i += 1;
    }
    i < keys.len()
}

/// The first entry before `j`, in the group of entry `j`, whose range overlaps entry `j`'s; `j`
/// itself if there is none.
fn first_overlap_before(keys: &[Key], j: usize) -> usize {
    let mut i = 0;
    while i < j && !(keys[i].is_leaf() == keys[j].is_leaf() && overlap(&keys[i], &keys[j])) {
        i += 1;
    }
    i
}

/// Among the leaf entries, and among the fold entries (`leaf` says which group), no two ranges
/// overlap; an entry without a range counts as every block. A group in which no entry has a range
/// is not compared: that is a list of one leaf kind, each entry valid for every block.
fn check_overlap(keys: &[Key], leaf: bool) -> Result<(), KeysError> {
    if !any_ranged_in_group(keys, leaf) {
        return Ok(());
    }
    let mut j = 0;
    while j < keys.len() && !(keys[j].is_leaf() == leaf && first_overlap_before(keys, j) < j) {
        j += 1;
    }
    if j < keys.len() {
        return Err(KeysError::Overlap(first_overlap_before(keys, j), j));
    }
    Ok(())
}

/// Whether the range of the fold entry `f` lies inside the range of the STARK entry `s`, which
/// has the same program key and root.
fn holds_fold(s: &Key, f: &Key) -> bool {
    matches!(s.kind, Kind::Stark)
        && same32(&s.program_vk, &f.program_vk)
        && same32(&s.root_c, &f.root_c)
        && s.first_block <= f.first_block
        && ends_within(f.until_block, s.until_block)
}

/// Whether some STARK entry holds the fold entry `f`.
fn is_held(keys: &[Key], f: &Key) -> bool {
    let mut i = 0;
    while i < keys.len() && !holds_fold(&keys[i], f) {
        i += 1;
    }
    i < keys.len()
}

/// Every fold entry's range lies inside one STARK entry's range, with the same program key and
/// root.
fn check_fold_inside(keys: &[Key]) -> Result<(), KeysError> {
    let mut j = 0;
    while j < keys.len() && (keys[j].is_leaf() || is_held(keys, &keys[j])) {
        j += 1;
    }
    if j < keys.len() {
        return Err(KeysError::FoldOutside(j));
    }
    Ok(())
}

/// Whether a list of keys is acceptable, and the first rule it breaks if not. It is refused when
/// empty or longer than `MAX_KEYS`, and by these rules, checked in this order:
///
/// 1. An entry is unique by its program key, its kind and, for a fold, its fold root: the same
///    program key may be listed once as a PLONK key, once as a STARK key and once per fold
///    root as a fold key. A STARK or a fold key is checked by ZisK 1.4.0.
/// 2. A list that mixes the PLONK and STARK kinds, or has a fold key, gives every entry a range.
/// 3. The leaf kinds (PLONK and STARK) may not overlap each other, whatever the program key,
///    and fold ranges may not overlap each other. A key without a range counts as every block.
///    A list of one leaf kind in which no entry has a range is every key valid for every block,
///    which is how a sidecar is started before a switch.
/// 4. A fold key's range lies inside one STARK range with the same program key and root.
pub fn check_keys(keys: &[Key]) -> Result<(), KeysError> {
    if keys.is_empty() {
        return Err(KeysError::Empty);
    }
    if keys.len() > MAX_KEYS {
        return Err(KeysError::TooMany);
    }
    // Each rule in turn; the first that is broken is the answer (a `match` per rule, as no `?` is
    // used in this file).
    match check_entries(keys) {
        Ok(()) => {}
        Err(error) => return Err(error),
    }
    match check_ranges(keys) {
        Ok(()) => {}
        Err(error) => return Err(error),
    }
    match check_overlap(keys, true) {
        Ok(()) => {}
        Err(error) => return Err(error),
    }
    match check_overlap(keys, false) {
        Ok(()) => {}
        Err(error) => return Err(error),
    }
    check_fold_inside(keys)
}

/// What a proof's first public value, and its shape, make of it at a place that wants one kind of
/// proof.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gate {
    /// It is the kind wanted: go on to the proof check.
    Go,
    /// It is the other kind (a fold where a block's proof is wanted, or the reverse).
    WrongKind,
    /// It is neither: refuse it as not verifying.
    NotVerified,
}

/// Whether the first public value, if there is one, is `v`.
fn first_is(first: Option<u64>, v: u64) -> bool {
    matches!(first, Some(f) if f == v)
}

/// The gate where a block's proof (a leaf) is wanted. `first` is the first public value; a leaf's
/// is `leaf_flag` (ZisK's `IS_VADCOP_FINAL_PROOF`) and a fold's is 0. A fold is `WrongKind`, and
/// only a plain proof of the Blake3 family (`family_ok`) with the leaf flag goes on.
pub fn leaf_gate(compressed: bool, family_ok: bool, first: Option<u64>, leaf_flag: u64) -> Gate {
    if !compressed && first_is(first, 0) {
        Gate::WrongKind
    } else if compressed || !family_ok || !first_is(first, leaf_flag) {
        Gate::NotVerified
    } else {
        Gate::Go
    }
}

/// The gate where a fold is wanted: the same, with the two flags the other way round.
pub fn fold_gate(compressed: bool, family_ok: bool, first: Option<u64>, leaf_flag: u64) -> Gate {
    if !compressed && first_is(first, leaf_flag) {
        Gate::WrongKind
    } else if compressed || !family_ok || !first_is(first, 0) {
        Gate::NotVerified
    } else {
        Gate::Go
    }
}
