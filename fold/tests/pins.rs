// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The tests' ZisK crates are the release `PINS` names: `zisk-verifier` at `ZISK_COMMIT`, and
//! `proofman-fields` at `ZISK_VERSION`, the version ZisK's own lock at that commit holds. The
//! library itself depends on nothing.

const PINS: &str = include_str!("../../PINS");
const MANIFEST: &str = include_str!("../Cargo.toml");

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

#[test]
fn the_library_has_no_dependency() {
    assert!(
        !MANIFEST.lines().any(|l| l == "[dependencies]"),
        "the library depends on nothing"
    );
}

#[test]
fn the_zisk_crates_are_the_pinned_release() {
    let dev = section("dev-dependencies");
    let verifier = dev
        .iter()
        .find(|l| l.starts_with("zisk-verifier ="))
        .expect("zisk-verifier");
    assert!(
        verifier.contains(&format!("rev = \"{}\"", pin("ZISK_COMMIT"))),
        "{verifier}"
    );
    let fields = dev
        .iter()
        .find(|l| l.starts_with("proofman-fields ="))
        .expect("proofman-fields");
    assert_eq!(
        *fields,
        format!("proofman-fields = \"={}\"", pin("ZISK_VERSION"))
    );
}
