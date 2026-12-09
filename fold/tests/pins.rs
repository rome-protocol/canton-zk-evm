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
fn the_library_s_dependencies_are_zisk_s_fields_crate_of_the_release_and_the_proved_crate() {
    assert_eq!(
        section("dependencies"),
        [
            format!("proofman-fields = \"={}\"", pin("ZISK_VERSION")),
            "zk-fold-acc = { path = \"acc\" }".to_owned(),
        ]
    );
    // The proved crate has no dependency of its own, and one file (formal/README.md).
    let manifest = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/acc/Cargo.toml"))
        .expect("acc/Cargo.toml");
    assert!(
        !manifest.contains("[dependencies]") && !manifest.contains("[features]"),
        "the proved crate has no dependency and no feature"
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
        ("FOLD_ELF_SHA256", "GUEST_ELF_SHA256"),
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

/// The key pins files of `fold/keys/`: (file name, text).
fn key_files() -> Vec<(String, String)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("keys");
    let mut files: Vec<(String, String)> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("fold/keys is there: {e}"))
        .map(|e| {
            let e = e.unwrap();
            (
                e.file_name().into_string().unwrap(),
                std::fs::read_to_string(e.path()).unwrap(),
            )
        })
        .collect();
    files.sort();
    files
}

/// The `key=value` lines of a key pins file, comments and blank lines left out.
fn lines(text: &str) -> Vec<(&str, &str)> {
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| l.split_once('=').expect("a key=value line"))
        .collect()
}

/// What a key pins file may hold: the chain's program key and guest ELF, and what the setup gives for
/// them. Everything else (the release, the proving key, the Node tool) is fold/PINS' and is not
/// repeated, so a key file cannot change it.
const KEY_FILE_PINS: [&str; 11] = [
    "FOLD_PROGRAM_VK",
    "FOLD_ELF_SHA256",
    "FOLD_RECURSER_ID",
    "FOLD_ROOT",
    "FOLD_CONST_SHA256",
    "FOLD_VK_JSON_SHA256",
    "FOLD_VK_BIN_SHA256",
    "FOLD_EXEC_SHA256",
    "FOLD_DAT_SHA256",
    "FOLD_MANIFEST_SHA256",
    "FOLD_SO_SHA256",
];

fn is_hex(v: &str, n: usize) -> bool {
    v.len() == n
        && v.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Each key file is one chain's key on top of fold/PINS: named by the first four bytes of its program
/// key, with exactly the pins above once each, and another program key, guest ELF, recurser and fold
/// root than the default's (a fold under another key is another circuit).
#[test]
fn each_key_pins_file_is_one_chain_s_key_on_top_of_the_fold_pins() {
    let files = key_files();
    assert!(!files.is_empty(), "fold/keys holds a key");
    for (name, text) in files {
        let stem = name
            .strip_suffix(".PINS")
            .unwrap_or_else(|| panic!("{name} ends .PINS"));
        assert!(is_hex(stem, 8), "{name}: the name is eight hex digits");
        let pins = lines(&text);
        let keys: Vec<&str> = pins.iter().map(|(k, _)| *k).collect();
        let mut want = KEY_FILE_PINS.to_vec();
        want.sort_unstable();
        let mut got = keys.clone();
        got.sort_unstable();
        assert_eq!(got, want, "{name}: exactly the key file's pins, once each");
        let get = |k: &str| pins.iter().find(|(n, _)| *n == k).unwrap().1;
        let vk = get("FOLD_PROGRAM_VK");
        assert!(
            vk.starts_with(&format!("0x{stem}")),
            "{name}: named by its key"
        );
        assert!(is_hex(&vk[2..], 64), "{name}: FOLD_PROGRAM_VK");
        for k in KEY_FILE_PINS.iter().filter(|k| **k != "FOLD_PROGRAM_VK") {
            let v = get(k);
            let v = if *k == "FOLD_ROOT" {
                v.strip_prefix("0x").expect("0x")
            } else {
                v
            };
            assert!(is_hex(v, 64), "{name}: {k}");
        }
        for k in [
            "FOLD_PROGRAM_VK",
            "FOLD_ELF_SHA256",
            "FOLD_RECURSER_ID",
            "FOLD_ROOT",
        ] {
            assert_ne!(
                get(k),
                value(FOLD_PINS, "fold/PINS", k),
                "{name}: {k} is the default's"
            );
        }
        assert_ne!(
            get("FOLD_ROOT"),
            vk,
            "{name}: a fold's key is not the program key"
        );
        assert_ne!(
            get("FOLD_PROGRAM_VK"),
            value(PINS, "PINS", "GUEST_PROGRAM_VK"),
            "{name}"
        );
    }
}

/// The live TestNet chain's key (its guest is built from its own genesis, so its program key is not
/// the default genesis': a leaf of it fails a circuit that holds the default key).
#[test]
fn the_live_chain_s_key_is_pinned() {
    let live = key_files()
        .into_iter()
        .find(|(n, _)| n == "3e036233.PINS")
        .expect("fold/keys/3e036233.PINS")
        .1;
    let vk = lines(&live)
        .into_iter()
        .find(|(k, _)| *k == "FOLD_PROGRAM_VK")
        .unwrap()
        .1;
    assert_eq!(
        vk,
        "0x3e0362338c6f5b3811c7a3399c64a32eeae1212c028fad24d1574777cdb5ab8d"
    );
}
