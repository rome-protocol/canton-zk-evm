// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! `Config::with_keys` and the choice of a key behave as they did before the decisions moved into
//! `src/select.rs`. `old_with_keys`, `old_covered_by`, `old_stark_key` and `old_fold_key` are those
//! decisions as they were written then (iterators and closures over the whole `Config`), kept here
//! as the reference; every list of a large generated family, and every proof's pins and block,
//! must give the same answer, the same refusal text included, from the code in use.

use zk_sidecar::{hex, Config, Key, Kind, Release, MAX_KEYS};

fn old_with_keys(keys: &[Key]) -> Result<(), String> {
    if keys.is_empty() {
        return Err("no key given".to_string());
    }
    if keys.len() > MAX_KEYS {
        return Err(format!("{} keys given, at most {MAX_KEYS}", keys.len()));
    }
    for (i, k) in keys.iter().enumerate() {
        if k.kind != Kind::Plonk && k.release != Release::V1_4_0 {
            return Err(format!(
                "program key {} has a STARK or fold kind under ZisK {}, and only 1.4.0 has a STARK check",
                hex(&k.program_vk),
                k.release.name()
            ));
        }
        if keys[..i]
            .iter()
            .any(|o| o.program_vk == k.program_vk && o.kind == k.kind)
        {
            return Err(format!(
                "program key {} is listed twice",
                hex(&k.program_vk)
            ));
        }
    }
    let has = |f: fn(&Key) -> bool| keys.iter().any(f);
    let (plonk, stark, fold) = (
        has(|k| k.kind == Kind::Plonk),
        has(|k| k.kind == Kind::Stark),
        has(|k| matches!(k.kind, Kind::Fold { .. })),
    );
    if usize::from(plonk) + usize::from(stark) + usize::from(fold) > 1 || fold {
        if let Some(k) = keys.iter().find(|k| !k.has_range()) {
            return Err(format!(
                "program key {} has no block range, and a list of more than one kind of key (or with a fold key) gives every key one",
                hex(&k.program_vk)
            ));
        }
    }
    let end = |k: &Key| k.until_block.map_or(u128::MAX, u128::from);
    let overlap =
        |a: &Key, b: &Key| u128::from(a.first_block) < end(b) && u128::from(b.first_block) < end(a);
    let overlapping = |what: &str, group: Vec<&Key>| -> Result<(), String> {
        if !group.iter().any(|k| k.has_range()) {
            return Ok(());
        }
        for (i, k) in group.iter().enumerate() {
            if let Some(o) = group[..i].iter().find(|o| overlap(o, k)) {
                return Err(format!(
                    "the block ranges of {what} {} and {} overlap",
                    hex(&o.program_vk),
                    hex(&k.program_vk)
                ));
            }
        }
        Ok(())
    };
    overlapping(
        "program keys",
        keys.iter().filter(|k| k.is_leaf()).collect(),
    )?;
    overlapping("fold keys", keys.iter().filter(|k| !k.is_leaf()).collect())?;
    for f in keys.iter().filter(|k| !k.is_leaf()) {
        let inside = keys.iter().any(|s| {
            s.kind == Kind::Stark
                && s.program_vk == f.program_vk
                && s.root_c == f.root_c
                && s.first_block <= f.first_block
                && end(f) <= end(s)
        });
        if !inside {
            return Err(format!(
                "the block range of the fold key of program key {} is not inside one STARK range with the same program key and root",
                hex(&f.program_vk)
            ));
        }
    }
    Ok(())
}

fn keys_of(keys: &[Key], kind: Kind) -> impl Iterator<Item = &Key> {
    keys.iter().filter(move |k| match (k.kind, kind) {
        (Kind::Fold { .. }, Kind::Fold { .. }) => true,
        (a, b) => a == b,
    })
}

fn old_covered_by(keys: &[Key], kind: Kind, number: u64) -> bool {
    keys_of(keys, kind).any(|k| k.covers(number))
}

/// The key `stark_block` took for a proof stating these pins (before the block is looked at).
fn old_stark_key(keys: &[Key], vk: [u8; 32], root: [u8; 32]) -> Option<Key> {
    keys_of(keys, Kind::Stark)
        .find(|k| vk == k.program_vk && root == k.root_c)
        .copied()
}

