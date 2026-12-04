// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The kinds of key (PLONK, STARK, fold) and the rules a list of them must meet: each rule both
//! ways, and the lists the switch to STARK proofs uses.

use zk_sidecar::{Config, Key, Kind, Release, MAX_KEYS};

const PVK: [u8; 32] = [0x11; 32];
const ROOT: [u8; 32] = [0x22; 32];
const N: u64 = 5000;

fn plonk() -> Key {
    Key::new(PVK, ROOT, Release::V1_4_0)
}
fn stark() -> Key {
    Key::stark(PVK, ROOT)
}
fn fold(root: u8) -> Key {
    Key::fold(PVK, ROOT, [root; 32])
}

fn refused(list: Vec<Key>, needle: &str) {
    let err = Config::with_keys(list).err().expect("the list is refused");
    assert!(err.contains(needle), "{err:?} does not say {needle:?}");
}

#[test]
fn the_same_program_key_loads_as_a_plonk_range_and_a_stark_range() {
    // The switch list: one program key, once for the blocks before N and once from N.
    let (p, s) = (plonk().before_block(N), stark().from_block(N));
    for list in [vec![p, s], vec![s, p]] {
        let cfg = Config::with_keys(list).unwrap();
        assert_eq!(cfg.keys_of(Kind::Plonk).count(), 1);
        assert_eq!(cfg.keys_of(Kind::Stark).count(), 1);
    }
}

#[test]
fn a_fold_range_inside_the_stark_range_loads() {
    // The list with a fold: the fold range lies on top of the STARK range.
    let (p, s) = (plonk().before_block(N), stark().from_block(N));
    let list = vec![p, s, fold(1).from_block(N + 100)];
    assert!(Config::with_keys(list).is_ok());
    // A closed fold range inside an open STARK range, and one inside a closed STARK range.
    let list = vec![p, s, fold(1).from_block(N).before_block(N + 50)];
    assert!(Config::with_keys(list).is_ok());
    let closed = stark().from_block(N).before_block(N + 100);
    let list = vec![p, closed, fold(1).from_block(N + 10).before_block(N + 100)];
    assert!(Config::with_keys(list).is_ok());
}

#[test]
fn a_later_fold_key_loads_beside_the_first() {
    // Two fold ranges with the same program key and root, a different fold root, and no overlap.
    let list = vec![
        plonk().before_block(N),
        stark().from_block(N),
        fold(1).from_block(N).before_block(N + 1000),
        fold(2).from_block(N + 1000),
    ];
    assert!(Config::with_keys(list).is_ok());
}

#[test]
fn the_replacement_of_a_bad_fold_key_loads() {
    // Replacing a bad fold key: the bad range is removed and the new fold root starts at the same block.
    let list = vec![
        plonk().before_block(N),
        stark().from_block(N),
        fold(2).from_block(N + 10),
    ];
    assert!(Config::with_keys(list).is_ok());
}

#[test]
fn a_fold_range_outside_the_stark_range_is_refused() {
    let (p, s) = (plonk().before_block(N), stark().from_block(N));
    let inside = "not inside one STARK range";
    // Before the STARK range starts.
    refused(
        vec![p, s, fold(1).from_block(N - 10).before_block(N + 10)],
        inside,
    );
    // Past the end of a closed STARK range.
    let closed = stark().from_block(N).before_block(N + 100);
    refused(vec![p, closed, fold(1).from_block(N + 50)], inside);
    refused(
        vec![p, closed, fold(1).from_block(N).before_block(N + 101)],
        inside,
    );
    // Another program key or another root than the STARK range's.
    let mut other_vk = fold(1).from_block(N);
    other_vk.program_vk = [0x33; 32];
    refused(vec![p, s, other_vk], inside);
    let mut other_root = fold(1).from_block(N);
    other_root.root_c = [0x33; 32];
    refused(vec![p, s, other_root], inside);
    // No STARK range at all.
    refused(vec![p, fold(1).from_block(N)], inside);
}

#[test]
fn a_fold_key_has_a_range() {
    let (p, s) = (plonk().before_block(N), stark().from_block(N));
    refused(vec![p, s, fold(1)], "no block range");
    refused(vec![s.from_block(1), fold(1)], "no block range");
}

#[test]
fn fold_ranges_that_overlap_are_refused_and_ones_that_meet_are_not() {
    let (p, s) = (plonk().before_block(N), stark().from_block(N));
    let a = fold(1).from_block(N).before_block(N + 100);
    assert!(Config::with_keys(vec![p, s, a, fold(2).from_block(N + 100)]).is_ok());
    refused(vec![p, s, a, fold(2).from_block(N + 99)], "overlap");
    refused(
        vec![p, s, a, fold(2).from_block(N + 10).before_block(N + 20)],
        "overlap",
    );
}

#[test]
fn the_same_key_twice_in_one_kind_is_refused() {
    // PLONK and STARK once each is fine; twice in a kind is not, whatever the ranges.
    let (p, s) = (plonk().before_block(N), stark().from_block(N));
    refused(vec![p, p, s], "twice");
    refused(vec![p, s, s.from_block(N + 1)], "twice");
    // A fold: the same fold root twice is refused, two fold roots are not.
    let (f1, f1_later) = (
        fold(1).from_block(N).before_block(N + 10),
        fold(1).from_block(N + 20),
    );
    refused(vec![p, s, f1, f1_later], "twice");
    assert!(Config::with_keys(vec![p, s, f1, fold(2).from_block(N + 20)]).is_ok());
}

