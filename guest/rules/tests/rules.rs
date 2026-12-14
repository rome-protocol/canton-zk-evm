// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
use alloy_genesis::ChainConfig;
use cze_rules::{canonical_encoding, chain_config, check, frames_settings, mldsa_schedule, rules_hash, slhdsa_settings, CHAIN_ID};
use ostia_mldsa::{Level87, Settings};
use serde::{Deserialize, Serialize};
use serde_with::serde_as;

fn recorded() -> String {
    include_str!("../../fixtures/rules-hash.txt").trim().to_string()
}

fn hex(bytes: [u8; 32]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn the_built_in_config_is_this_chain() {
    let ours = chain_config();
    assert_eq!(ours.chain_id, CHAIN_ID);
    assert_eq!(CHAIN_ID, 770101);
    assert_eq!(ours.prague_time, Some(0));
    assert_eq!(ours.osaka_time, Some(0));
}

#[test]
fn the_rules_hash_is_the_recorded_one() {
    assert_eq!(hex(rules_hash(&chain_config())), recorded());
}

// The recorded encoding lets anyone work out the rules hash with `sha256sum`.
#[test]
fn the_canonical_encoding_is_the_recorded_one() {
    let recorded = include_str!("../../fixtures/rules-encoding.json");
    assert_eq!(String::from_utf8(canonical_encoding(&chain_config())).unwrap(), recorded);
}

#[test]
fn it_accepts_the_built_in_config() {
    assert!(check(&chain_config()).is_ok());
}

#[test]
fn it_refuses_another_chain_id() {
    let mut other = chain_config();
    other.chain_id = 1;
    assert!(check(&other).is_err());
}

#[test]
fn it_refuses_another_fork_schedule() {
    let changes: [fn(&mut ChainConfig); 5] = [
        |c| c.prague_time = None,
        |c| c.osaka_time = None,
        |c| c.osaka_time = Some(1),
        |c| c.cancun_time = Some(1),
        |c| c.london_block = Some(1),
    ];
    for change in changes {
        let mut other = chain_config();
        change(&mut other);
        assert!(check(&other).is_err());
    }
}

// The guest reads its chain config in this encoding. It must come out with the same hash.
#[serde_as]
#[derive(Serialize, Deserialize)]
struct AsTheGuestReadsIt {
    #[serde_as(as = "alloy_genesis::serde_bincode_compat::ChainConfig<'_>")]
    config: ChainConfig,
}

#[test]
fn the_hash_survives_the_encoding_the_guest_reads() {
    let wrapped = AsTheGuestReadsIt { config: chain_config() };
    let bytes = bincode::serde::encode_to_vec(&wrapped, bincode::config::standard()).unwrap();
    let (back, _): (AsTheGuestReadsIt, usize) =
        bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
    assert!(check(&back.config).is_ok());
}

// TestNet's chain: the same settings under chain id 770102. A guest is built for one of them, from the genesis file it is given.
const TESTNET_GENESIS: &str = include_str!("../../../network/genesis-770102.json");

fn testnet_config() -> ChainConfig {
    #[derive(Deserialize)]
    struct G {
        config: ChainConfig,
    }
    serde_json::from_str::<G>(TESTNET_GENESIS).unwrap().config
}

#[test]
fn testnet_differs_from_devnet_only_in_the_chain_id() {
    let testnet = testnet_config();
    assert_eq!(testnet.chain_id, 770102);
    let mut as_devnet = testnet.clone();
    as_devnet.chain_id = 770101;
    assert_eq!(canonical_encoding(&as_devnet), canonical_encoding(&chain_config()));
    assert_ne!(rules_hash(&testnet), rules_hash(&chain_config()));
}

#[test]
fn each_chain_refuses_the_other() {
    assert!(check(&testnet_config()).is_err());
    assert!(check(&chain_config()).is_ok());
}

// The ML-DSA precompiles' settings are the chain config's `ostiaMlDsa` object. It is read from the config the guest is
// built for, so it is part of the canonical encoding and so of the rules hash.
fn with_mldsa(value: serde_json::Value) -> ChainConfig {
    let mut config = chain_config();
    config.extra_fields.insert("ostiaMlDsa".to_string(), value);
    config
}

fn settings_json() -> serde_json::Value {
    serde_json::json!({ "time": 1_800_000_000u64, "base44": 39168, "base65": 65720, "perWord": 42 })
}

/// The first entry of the schedule: the settings of the config's own keys (these tests have no price list).
fn mldsa_settings(config: &ChainConfig) -> Result<Option<Settings>, String> {
    Ok(mldsa_schedule(config)?.map(|s| *s.base()))
}

#[test]
fn the_default_genesis_has_no_mldsa_settings() {
    assert_eq!(mldsa_settings(&chain_config()), Ok(None));
}

#[test]
fn the_settings_are_read_from_ostia_mldsa() {
    let s = mldsa_settings(&with_mldsa(settings_json())).unwrap().unwrap();
    assert_eq!(
        s,
        Settings { time: 1_800_000_000, base44: 39168, base65: 65720, per_word: 42, l87: None }
    );
}

fn settings87_json() -> serde_json::Value {
    let mut v = settings_json();
    v["time87"] = serde_json::json!(1_800_003_600u64);
    v["base87"] = serde_json::json!(112_000);
    v
}

#[test]
fn time87_and_base87_are_read_and_are_in_the_rules_hash() {
    let with = with_mldsa(settings87_json());
    assert_eq!(
        mldsa_settings(&with).unwrap().unwrap(),
        Settings {
            time: 1_800_000_000,
            base44: 39168,
            base65: 65720,
            per_word: 42,
            l87: Some(Level87 { time87: 1_800_003_600, base87: 112_000 })
        }
    );
    assert_ne!(rules_hash(&with), rules_hash(&with_mldsa(settings_json())));
    let enc = String::from_utf8(canonical_encoding(&with)).unwrap();
    assert!(enc.contains(r#""ostiaMlDsa":{"base44":39168,"base65":65720,"base87":112000,"perWord":42,"time":1800000000,"time87":1800003600}"#));
    for key in ["time87", "base87"] {
        let mut v = settings87_json();
        v[key] = serde_json::json!(v[key].as_u64().unwrap() + 1);
        assert_ne!(rules_hash(&with_mldsa(v)), rules_hash(&with), "{key}");
    }
}

#[test]
fn a_level_alone_or_starting_before_the_time_is_refused() {
    for key in ["time87", "base87"] {
        let mut v = settings87_json();
        v.as_object_mut().unwrap().remove(key);
        assert!(mldsa_settings(&with_mldsa(v)).is_err(), "{key} alone");
    }
    let mut v = settings87_json();
    v["time87"] = serde_json::json!(1_799_999_999u64);
    assert!(mldsa_settings(&with_mldsa(v)).is_err(), "time87 below time");
}

#[test]
fn the_settings_are_in_the_rules_hash() {
    let base = rules_hash(&chain_config());
    let with = with_mldsa(settings_json());
    assert_ne!(rules_hash(&with), base);
    let enc = String::from_utf8(canonical_encoding(&with)).unwrap();
    assert!(enc.contains(r#""ostiaMlDsa":{"base44":39168,"base65":65720,"perWord":42,"time":1800000000}"#));
    // Each setting changes the hash.
    for key in ["time", "base44", "base65", "perWord"] {
        let mut v = settings_json();
        v[key] = serde_json::json!(v[key].as_u64().unwrap() + 1);
        assert_ne!(rules_hash(&with_mldsa(v)), rules_hash(&with), "{key}");
    }
}

#[test]
fn a_guest_built_with_settings_refuses_a_config_without_or_with_other_settings() {
    // `check` compares against the built-in config; model that with the encoding comparison it makes.
    let ours = canonical_encoding(&with_mldsa(settings_json()));
    assert_ne!(ours, canonical_encoding(&chain_config()));
    let mut other = settings_json();
    other["time"] = serde_json::json!(1);
    assert_ne!(ours, canonical_encoding(&with_mldsa(other)));
}

#[test]
fn the_settings_survive_the_encoding_the_guest_reads() {
    let wrapped = AsTheGuestReadsIt { config: with_mldsa(settings_json()) };
    let bytes = bincode::serde::encode_to_vec(&wrapped, bincode::config::standard()).unwrap();
    let (back, _): (AsTheGuestReadsIt, usize) =
        bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
    assert_eq!(rules_hash(&back.config), rules_hash(&with_mldsa(settings_json())));
    assert_eq!(mldsa_settings(&back.config), mldsa_settings(&with_mldsa(settings_json())));
}

// All four settings or none; no other key; each a whole number that fits u64. Anything else is an error, never a default.
fn bad_cases() -> Vec<serde_json::Value> {
    let mut cases = vec![
        serde_json::json!({}),
        serde_json::json!(null),
        serde_json::json!(42),
        serde_json::json!("x"),
        serde_json::json!([1, 2, 3, 4]),
    ];
    for key in ["time", "base44", "base65", "perWord"] {
        let mut v = settings_json();
        v.as_object_mut().unwrap().remove(key);
        cases.push(v);
        let mut v = settings_json();
        v[key] = serde_json::json!("1");
        cases.push(v);
        let mut v = settings_json();
        v[key] = serde_json::json!(-1);
        cases.push(v);
        let mut v = settings_json();
        v[key] = serde_json::json!(1.5);
        cases.push(v);
    }
    let mut v = settings_json();
    v["extra"] = serde_json::json!(1);
    cases.push(v);
    let mut v = settings_json();
    v["per_word"] = serde_json::json!(42); // the snake-case spelling is not accepted
    cases.push(v);
    cases
}

#[test]
fn partial_unknown_or_wrongly_typed_settings_are_refused() {
    for case in bad_cases() {
        assert!(mldsa_settings(&with_mldsa(case.clone())).is_err(), "{case}");
    }
}

// The guest and the node read the field with one parser, the core crate's: what it refuses the guest refuses, and what it reads the guest reads alike.
#[test]
fn the_guest_reads_the_field_with_the_crates_parser() {
    let crate_reads = |v: &serde_json::Value| ostia_mldsa::settings_from_config(&serde_json::json!({ "ostiaMlDsa": v }));
    let mut cases = bad_cases();
    cases.push(settings_json());
    cases.push(settings87_json());
    let mut max = settings_json();
    max["time"] = serde_json::json!(u64::MAX);
    cases.push(max);
    for case in cases {
        let ours = mldsa_settings(&with_mldsa(case.clone()));
        let theirs = crate_reads(&case);
        assert_eq!(ours.is_ok(), theirs.is_ok(), "{case}");
        if let (Ok(a), Ok(b)) = (ours, theirs) {
            assert_eq!(a, b, "{case}");
        }
    }
}

// The frame transactions' rule sets are the chain config's `ostiaFrames` list, read with the core crate's own parser (the node's too). Like
// `ostiaMlDsa` it is part of the canonical encoding and so of the rules hash.
fn with_frames(frames: serde_json::Value) -> ChainConfig {
    let mut config = with_mldsa(settings87_json());
    config.extra_fields.insert("ostiaFrames".to_string(), frames);
    config
}

fn frames_json() -> serde_json::Value {
    serde_json::json!([{ "rev": 1, "time": 1_800_003_600u64, "mldsa65Gas": 66_200, "mldsa87Gas": 112_600 }])
}

#[test]
fn the_default_genesis_has_no_frame_rule_sets() {
    assert_eq!(frames_settings(&chain_config()), Ok(None));
}

#[test]
fn the_rule_sets_are_read_from_ostia_frames() {
    let s = frames_settings(&with_frames(frames_json())).unwrap().unwrap();
    assert_eq!(s.len, 1);
    assert_eq!(s.entries[0].rev, 1);
    assert_eq!(s.entries[0].time, 1_800_003_600);
    assert_eq!(s.entries[0].gas, [Some(66_200), Some(112_600), None]);
}

#[test]
fn a_rev_2_rule_set_is_read_and_is_in_the_rules_hash() {
    let rev_2 = serde_json::json!([{ "rev": 2, "time": 1_800_003_600u64, "verifiers": { "0x7713": 66_200, "0x7714": 112_600 } }]);
    let s = frames_settings(&with_frames(rev_2.clone())).unwrap().unwrap();
    assert_eq!((s.entries[0].rev, s.entries[0].gas), (2, [Some(66_200), Some(112_600), None]));
    assert_ne!(rules_hash(&with_frames(rev_2)), rules_hash(&with_frames(frames_json())));
}

#[test]
fn the_rule_sets_are_in_the_rules_hash() {
    let without = with_mldsa(settings87_json());
    let with = with_frames(frames_json());
    assert_ne!(rules_hash(&with), rules_hash(&without));
    let enc = String::from_utf8(canonical_encoding(&with)).unwrap();
    assert!(enc.contains(r#""ostiaFrames":[{"mldsa65Gas":66200,"mldsa87Gas":112600,"rev":1,"time":1800003600}]"#));
    for key in ["time", "mldsa65Gas", "mldsa87Gas"] {
        let mut v = frames_json();
        v[0][key] = serde_json::json!(v[0][key].as_u64().unwrap() + 1);
        assert_ne!(rules_hash(&with_frames(v)), rules_hash(&with), "{key}");
    }
}

#[test]
fn a_rule_set_with_no_ml_dsa_settings_or_before_their_time_or_below_the_cost_is_refused() {
    // No ostiaMlDsa at all.
    let mut config = chain_config();
    config.extra_fields.insert("ostiaFrames".to_string(), frames_json());
    assert!(frames_settings(&config).is_err(), "no ostiaMlDsa");
    // Starts before time87.
    let mut v = frames_json();
    v[0]["time"] = serde_json::json!(1_800_003_599u64);
    assert!(frames_settings(&with_frames(v)).is_err(), "before time87");
    // A verifier's gas below the cost of the precompile it runs plus the keccak of the key.
    let mut v = frames_json();
    v[0]["mldsa65Gas"] = serde_json::json!(66_157);
    assert!(frames_settings(&with_frames(v)).is_err(), "mldsa65Gas below cost");
    let mut v = frames_json();
    v[0]["mldsa87Gas"] = serde_json::json!(112_557);
    assert!(frames_settings(&with_frames(v)).is_err(), "mldsa87Gas below cost");
    // The cost itself is accepted.
    let mut v = frames_json();
    v[0]["mldsa65Gas"] = serde_json::json!(66_158);
    v[0]["mldsa87Gas"] = serde_json::json!(112_558);
    assert!(frames_settings(&with_frames(v)).is_ok());
}

#[test]
fn partial_unknown_or_wrongly_typed_rule_sets_are_refused() {
    let cases = [
        serde_json::json!({}),
        serde_json::json!(null),
        serde_json::json!(42),
        serde_json::json!([1]),
        serde_json::json!([{ "rev": 1, "time": 1_800_003_600u64, "mldsa65Gas": 66_200 }]),
        serde_json::json!([{ "rev": 2, "time": 1_800_003_600u64, "mldsa65Gas": 66_200, "mldsa87Gas": 112_600 }]),
        serde_json::json!([{ "rev": 1, "time": 1_800_003_600u64, "mldsa65Gas": 66_200, "mldsa87Gas": 112_600, "extra": 1 }]),
        serde_json::json!([{ "rev": 1, "time": "1", "mldsa65Gas": 66_200, "mldsa87Gas": 112_600 }]),
    ];
    for case in cases {
        assert!(frames_settings(&with_frames(case.clone())).is_err(), "{case}");
    }
}

// The guest and the node read the field with one parser, the core crate's: what it refuses the guest refuses, and what it reads the guest reads alike.
#[test]
fn the_guest_reads_ostia_frames_with_the_crates_parser() {
    let mldsa = mldsa_settings(&with_mldsa(settings87_json())).unwrap().unwrap();
    let cases = [frames_json(), serde_json::json!([]), serde_json::json!({}), serde_json::json!([{ "rev": 1 }])];
    for case in cases {
        let ours = frames_settings(&with_frames(case.clone()));
        let theirs = ostia_frames::settings_from_config(&serde_json::json!({ "ostiaFrames": case }), Some(&ostia_frames::MlDsaSchedule::single(mldsa)), None);
        assert_eq!(ours.is_ok(), theirs.is_ok(), "{case}");
        if let (Ok(a), Ok(b)) = (ours, theirs) {
            assert_eq!(a, b, "{case}");
        }
    }
}

// The SLH-DSA precompiles' settings are the chain config's `ostiaSlhDsa` object, read with the SLH-DSA crate's own parser (the node's too). Like `ostiaMlDsa` it is part of the
// canonical encoding and so of the rules hash, and a rule set that holds `0x7715` needs it.
fn with_slhdsa(value: serde_json::Value) -> ChainConfig {
    let mut config = chain_config();
    config.extra_fields.insert("ostiaSlhDsa".to_string(), value);
    config
}

fn slhdsa_json() -> serde_json::Value {
    serde_json::json!({ "time": 1_800_003_600u64, "base128s": 31_113, "base192s": 91_255, "base256s": 136_595, "perWord": 30 })
}

#[test]
fn the_slhdsa_settings_are_read_from_ostia_slhdsa_and_are_in_the_rules_hash() {
    assert_eq!(slhdsa_settings(&chain_config()), Ok(None));
    let s = slhdsa_settings(&with_slhdsa(slhdsa_json())).unwrap().unwrap();
    assert_eq!(
        s,
        ostia_slhdsa::Settings { time: 1_800_003_600, base128s: 31_113, base192s: 91_255, base256s: 136_595, per_word: 30 }
    );
    let with = with_slhdsa(slhdsa_json());
    assert_ne!(rules_hash(&with), rules_hash(&chain_config()));
    for key in ["time", "base128s", "base192s", "base256s", "perWord"] {
        let mut v = slhdsa_json();
        v[key] = serde_json::json!(v[key].as_u64().unwrap() + 1);
        assert_ne!(rules_hash(&with_slhdsa(v)), rules_hash(&with), "{key}");
    }
}

#[test]
fn the_guest_reads_ostia_slhdsa_with_the_crates_parser() {
    let mut cases = vec![serde_json::json!({}), serde_json::json!(null), serde_json::json!(42), serde_json::json!([1, 2, 3, 4, 5]), slhdsa_json()];
    for key in ["time", "base128s", "base192s", "base256s", "perWord"] {
        let mut v = slhdsa_json();
        v.as_object_mut().unwrap().remove(key);
        cases.push(v);
        let mut v = slhdsa_json();
        v[key] = serde_json::json!("1");
        cases.push(v);
        let mut v = slhdsa_json();
        v[key] = serde_json::json!(-1);
        cases.push(v);
    }
    let mut v = slhdsa_json();
    v["extra"] = serde_json::json!(1);
    cases.push(v);
    for case in cases {
        let theirs = ostia_slhdsa::settings_from_config(&serde_json::json!({ "ostiaSlhDsa": case }));
        let ours = slhdsa_settings(&with_slhdsa(case.clone()));
        assert_eq!(ours.is_err(), theirs.is_err(), "{case}");
        if let Ok(theirs) = theirs {
            assert_eq!(ours, Ok(theirs), "{case}");
        }
    }
}

#[test]
fn a_rule_set_that_holds_0x7715_needs_ostia_slhdsa_from_its_time() {
    let rev_2 = |time: u64| serde_json::json!([{ "rev": 2, "time": time, "verifiers": { "0x7713": 66_200, "0x7714": 112_600, "0x7715": 31_200 } }]);
    let with = |time: u64, slhdsa: serde_json::Value| {
        let mut config = with_frames(rev_2(time));
        config.extra_fields.insert("ostiaSlhDsa".to_string(), slhdsa);
        config
    };
    let s = frames_settings(&with(1_800_003_600, slhdsa_json())).unwrap().unwrap();
    assert_eq!(s.entries[0].gas, [Some(66_200), Some(112_600), Some(31_200)]);
    // Before its time, and with no `ostiaSlhDsa` at all: the rule set is refused.
    let mut early = slhdsa_json();
    early["time"] = serde_json::json!(1_800_003_601u64);
    assert!(frames_settings(&with(1_800_003_600, early)).is_err(), "before the SLH-DSA time");
    assert!(frames_settings(&with_frames(rev_2(1_800_003_600))).is_err(), "no ostiaSlhDsa");
    // A gas below the floor (31,113 + 30 + 36 = 31,179) is refused.
    let mut v = rev_2(1_800_003_600);
    v[0]["verifiers"]["0x7715"] = serde_json::json!(31_178);
    let mut config = with_frames(v);
    config.extra_fields.insert("ostiaSlhDsa".to_string(), slhdsa_json());
    assert!(frames_settings(&config).is_err(), "0x7715 gas below cost");
}
