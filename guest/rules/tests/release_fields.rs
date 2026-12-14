// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The genesis fields of the frame transaction release, written by `network/mldsa-fields.py` (`release-add`), and release 2's (`release2-add`: `ostiaSlhDsa` and
//! the rev-2 entry), are read by the guest's own readers (`mldsa_schedule`, `slhdsa_settings` and `frames_settings`, the code the guest runs on its chain config).
//! The tool is run here, so the file read is the file it writes.
use alloy_genesis::{ChainConfig, Genesis};
use cze_rules::{frames_settings, mldsa_schedule, slhdsa_settings};
use ostia_frames::{min_verifier_gas, rules_at, ConfigError, PriceEntry, ScheduleConfigError, VERIFIERS};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

const TOOL: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../network/mldsa-fields.py");
const BASE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../network/genesis.json");
/// The settings in force before the release, and the release time of the tests.
const LIVE_TIME: u64 = 1_796_650_920;
const T: u64 = LIVE_TIME + 14 * 24 * 3600;
const T2: u64 = T + 14 * 24 * 3600;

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
    let out = Command::new("python3").arg(TOOL).args(args).output().expect("python3 runs the tool");
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

/// The chain's genesis with the settings in force, as the tool's own `add` writes them.
fn live(dir: &Dir) -> PathBuf {
    let path = dir.0.join("genesis.json");
    std::fs::copy(BASE, &path).unwrap();
    let time = LIVE_TIME.to_string();
    tool(&["add", path.to_str().unwrap(), "--time", &time, "--base44", "39168", "--base65", "65720", "--per-word", "42"]);
    path
}

fn released(dir: &Dir) -> PathBuf {
    let path = live(dir);
    tool(&["release-add", path.to_str().unwrap(), "--time", &T.to_string()]);
    path
}

/// Release 1 and then release 2, as the tool writes them.
fn released2(dir: &Dir) -> PathBuf {
    let path = released(dir);
    tool(&["release2-add", path.to_str().unwrap(), "--time", &T2.to_string()]);
    path
}

fn config_of(text: &str) -> ChainConfig {
    serde_json::from_str::<Genesis>(text).expect("the genesis file parses as the guest's genesis type").config
}

fn config(path: &Path) -> ChainConfig {
    config_of(&std::fs::read_to_string(path).unwrap())
}

#[test]
fn the_guest_reads_the_release_the_tool_writes() {
    let dir = Dir::new("reads");
    let c = config(&released(&dir));
    let schedule = mldsa_schedule(&c).expect("the price list is valid").expect("ostiaMlDsa");
    let rules = frames_settings(&c).expect("the rule set is valid against the prices").expect("ostiaFrames");
    // the first entry is the settings in force, with 0x14 starting at T
    let base = schedule.base();
    assert_eq!((base.time, base.base44, base.base65, base.per_word), (LIVE_TIME, 39168, 65720, 42));
    assert_eq!(base.l87.map(|l| l.time87), Some(T));
    // one price entry, at T, and the block before it is priced as today
    let [entry] = schedule.prices() else { panic!("one price entry") };
    assert_eq!(entry.time, T);
    assert_eq!(schedule.at(T - 1).base44, 39168);
    assert_eq!(schedule.at(T).base44, entry.base44);
    assert_eq!(schedule.at(T).per_word, entry.per_word);
    // 0x12 and 0x13 are there already, 0x14 starts with the new prices and rule set 1
    assert!(ostia_mldsa::serves(0x13, Some(&schedule.at(T - 1)), T - 1));
    assert!(!ostia_mldsa::serves(0x14, Some(&schedule.at(T - 1)), T - 1));
    assert!(ostia_mldsa::serves(0x14, Some(&schedule.at(T)), T));
    assert_eq!(rules.len, 1);
    let rule = rules.entries[0];
    assert_eq!((rule.rev, rule.time), (1, T));
    // the verifiers' gas is at least what each verifier costs under the prices in force from T (the reader refuses less; this is the same function, read directly)
    assert!(rule.gas[0].unwrap() >= min_verifier_gas(&VERIFIERS[0], &schedule.at(T), None));
    assert!(rule.gas[1].unwrap() >= min_verifier_gas(&VERIFIERS[1], &schedule.at(T), None));
}

