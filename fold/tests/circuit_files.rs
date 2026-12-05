// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The fold circuit's files against the layout and against what ZisK's recurser requires of them
//! (`SPEC.md` sections 7, 8 and 14): `ostia_fold.toml`, `circuits/`, `PINS`, and the lock file of
//! the setup's one Node tool. The circuit itself is checked by `tests/recurser.rs` (CPU) and
//! `tests/real_fold.rs` (GPU).

mod common;

use common::*;
use zk_fold::*;

const TOML: &str = include_str!("../ostia_fold.toml");
const AGGREGATE: &str = include_str!("../circuits/aggregate.circom");
const NORMALIZE: &str = include_str!("../circuits/normalize.circom");
const FOLD_PINS: &str = include_str!("../PINS");
const PACKAGE: &str = include_str!("../package.json");
const LOCK: &str = include_str!("../package-lock.json");

/// The `key = value` lines of the toml, comments and blank lines left out.
fn toml_entries() -> Vec<(&'static str, &'static str)> {
    TOML.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let (k, v) = l.split_once('=').expect("a key = value line");
            (k.trim(), v.trim())
        })
        .collect()
}

fn toml(key: &str) -> &'static str {
    toml_entries()
        .into_iter()
        .find_map(|(k, v)| (k == key).then_some(v))
        .unwrap_or_else(|| panic!("the toml has {key}"))
}

fn pin(key: &str) -> &'static str {
    let mut found = FOLD_PINS
        .lines()
        .filter_map(|l| l.strip_prefix(&format!("{key}=")));
    let v = found
        .next()
        .unwrap_or_else(|| panic!("{key} is in fold/PINS"));
    assert!(found.next().is_none(), "{key} is in fold/PINS once");
    v
}

fn pin_words(key: &str) -> Words {
    key_words(&bytes32(pin(key))).unwrap_or_else(|| panic!("{key} has a field form"))
}

/// A `var NAME[4] = [...]` of NormalizePublics, as four words.
fn constant(name: &str) -> Words {
    let line = NORMALIZE
        .lines()
        .find_map(|l| l.trim().strip_prefix(&format!("var {name}[4] = [")))
        .unwrap_or_else(|| panic!("normalize.circom has {name}"));
    let words: Vec<u64> = line
        .trim_end_matches("];")
        .split(',')
        .map(|w| w.trim().parse().expect("a decimal word"))
        .collect();
    words.try_into().expect("four words")
}