#[test]
fn leaf_ranges_may_not_overlap_whatever_their_kind_or_key() {
    let p = plonk().before_block(N);
    // A STARK range that starts one block early, and one that is inside the PLONK range.
    refused(vec![p, stark().from_block(N - 1)], "overlap");
    refused(vec![p, stark().from_block(10).before_block(20)], "overlap");
    // Another program key does not help: the leaf kinds are one pool of blocks.
    let mut other = stark().from_block(N - 1);
    other.program_vk = [0x44; 32];
    refused(vec![p, other], "overlap");
    // Two STARK ranges of different program keys, the way a program switch lists them.
    let (a, mut b) = (
        stark().before_block(N + 100).from_block(N),
        stark().from_block(N + 100),
    );
    b.program_vk = [0x44; 32];
    assert!(Config::with_keys(vec![p, a, b]).is_ok());
    b = b.from_block(N + 99);
    refused(vec![p, a, b], "overlap");
}

#[test]
fn a_list_of_one_leaf_kind_with_no_range_loads_as_before() {
    let key = |n: u8| Key::new([n; 32], ROOT, Release::V1_4_0);
    assert!(Config::with_keys(vec![key(1), key(2)]).is_ok());
    let stark = |n: u8| Key::stark([n; 32], ROOT);
    assert!(Config::with_keys(vec![stark(1)]).is_ok());
    assert!(Config::with_keys(vec![stark(1), stark(2)]).is_ok());
    // One range among them, and the others count as every block: refused, as today.
    refused(vec![stark(1).from_block(5), stark(2)], "overlap");
}

#[test]
fn a_list_that_mixes_kinds_gives_every_key_a_range() {
    let (p, s) = (plonk().before_block(N), stark().from_block(N));
    refused(vec![plonk(), s], "no block range");
    refused(vec![p, stark()], "no block range");
    refused(vec![plonk(), stark()], "no block range");
}

#[test]
fn a_stark_or_fold_key_is_for_zisk_1_4_0_only() {
    let mut old = stark().from_block(N);
    old.release = Release::V1_3_2;
    refused(vec![old], "only 1.4.0");
    let mut old = fold(1).from_block(N);
    old.release = Release::V1_3_1;
    refused(vec![stark().from_block(N), old], "only 1.4.0");
}

#[test]
fn eight_keys_load_and_nine_are_refused() {
    assert_eq!(MAX_KEYS, 8);
    // The worst case the plan names, and more: two program switches with a fold range for each
    // stretch of the STARK ranges.
    let at = |mut k: Key, vk: u8| {
        k.program_vk = [vk; 32];
        k
    };
    let list = vec![
        at(plonk(), 1).before_block(100),
        at(plonk(), 2).from_block(100).before_block(200),
        at(stark(), 2).from_block(200).before_block(300),
        at(stark(), 3).from_block(300),
        at(fold(1), 2).from_block(200).before_block(250),
        at(fold(2), 2).from_block(250).before_block(300),
        at(fold(3), 3).from_block(300).before_block(400),
        at(fold(4), 3).from_block(400),
    ];
    assert_eq!(list.len(), 8);
    assert!(Config::with_keys(list.clone()).is_ok());
    let mut nine = list;
    nine.push(at(plonk(), 9).before_block(50));
    refused(nine, "at most 8");
}

#[test]
fn a_key_is_parsed_with_its_kind() {
    let (a, b) = ("11".repeat(32), "22".repeat(32));
    let key = |rel: &str, range: &str| Key::parse(&format!("{a}:{b}:{rel}{range}"));
    assert_eq!(key("1.4.0", ""), Ok(plonk()));
    assert_eq!(key("1.4.0-stark", ""), Ok(stark()));
    assert_eq!(key("1.4.0-alpha-stark", ""), Ok(stark()));
    assert_eq!(key("1.4.0-stark", "@5000.."), Ok(stark().from_block(N)));
    let root = "ab".repeat(32);
    let folded = Key::fold(PVK, ROOT, [0xab; 32]);
    assert_eq!(
        key(&format!("1.4.0-fold+{root}"), "@5000.."),
        Ok(folded.from_block(N))
    );
    assert_eq!(
        key(&format!("1.4.0-alpha-fold+0x{root}"), "@..9"),
        Ok(folded.before_block(9))
    );
    for bad in [
        // STARK and fold keys are for 1.4.0 only.
        "1.3.2-stark".to_string(),
        "1.3.1-fold+".to_string() + &root,
        // A kind the sidecar does not know, or in the wrong place.
        "1.4.0-Stark".to_string(),
        "1.4.0-stark-alpha".to_string(),
        "stark".to_string(),
        "1.4.0-fold".to_string(),
        "1.4.0-fold+".to_string(),
        format!("1.4.0-fold+{}", &root[2..]),
        format!("1.4.0-fold+{}", "zz".repeat(32)),
        format!("1.4.0-fold+{}", root.to_uppercase()),
        "1.4.0-fold+".to_string() + &root + "00",
    ] {
        assert!(key(&bad, "").is_err(), "{bad:?}");
    }
    assert!(key("1.4.0-stark", "@5..5").is_err());
}