#[test]
fn what_the_tool_writes_is_the_merged_release_in_the_readers_types() {
    // The values the readers hold are the ones of the merged vector files: the schedule's prices file and the frame vectors' settings.
    let prices: Value = serde_json::from_str(include_str!("../../mldsa/vectors/mldsa-prices.json")).unwrap();
    let frames: Value = serde_json::from_str(include_str!("../../frames/vectors/frames.json")).unwrap();
    let dir = Dir::new("merged");
    let c = config(&released(&dir));
    let schedule = mldsa_schedule(&c).unwrap().unwrap();
    let rules = frames_settings(&c).unwrap().unwrap();
    let s = &prices["settings"];
    let want = PriceEntry {
        time: T,
        base44: s["base44"].as_u64().unwrap(),
        base65: s["base65"].as_u64().unwrap(),
        base87: s["base87"].as_u64().unwrap(),
        per_word: s["perWord"].as_u64().unwrap(),
    };
    assert_eq!(schedule.prices(), [want]);
    let f = &frames["settings"];
    assert_eq!(rules.entries[0].gas, [f["mldsa65Gas"].as_u64(), f["mldsa87Gas"].as_u64(), None]);
}

#[test]
fn the_genesis_with_the_release_removed_is_read_as_before() {
    let dir = Dir::new("removed");
    let path = released(&dir);
    tool(&["release-remove", path.to_str().unwrap()]);
    let c = config(&path);
    let schedule = mldsa_schedule(&c).unwrap().unwrap();
    assert!(schedule.prices().is_empty());
    assert_eq!(schedule.base().l87, None);
    assert_eq!(frames_settings(&c), Ok(None));
}

/// The released config with one edit, read by the guest's readers: the control that shows they check what the tool must write.
fn edited(edit: impl Fn(&mut Value)) -> (Result<Option<ostia_frames::MlDsaSchedule>, String>, Result<Option<ostia_frames::Settings>, String>) {
    let dir = Dir::new("edited");
    let mut doc: Value = serde_json::from_str(&std::fs::read_to_string(released(&dir)).unwrap()).unwrap();
    edit(&mut doc["config"]);
    let c = config_of(&doc.to_string());
    (mldsa_schedule(&c), frames_settings(&c))
}

#[test]
fn the_guests_readers_refuse_a_release_that_is_not_one_moment_or_that_is_priced_too_low() {
    let (_, frames) = edited(|c| c["ostiaMlDsa"]["time87"] = json!(T - 1));
    assert!(frames.unwrap_err().contains(&format!("{:?}", ConfigError::Time87NotRuleSetTime)));
    let (_, frames) = edited(|c| c["ostiaMlDsa"]["prices"][0]["time"] = json!(T + 1));
    assert!(frames.unwrap_err().contains(&format!("{:?}", ConfigError::PriceTimeNotRuleSetTime)));
    let (_, frames) = edited(|c| c["ostiaFrames"][0]["mldsa65Gas"] = json!(1));
    assert!(frames.unwrap_err().contains(&format!("{:?}", ConfigError::VerifierGasBelowCost(ostia_frames::MLDSA65_VERIFIER))));
    let (_, frames) = edited(|c| c["ostiaFrames"][0]["mldsa87Gas"] = json!(1));
    assert!(frames.unwrap_err().contains(&format!("{:?}", ConfigError::VerifierGasBelowCost(ostia_frames::MLDSA87_VERIFIER))));
    let (_, frames) = edited(|c| {
        c.as_object_mut().unwrap().remove("ostiaFrames");
    });
    assert!(frames.unwrap_err().contains(&format!("{:?}", ConfigError::PricesNeedRuleSet)));
    // a price list in a genesis for a reader that does not know it is refused by the ML-DSA crate's own reader as an unknown key; the schedule reader takes it
    let (schedule, _) = edited(|c| c["ostiaMlDsa"]["prices"][0]["extra"] = json!(1));
    assert!(schedule.unwrap_err().contains(&format!("{:?}", ScheduleConfigError::PriceUnknownKey)));
}