/// What `fold_line` made of the keys for a window: the key, or the refusal.
fn old_fold_key(
    keys: &[Key],
    fold_root: [u8; 32],
    vk: [u8; 32],
    root: [u8; 32],
    first: u64,
    last: u64,
) -> Result<Key, &'static str> {
    let key = keys_of(keys, Kind::Fold { fold_root })
        .find(|k| {
            k.kind == Kind::Fold { fold_root }
                && k.program_vk == vk
                && k.root_c == root
                && k.covers(first)
        })
        .ok_or("no fold key covers the window")?;
    if !key.covers(last) {
        return Err("the window crosses a key switch");
    }
    Ok(*key)
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn pick(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const VKS: [[u8; 32]; 2] = [[1; 32], [2; 32]];
const ROOTS: [[u8; 32]; 2] = [[3; 32], [4; 32]];
const FOLD_ROOTS: [[u8; 32]; 2] = [[5; 32], [6; 32]];
const RELEASES: [Release; 3] = [Release::V1_3_1, Release::V1_3_2, Release::V1_4_0];
/// First and until of the ranges the lists are made of: none, with an open end, with a start, with
/// both, next to each other, empty and at the ends of the number line.
const RANGES: [(u64, Option<u64>); 12] = [
    (0, None),
    (0, Some(10)),
    (10, None),
    (5, Some(20)),
    (10, Some(20)),
    (20, None),
    (0, Some(5)),
    (7, Some(7)),
    (12, Some(3)),
    (0, Some(u64::MAX)),
    (u64::MAX, None),
    (3, Some(10)),
];
/// The block numbers the choice is asked about.
const BLOCKS: [u64; 11] = [0, 2, 3, 4, 5, 9, 10, 12, 19, 20, u64::MAX];

fn random_key(r: &mut Rng) -> Key {
    let kind = match r.pick(5) {
        0 => Kind::Plonk,
        1 | 2 => Kind::Stark,
        _ => Kind::Fold {
            fold_root: FOLD_ROOTS[r.pick(2)],
        },
    };
    let release = if r.pick(8) == 0 {
        RELEASES[r.pick(3)]
    } else {
        Release::V1_4_0
    };
    let (first, until) = RANGES[r.pick(RANGES.len())];
    Key {
        program_vk: VKS[r.pick(2)],
        root_c: ROOTS[r.pick(2)],
        release,
        kind,
        first_block: first,
        until_block: until,
    }
}

fn random_list(r: &mut Rng) -> Vec<Key> {
    let n = r.pick(MAX_KEYS + 2);
    (0..n).map(|_| random_key(r)).collect()
}

#[test]
fn with_keys_is_what_it_was() {
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    let (mut ok, mut refused) = (0, 0);
    for _ in 0..400_000 {
        let keys = random_list(&mut r);
        let old = old_with_keys(&keys);
        let new = Config::with_keys(keys.clone()).map(|_| ());
        assert_eq!(new, old, "{keys:?}");
        if old.is_ok() {
            ok += 1;
        } else {
            refused += 1;
        }
    }
    // Both answers are well represented, or the comparison proves little.
    assert!(ok > 2_000 && refused > 2_000, "ok {ok}, refused {refused}");
}

#[test]
fn the_choice_of_a_key_is_what_it_was() {
    let mut r = Rng(0xD1B5_4A32_D192_ED03);
    let mut accepted = 0;
    for _ in 0..200_000 {
        let keys = random_list(&mut r);
        let Ok(cfg) = Config::with_keys(keys.clone()) else {
            continue;
        };
        accepted += 1;
        // The pins asked for are a listed key's often, and a mix of two keys' now and then.
        let (a, b) = (keys[r.pick(keys.len())], keys[r.pick(keys.len())]);
        let (vk, root) = if r.pick(4) == 0 {
            (a.program_vk, b.root_c)
        } else {
            (a.program_vk, a.root_c)
        };
        let n = BLOCKS[r.pick(BLOCKS.len())];
        assert_eq!(
            zk_sidecar::select::pinned(cfg.keys(), zk_sidecar::select::Class::Stark, &vk, &root)
                .map(|i| cfg.keys()[i]),
            old_stark_key(cfg.keys(), vk, root),
            "{keys:?}"
        );
        for (kind, class) in [
            (Kind::Plonk, zk_sidecar::select::Class::Plonk),
            (Kind::Stark, zk_sidecar::select::Class::Stark),
            (
                Kind::Fold { fold_root: [5; 32] },
                zk_sidecar::select::Class::Fold,
            ),
        ] {
            assert_eq!(
                zk_sidecar::select::covered_by(cfg.keys(), class, n),
                old_covered_by(cfg.keys(), kind, n),
                "{keys:?} {kind:?} {n}"
            );
        }
        let fold_root = FOLD_ROOTS[r.pick(2)];
        let last = BLOCKS[r.pick(BLOCKS.len())];
        let first = n.min(last);
        let last = n.max(last);
        let new = zk_sidecar::select::select_fold(cfg.keys(), &fold_root, &vk, &root, first, last)
            .map(|i| cfg.keys()[i])
            .map_err(|e| match e {
                zk_sidecar::select::FoldRefusal::NoKey => "no fold key covers the window",
                zk_sidecar::select::FoldRefusal::CrossesSwitch => "the window crosses a key switch",
            });
        assert_eq!(
            new,
            old_fold_key(cfg.keys(), fold_root, vk, root, first, last),
            "{keys:?}"
        );
    }
    assert!(accepted > 1_000, "accepted {accepted}");
}
