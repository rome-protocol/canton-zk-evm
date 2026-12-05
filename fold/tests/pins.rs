// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The ZisK crates are the release `PINS` names: the library's one dependency, `proofman-fields`,
//! at `ZISK_VERSION`, and the tests' `zisk-verifier` at `ZISK_COMMIT`. The crates on the hash's
//! path resolve to the very files ZisK's own lock at that commit holds.

mod common;

const PINS: &str = include_str!("../../PINS");
const FOLD_PINS: &str = include_str!("../PINS");
const MANIFEST: &str = include_str!("../Cargo.toml");
const LOCK: &str = include_str!("../Cargo.lock");

fn pin(key: &str) -> &'static str {
    PINS.lines()
        .find_map(|l| l.strip_prefix(&format!("{key}=")))
        .unwrap_or_else(|| panic!("{key} is in PINS"))
}

fn section(name: &str) -> Vec<&'static str> {
    let start = format!("[{name}]");
    MANIFEST
        .lines()
        .skip_while(|l| *l != start)
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .collect()
}

/// The one `key=value` line `key` of a pins file (`which` names the file in a failure).
fn value(file: &'static str, which: &str, key: &str) -> &'static str {
    let mut found = file
        .lines()
        .filter_map(|l| l.strip_prefix(&format!("{key}=")));
    let v = found
        .next()
        .unwrap_or_else(|| panic!("{key} is in {which}"));
    assert!(found.next().is_none(), "{key} is in {which} once");
    v
}

/// The `version` and `checksum` lines of the package `name` in a Cargo.lock.
fn locked(lock: &str, name: &str) -> Vec<String> {
    let found: Vec<Vec<String>> = lock
        .split("[[package]]")
        .filter(|p| p.lines().any(|l| l == format!("name = \"{name}\"")))
        .map(|p| {
            p.lines()
                .filter(|l| l.starts_with("version = ") || l.starts_with("checksum = "))
                .map(str::to_owned)
                .collect()
        })
        .collect();
    assert_eq!(found.len(), 1, "{name} is in the lock once");
    found.into_iter().next().unwrap()
}

#[test]
fn the_library_s_one_dependency_is_zisk_s_fields_crate_of_the_release() {
    assert_eq!(
        section("dependencies"),
        [format!("proofman-fields = \"={}\"", pin("ZISK_VERSION"))]
    );
}

#[test]
fn the_tests_verifier_is_the_pinned_commit() {
    let dev = section("dev-dependencies");
    let verifier = dev
        .iter()
        .find(|l| l.starts_with("zisk-verifier ="))
        .expect("zisk-verifier");
    assert!(
        verifier.contains(&format!("rev = \"{}\"", pin("ZISK_COMMIT"))),
        "{verifier}"
    );
}

/// `proofman-fields` and `blake3` (the hash itself) resolve to the version and checksum that
/// ZisK's Cargo.lock at `ZISK_COMMIT` holds.
#[test]
fn the_hash_s_crates_are_the_ones_zisk_s_lock_holds() {
    let zisk = std::fs::read_to_string(common::zisk_checkout().join("Cargo.lock")).unwrap();
    for name in ["proofman-fields", "blake3"] {
        let ours = locked(LOCK, name);
        assert_eq!(ours.len(), 2, "{name}: {ours:?}");
        assert_eq!(ours, locked(&zisk, name), "{name}");
    }
}

/// The fold circuit's pins that repeat a pin of the root file are those pins: the one program key on
/// its allow-list is the guest's under the Blake3 key, the root it checks leaves under is the Blake3
/// final circuit's, and its proving key archive is the Blake3 archive that the prover installs.
#[test]
fn the_fold_pins_that_repeat_a_root_pin_are_that_pin() {
    for (fold_key, root_key) in [
        ("FOLD_PROGRAM_VK", "GUEST_PROGRAM_VK_BLAKE3"),
        ("FOLD_LEAF_ROOT_C", "BLAKE3_ROOT_C"),
        ("FOLD_BLAKE3_SETUP_SHA256", "ZISK_BLAKE3_SETUP_SHA256"),
    ] {
        assert_eq!(
            value(FOLD_PINS, "fold/PINS", fold_key),
            value(PINS, "PINS", root_key),
            "{fold_key} is {root_key}"
        );
    }
}

/// The Blake3 pair is not today's PLONK pair, which stays in the root file for the blocks before
/// the switch: a leaf of the PLONK proof is not one the fold accepts.
#[test]
fn the_fold_s_pair_is_not_the_plonk_pair() {
    assert_ne!(
        value(FOLD_PINS, "fold/PINS", "FOLD_PROGRAM_VK"),
        value(PINS, "PINS", "GUEST_PROGRAM_VK")
    );
    assert_ne!(
        value(FOLD_PINS, "fold/PINS", "FOLD_LEAF_ROOT_C"),
        value(PINS, "PINS", "GUEST_ROOT_C")
    );
}
