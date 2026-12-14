// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The genesis fields of the frame transaction release, written by `network/mldsa-fields.py` (`release-add`), are read by the node's own reader
//! (`chain_spec_settings`, the one the node stops on at its start). The tool is run here, so the file read is the file it writes.
use alloy_genesis::Genesis;
use ostia_node::chain_spec_settings;
use reth_chainspec::ChainSpec;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

const TOOL: &str = "mldsa-fields.py";
const BASE: &str = "genesis.json";
/// The settings in force before the release, and the release time of the tests.
const LIVE_TIME: u64 = 1_796_650_920;
const T: u64 = LIVE_TIME + 14 * 24 * 3600;

/// A file of the repository's `network/` folder, next to `node/` (in the test image too: it is copied to `/network`).
fn network(file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../network").join(file)
}

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("release-fields-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn tool(args: &[&str]) -> String {
    let out = Command::new("python3").arg(network(TOOL)).args(args).output().expect("python3 runs the tool");
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

fn released(dir: &Dir) -> Value {
    let path = dir.0.join("genesis.json");
    std::fs::copy(network(BASE), &path).unwrap();
    let p = path.to_str().unwrap();
    tool(&["add", p, "--time", &LIVE_TIME.to_string(), "--base44", "39168", "--base65", "65720", "--per-word", "42"]);
    tool(&["release-add", p, "--time", &T.to_string()]);
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

fn spec(genesis: &Value) -> ChainSpec {
    ChainSpec::from(serde_json::from_value::<Genesis>(genesis.clone()).expect("the file parses as the node's genesis type"))
}

#[test]
fn the_node_reads_the_release_the_tool_writes() {
    let dir = Dir::new("reads");
    let settings = chain_spec_settings(&spec(&released(&dir))).expect("the node starts on it");
    let schedule = settings.mldsa.expect("ostiaMlDsa");
    let rules = settings.frames.expect("ostiaFrames");
    assert_eq!((schedule.base().time, schedule.base().base44, schedule.base().base65, schedule.base().per_word), (LIVE_TIME, 39168, 65720, 42));
    assert_eq!(schedule.base().l87.map(|l| l.time87), Some(T));
    let [entry] = schedule.prices() else { panic!("one price entry") };
    assert_eq!(entry.time, T);
    assert_eq!(schedule.at(T - 1).base44, 39168);
    assert_eq!(schedule.at(T).base65, entry.base65);
    assert!(ostia_mldsa::serves(0x13, Some(&schedule.at(T - 1)), T - 1));
    assert!(!ostia_mldsa::serves(0x14, Some(&schedule.at(T - 1)), T - 1));
    assert!(ostia_mldsa::serves(0x14, Some(&schedule.at(T)), T));
    assert_eq!(rules.len, 1);
    let rule = rules.entries[0];
    assert_eq!((rule.rev, rule.time), (1, T));
    assert!(rule.gas[0].unwrap() >= ostia_frames::min_verifier_gas(&ostia_frames::VERIFIERS[0], &schedule.at(T), None));
    assert!(rule.gas[1].unwrap() >= ostia_frames::min_verifier_gas(&ostia_frames::VERIFIERS[1], &schedule.at(T), None));
}

#[test]
fn the_node_gives_the_same_schedule_and_rules_as_the_vector_files_of_the_release() {
    let prices: Value = serde_json::from_str(include_str!("../../guest/mldsa/vectors/mldsa-prices.json")).unwrap();
    let frames: Value = serde_json::from_str(include_str!("../../guest/frames/vectors/frames.json")).unwrap();
    let dir = Dir::new("merged");
    let settings = chain_spec_settings(&spec(&released(&dir))).unwrap();
    let s = &prices["settings"];
    let entry = settings.mldsa.unwrap().prices()[0];
    assert_eq!(
        (entry.base44, entry.base65, entry.base87, entry.per_word),
        (s["base44"].as_u64().unwrap(), s["base65"].as_u64().unwrap(), s["base87"].as_u64().unwrap(), s["perWord"].as_u64().unwrap())
    );
    let f = &frames["settings"];
    let rule = settings.frames.unwrap().entries[0];
    assert_eq!(rule.gas, [f["mldsa65Gas"].as_u64(), f["mldsa87Gas"].as_u64(), None]);
}

#[test]
fn the_node_refuses_a_release_that_is_not_one_moment_or_that_is_priced_too_low() {
    let dir = Dir::new("refuses");
    let good = released(&dir);
    let refuses = |edit: &dyn Fn(&mut Value), word: &str| {
        let mut doc = good.clone();
        edit(&mut doc["config"]);
        let err = format!("{:#}", chain_spec_settings(&spec(&doc)).expect_err("the node refuses to start"));
        assert!(err.contains(word), "{word}: {err}");
    };
    refuses(&|c| c["ostiaMlDsa"]["time87"] = json!(T - 1), "Time87NotRuleSetTime");
    refuses(&|c| c["ostiaMlDsa"]["prices"][0]["time"] = json!(T + 1), "PriceTimeNotRuleSetTime");
    refuses(&|c| c["ostiaFrames"][0]["mldsa65Gas"] = json!(1), &format!("VerifierGasBelowCost({:?})", ostia_frames::MLDSA65_VERIFIER));
    refuses(&|c| c["ostiaFrames"][0]["mldsa87Gas"] = json!(1), &format!("VerifierGasBelowCost({:?})", ostia_frames::MLDSA87_VERIFIER));
    refuses(&|c| { c.as_object_mut().unwrap().remove("ostiaFrames"); }, "PricesNeedRuleSet");
}

#[test]
fn the_genesis_with_the_release_removed_is_read_as_before() {
    let dir = Dir::new("removed");
    released(&dir);
    let path = dir.0.join("genesis.json");
    tool(&["release-remove", path.to_str().unwrap()]);
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let settings = chain_spec_settings(&spec(&doc)).unwrap();
    assert!(settings.mldsa.unwrap().prices().is_empty());
    assert!(settings.frames.is_none());
}