#[test]
fn the_guest_reads_release_2_the_tool_writes() {
    let dir = Dir::new("reads2");
    let c = config(&released2(&dir));
    let schedule = mldsa_schedule(&c).expect("the price list is valid").expect("ostiaMlDsa");
    let slh = slhdsa_settings(&c).expect("ostiaSlhDsa is valid").expect("ostiaSlhDsa");
    let rules = frames_settings(&c).expect("the rule sets are valid against the prices and the SLH-DSA settings").expect("ostiaFrames");
    assert_eq!(slh.time, T2);
    for addr in [ostia_slhdsa::ADDR_SLHDSA128S, ostia_slhdsa::ADDR_SLHDSA192S, ostia_slhdsa::ADDR_SLHDSA256S] {
        assert!(!ostia_slhdsa::serves(addr, Some(&slh), T2 - 1), "{addr:#x} before T2");
        assert!(ostia_slhdsa::serves(addr, Some(&slh), T2), "{addr:#x} at T2");
    }
    assert_eq!(rules.len, 2);
    let (one, two) = (rules.entries[0], rules.entries[1]);
    assert_eq!((one.rev, one.time), (1, T));
    assert_eq!((two.rev, two.time), (2, T2));
    // 0x7713 and 0x7714 carry rule set 1's gas; 0x7715 is held, and at least its cost under the figures in force
    assert_eq!(two.gas[..2], one.gas[..2]);
    assert!(two.gas[2].unwrap() >= min_verifier_gas(&VERIFIERS[2], &schedule.at(T2), Some(&slh)));
    // rule set 1 is in force up to T2 - 1, rule set 2 from T2
    let in_force = |t: u64| rules_at(Some(&rules), Some(&schedule.at(t)), Some(&slh), t).map(|r| r.entry.rev);
    assert_eq!((in_force(T - 1), in_force(T), in_force(T2 - 1), in_force(T2)), (None, Some(1), Some(1), Some(2)));
}

#[test]
fn the_genesis_with_release_2_removed_is_read_as_release_1() {
    let dir = Dir::new("removed2");
    let path = released2(&dir);
    tool(&["release2-remove", path.to_str().unwrap()]);
    let c = config(&path);
    assert_eq!(slhdsa_settings(&c), Ok(None));
    assert_eq!(frames_settings(&c).unwrap().unwrap().len, 1);
}

#[test]
fn the_guests_readers_refuse_release_2_that_is_not_one_moment_or_that_is_priced_too_low() {
    let dir = Dir::new("refuses2");
    let good: Value = serde_json::from_str(&std::fs::read_to_string(released2(&dir)).unwrap()).unwrap();
    let frames = |edit: &dyn Fn(&mut Value)| {
        let mut doc = good.clone();
        edit(&mut doc["config"]);
        let c = config_of(&doc.to_string());
        (slhdsa_settings(&c), frames_settings(&c))
    };
    let not_served = format!("{:?}", ConfigError::PrecompileNotServed(VERIFIERS[2].address));
    let (_, f) = frames(&|c| c["ostiaSlhDsa"]["time"] = json!(T2 + 1));
    assert!(f.unwrap_err().contains(&not_served));
    let (_, f) = frames(&|c| {
        c.as_object_mut().unwrap().remove("ostiaSlhDsa");
    });
    assert!(f.unwrap_err().contains(&not_served));
    let (_, f) = frames(&|c| c["ostiaFrames"][1]["verifiers"]["0x7715"] = json!(1));
    assert!(f.unwrap_err().contains(&format!("{:?}", ConfigError::VerifierGasBelowCost(VERIFIERS[2].address))));
    let (slh, _) = frames(&|c| c["ostiaSlhDsa"]["extra"] = json!(1));
    assert!(slh.unwrap_err().contains(&format!("{:?}", ostia_slhdsa::ConfigError::UnknownKey)));
}
