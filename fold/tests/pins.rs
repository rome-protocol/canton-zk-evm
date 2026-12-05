// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The ZisK crates are the release `PINS` names: the library's one dependency, `proofman-fields`,
//! at `ZISK_VERSION`, and the tests' `zisk-verifier` at `ZISK_COMMIT`. The crates on the hash's
//! path resolve to the very files ZisK's own lock at that commit holds.

mod common;

const PINS: &str = include_str!("../../PINS");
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