/// The body with `//` comments removed.
fn code(body: &str) -> String {
    body.lines()
        .map(|l| l.split("//").next().unwrap())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The parameters of `template <name>(...)`, which must be declared exactly once (ZisK's resolver
/// refuses a body that declares it twice or not at all, `ziskbuild/src/aggregation.rs:302-310`).
fn params(body: &str, name: &str) -> Vec<String> {
    let needle = format!("template {name}(");
    assert_eq!(body.matches(&needle).count(), 1, "{name} once");
    let after = &body[body.find(&needle).unwrap() + needle.len()..];
    after[..after.find(')').unwrap()]
        .split(',')
        .map(|p| p.trim().to_owned())
        .filter(|p| !p.is_empty())
        .collect()
}

#[test]
fn the_toml_is_the_layout_s_and_names_one_program() {
    let keys: Vec<&str> = toml_entries().iter().map(|(k, _)| *k).collect();
    assert_eq!(
        keys,
        [
            "programs",
            "aggregate-publics",
            "normalize-publics",
            "n-publics-agg",
            "free-inputs"
        ]
    );
    assert_eq!(toml("programs"), "[\"zec-reth\"]", "the guest, and only it");
    assert_eq!(toml("aggregate-publics"), "\"circuits/aggregate.circom\"");
    assert_eq!(toml("normalize-publics"), "\"circuits/normalize.circom\"");
    assert_eq!(toml("n-publics-agg"), N_PUBLICS_AGG.to_string());
    assert_eq!(toml("free-inputs"), FREE_INPUTS.to_string());
}

#[test]
fn the_toml_s_name_is_one_zisk_takes() {
    // ZisK names environment variables after it: [A-Za-z0-9_]+ (`ziskbuild/src/aggregation.rs:175-178`).
    let name = "ostia_fold";
    assert!(name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    assert!(here.join(format!("{name}.toml")).is_file());
}

#[test]
fn the_templates_have_the_shapes_zisk_s_recurser_instantiates() {
    // `recurser/src/templates.rs:146-174`: with free inputs, NormalizePublics(nFree) with a
    // free_outputs output and AggregatePublics(nFree, nPublicsAgg).
    assert_eq!(
        params(AGGREGATE, "AggregatePublics"),
        ["nFreeInputs", "nPublicsAgg"]
    );
    assert_eq!(params(NORMALIZE, "NormalizePublics"), ["nFreeInputs"]);
    assert!(code(NORMALIZE).contains("signal output free_outputs[nFreeInputs];"));
    // One program on the allow-list: no programIndex (required only with two or more).
    assert!(!code(NORMALIZE).contains("programIndex"));
    // Each body holds its one template, and only NormalizePublics hashes.
    for (body, name) in [
        (AGGREGATE, "AggregatePublics"),
        (NORMALIZE, "NormalizePublics"),
    ] {
        assert_eq!(code(body).matches("template ").count(), 1, "{name}");
        assert!(code(body).contains(&format!("assert(nFreeInputs == {FREE_INPUTS});")));
    }
    assert!(code(AGGREGATE).contains(&format!("assert(nPublicsAgg == {N_PUBLICS_AGG});")));
    let includes = |b: &str| -> Vec<String> {
        code(b)
            .lines()
            .filter(|l| l.trim_start().starts_with("include "))
            .map(|l| l.trim().to_owned())
            .collect()
    };
    assert!(includes(AGGREGATE).is_empty());
    assert_eq!(
        includes(NORMALIZE),
        ["include \"hash/blake3/linearhash.circom\";"]
    );
    assert_eq!(code(NORMALIZE).matches("LinearHash(").count(), 1);
    assert!(code(NORMALIZE).contains(&format!("LinearHash({STEP_INPUT}, 2, 1)")));
    assert!(!code(AGGREGATE).contains("LinearHash"));
    // ASCII only, as the generated circuit's other parts are.
    assert!(AGGREGATE.is_ascii() && NORMALIZE.is_ascii() && TOML.is_ascii());
}

#[test]
fn normalize_s_constants_are_the_pinned_program_key_and_the_release_s_root() {
    assert_eq!(constant("PROGRAM_VK"), pin_words("FOLD_PROGRAM_VK"));
    assert_eq!(constant("ROOT_C"), pin_words("FOLD_LEAF_ROOT_C"));
    // The root of the release's BLAKE3 final circuit, which tests/layout.rs checks against ZisK's
    // verifier.
    assert_eq!(pin_words("FOLD_LEAF_ROOT_C"), ROOT);
}

#[test]
fn the_pins_are_well_formed() {
    let hex = |v: &str, n: usize| {
        v.len() == n
            && v.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    for k in ["FOLD_PROGRAM_VK", "FOLD_LEAF_ROOT_C", "FOLD_ROOT"] {
        let v = pin(k)
            .strip_prefix("0x")
            .unwrap_or_else(|| panic!("{k} starts 0x"));
        assert!(hex(v, 64), "{k}");
    }
    for k in [
        "FOLD_BLAKE3_SETUP_SHA256",
        "FOLD_SETUP_GLOBALINFO_SHA256",
        "FOLD_SETUP_FINAL_VK_SHA256",
        "FOLD_SETUP_STARKINFO_SHA256",
        "FOLD_SETUP_VERIFIERINFO_SHA256",
        "FOLD_NODE_TREE_SHA256",
        "FOLD_RECURSER_ID",
        "FOLD_CONST_SHA256",
        "FOLD_VK_JSON_SHA256",
        "FOLD_VK_BIN_SHA256",
        "FOLD_EXEC_SHA256",
        "FOLD_DAT_SHA256",
        "FOLD_MANIFEST_SHA256",
    ] {
        assert!(hex(pin(k), 64), "{k}");
    }
    // A fold's key is the fold root, never the program key, so a fold flagged as a leaf is not on
    // the allow-list (tests/recurser.rs, a_fold_does_not_pass_for_a_leaf).
    let fold_root = pin_words("FOLD_ROOT");
    assert_ne!(fold_root, pin_words("FOLD_PROGRAM_VK"));
    assert_ne!(fold_root, pin_words("FOLD_LEAF_ROOT_C"));
}

#[test]
fn the_setup_s_node_tool_is_pil2_compiler_at_one_commit() {
    let pkg: serde_json::Value = serde_json::from_str(PACKAGE).unwrap();
    let lock: serde_json::Value = serde_json::from_str(LOCK).unwrap();
    let deps = pkg["dependencies"].as_object().unwrap();
    assert_eq!(deps.keys().collect::<Vec<_>>(), ["pil2-compiler"]);
    let url = deps["pil2-compiler"].as_str().unwrap();
    let commit = url
        .strip_prefix("git+https://github.com/0xPolygonHermez/pil2-compiler.git#")
        .expect("pil2-compiler from its repository");
    assert!(
        commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_hexdigit()),
        "a commit"
    );
    assert_eq!(lock["lockfileVersion"], 3);
    assert_eq!(lock["packages"][""]["dependencies"], pkg["dependencies"]);
    let packages = lock["packages"].as_object().unwrap();
    assert_eq!(packages["node_modules/pil2-compiler"]["resolved"], url);
    for (name, p) in packages.iter().filter(|(n, _)| !n.is_empty()) {
        let resolved = p["resolved"]
            .as_str()
            .unwrap_or_else(|| panic!("{name} is resolved"));
        assert!(
            resolved == url || resolved.starts_with("https://registry.npmjs.org/"),
            "{name} comes from the registry or the pinned commit"
        );
        assert!(p["integrity"].is_string(), "{name} has an integrity");
    }
}
