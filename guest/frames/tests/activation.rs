// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! C25: the activation rule, and the `ostiaFrames` settings read from the chain config.
mod common;
use common::*;
use ostia_frames::*;

fn settings(entries: &[RuleEntry]) -> Settings {
    let mut s = Settings {
        len: entries.len(),
        entries: [entry(); MAX_RULE_SETS],
    };
    s.entries[..entries.len()].copy_from_slice(entries);
    s
}

fn at(rev: u32, time: u64) -> RuleEntry {
    RuleEntry {
        rev,
        time,
        ..entry()
    }
}

#[test]
fn c25_one_second_before_t() {
    let s = settings(&[at(1, 1000)]);
    let m = mldsa();
    assert!(rules_at(Some(&s), Some(&m), 999).is_none());
}

#[test]
fn c25_exactly_at_t() {
    let s = settings(&[at(1, 1000)]);
    let m = mldsa();
    let r = rules_at(Some(&s), Some(&m), 1000).unwrap();
    assert_eq!(r.entry, at(1, 1000));
    assert_eq!(r.mldsa, m);
    assert!(rules_at(Some(&s), Some(&m), 1001).is_some());
}

#[test]
fn c25_no_settings() {
    assert!(rules_at(None, Some(&mldsa()), u64::MAX).is_none());
    let empty = settings(&[]);
    assert!(rules_at(Some(&empty), Some(&mldsa()), u64::MAX).is_none());
    // Without the ML-DSA settings the verifiers cannot run: the transaction type is off.
    let s = settings(&[at(1, 0)]);
    assert!(rules_at(Some(&s), None, 5).is_none());
}

#[test]
fn c25_greatest_time_not_above() {
    let s = settings(&[at(1, 100), at(2, 200), at(3, 300)]);
    let m = mldsa();
    let rev = |t| rules_at(Some(&s), Some(&m), t).map(|r| r.entry.rev);
    assert_eq!(rev(99), None);
    assert_eq!(rev(100), Some(1));
    assert_eq!(rev(199), Some(1));
    assert_eq!(rev(200), Some(2));
    assert_eq!(rev(299), Some(2));
    assert_eq!(rev(300), Some(3));
    assert_eq!(rev(u64::MAX), Some(3));
}

#[test]
fn c25_old_block_reexecutes_under_rule_set_1() {
    // A block from before rule set 2 still gets rule set 1's values, whatever the head says.
    let mut e2 = at(2, 500);
    e2.mldsa65_gas = 99_999;
    let s = settings(&[at(1, 100), e2]);
    let r = rules_at(Some(&s), Some(&mldsa()), 499).unwrap();
    assert_eq!(r.entry.rev, 1);
    assert_eq!(verifier_gas(&r, Verifier::MlDsa65), 66_200);
    let r = rules_at(Some(&s), Some(&mldsa()), 500).unwrap();
    assert_eq!(verifier_gas(&r, Verifier::MlDsa65), 99_999);
}

#[test]
fn verifier_gas_follows_the_entry() {
    let r = rules();
    assert_eq!(verifier_gas(&r, Verifier::MlDsa65), 66_200);
    assert_eq!(verifier_gas(&r, Verifier::MlDsa87), 112_600);
}

#[test]
fn min_verifier_gas_of_the_live_settings() {
    assert_eq!(min_verifier_gas(Verifier::MlDsa65, &mldsa()), 66_158);
    // 0x14's gas for the 7,251-byte input (112,000 + 42) plus the key's hash (30 + 6 * 81).
    assert_eq!(min_verifier_gas(Verifier::MlDsa87, &mldsa()), 112_558);
    // Settings with no ML-DSA-87: 0x14 costs u64::MAX, so no gas value covers it.
    let no87 = ostia_mldsa::Settings {
        l87: None,
        ..mldsa()
    };
    assert_eq!(min_verifier_gas(Verifier::MlDsa87, &no87), u64::MAX);
}

#[cfg(feature = "config")]
mod config {
    use super::*;
    use serde_json::{json, Value};

    /// The one-entry schedule of these settings: a chain with no price list.
    fn sc(m: &ostia_mldsa::Settings) -> MlDsaSchedule {
        MlDsaSchedule::single(*m)
    }

    fn good() -> Value {
        json!({"ostiaFrames": [{"rev": 1, "time": 1000, "mldsa65Gas": 66200, "mldsa87Gas": 112600}]})
    }

    fn read(v: &Value) -> Result<Option<Settings>, ConfigError> {
        let m = ostia_mldsa::Settings {
            time: 10,
            ..mldsa()
        };
        settings_from_config(v, Some(&sc(&m)))
    }

    #[test]
    fn a_good_field() {
        let s = read(&good()).unwrap().unwrap();
        assert_eq!(s.len, 1);
        assert_eq!(
            s.entries[0],
            RuleEntry {
                rev: 1,
                time: 1000,
                mldsa65_gas: 66_200,
                mldsa87_gas: 112_600
            }
        );
    }

    #[test]
    fn absent_field_is_none() {
        assert_eq!(read(&json!({})), Ok(None));
        assert_eq!(read(&json!({"ostiaMlDsa": {}})), Ok(None));
        // Without the ML-DSA settings an absent field is still fine.
        assert_eq!(settings_from_config(&json!({}), None), Ok(None));
    }

    #[test]
    fn shapes() {
        assert_eq!(read(&json!(5)), Err(ConfigError::NotAConfig));
        assert_eq!(
            read(&json!({"ostiaFrames": {}})),
            Err(ConfigError::NotAnArray)
        );
        assert_eq!(
            read(&json!({"ostiaFrames": [5]})),
            Err(ConfigError::NotAnObject)
        );
        assert_eq!(read(&json!({"ostiaFrames": []})).unwrap().unwrap().len, 0);
    }

    #[test]
    fn each_entry_has_exactly_the_four_keys() {
        for k in ["rev", "time", "mldsa65Gas", "mldsa87Gas"] {
            let mut v = good();
            v["ostiaFrames"][0].as_object_mut().unwrap().remove(k);
            let want = match k {
                "rev" => "rev",
                "time" => "time",
                "mldsa65Gas" => "mldsa65Gas",
                _ => "mldsa87Gas",
            };
            assert_eq!(read(&v), Err(ConfigError::MissingKey(want)));
        }
        let mut v = good();
        v["ostiaFrames"][0]["extra"] = json!(1);
        assert_eq!(read(&v), Err(ConfigError::UnknownKey));
        for bad in [json!("1"), json!(-1), json!(1.5), json!(null)] {
            let mut v = good();
            v["ostiaFrames"][0]["time"] = bad;
            assert_eq!(read(&v), Err(ConfigError::BadValue("time")));
        }
    }

    #[test]
    fn rev_and_time_order() {
        let mut v = good();
        v["ostiaFrames"][0]["rev"] = json!(2);
        assert_eq!(read(&v), Err(ConfigError::UnknownRev(2)));
        let two = json!({"ostiaFrames": [
            {"rev": 1, "time": 1000, "mldsa65Gas": 66200, "mldsa87Gas": 112600},
            {"rev": 1, "time": 2000, "mldsa65Gas": 66200, "mldsa87Gas": 112600}]});
        assert_eq!(read(&two), Err(ConfigError::RevNotIncreasing));
        let five = json!({"ostiaFrames": [{}, {}, {}, {}, {}]});
        assert_eq!(read(&five), Err(ConfigError::TooManyRuleSets));
    }

    #[test]
    fn needs_the_mldsa_settings_and_their_time() {
        assert_eq!(
            settings_from_config(&good(), None),
            Err(ConfigError::NeedsMlDsa)
        );
        let late = ostia_mldsa::Settings {
            time: 1001,
            ..mldsa()
        };
        assert_eq!(
            settings_from_config(&good(), Some(&sc(&late))),
            Err(ConfigError::StartsBeforeMlDsaTime)
        );
        let exact = ostia_mldsa::Settings {
            time: 1000,
            ..mldsa()
        };
        assert!(settings_from_config(&good(), Some(&sc(&exact))).is_ok());
    }

    #[test]
    fn needs_the_level_87_settings_and_their_time() {
        // `ostiaMlDsa` with no `time87` and `base87`: the rule set needs both.
        let no87 = ostia_mldsa::Settings {
            l87: None,
            ..mldsa()
        };
        assert_eq!(
            settings_from_config(&good(), Some(&sc(&no87))),
            Err(ConfigError::NeedsMlDsa)
        );
        let at = |time87| ostia_mldsa::Settings {
            l87: Some(ostia_mldsa::Level87 {
                time87,
                base87: 112_000,
            }),
            ..mldsa()
        };
        assert_eq!(
            settings_from_config(&good(), Some(&sc(&at(1001)))),
            Err(ConfigError::StartsBeforeTime87)
        );
        assert!(settings_from_config(&good(), Some(&sc(&at(1000)))).is_ok());
        // An entry that starts before `time` and one that starts before `time87` are told apart.
        let both = ostia_mldsa::Settings {
            time: 1001,
            ..at(1001)
        };
        assert_eq!(
            settings_from_config(&good(), Some(&sc(&both))),
            Err(ConfigError::StartsBeforeMlDsaTime)
        );
    }

    #[test]
    fn the_87_gas_may_not_be_below_the_cost() {
        let mut v = good();
        v["ostiaFrames"][0]["mldsa87Gas"] = json!(112_557);
        assert_eq!(read(&v), Err(ConfigError::Mldsa87GasBelowCost));
        v["ostiaFrames"][0]["mldsa87Gas"] = json!(112_558);
        assert!(read(&v).is_ok());
        v["ostiaFrames"][0]["mldsa87Gas"] = json!(u64::MAX);
        assert!(read(&v).is_ok());
        // The 65 value is judged first, then the 87 value, each against its own cost.
        v["ostiaFrames"][0]["mldsa87Gas"] = json!(0);
        v["ostiaFrames"][0]["mldsa65Gas"] = json!(66_157);
        assert_eq!(read(&v), Err(ConfigError::Mldsa65GasBelowCost));
        // The base of the settings counts: a higher base87 raises the bar.
        let high = ostia_mldsa::Settings {
            l87: Some(ostia_mldsa::Level87 {
                time87: 0,
                base87: 120_000,
            }),
            time: 10,
            ..mldsa()
        };
        assert_eq!(
            settings_from_config(&good(), Some(&sc(&high))),
            Err(ConfigError::Mldsa87GasBelowCost)
        );
    }

    #[test]
    fn the_65_gas_may_not_be_below_the_cost() {
        let mut v = good();
        v["ostiaFrames"][0]["mldsa65Gas"] = json!(66_157);
        assert_eq!(read(&v), Err(ConfigError::Mldsa65GasBelowCost));
        v["ostiaFrames"][0]["mldsa65Gas"] = json!(66_158);
        assert!(read(&v).is_ok());
        v["ostiaFrames"][0]["mldsa65Gas"] = json!(u64::MAX);
        assert!(read(&v).is_ok());
    }

    #[test]
    fn from_a_genesis_file() {
        let g = json!({"config": {"ostiaMlDsa": {}, "ostiaFrames": [
            {"rev": 1, "time": 1000, "mldsa65Gas": 66200, "mldsa87Gas": 112600}]}});
        let m = mldsa();
        let s = settings_from_genesis(&g.to_string(), Some(&sc(&m)))
            .unwrap()
            .unwrap();
        assert_eq!(s.entries[0].time, 1000);
        assert_eq!(
            settings_from_genesis("{}", Some(&sc(&m))),
            Err(ConfigError::NotAConfig)
        );
        assert_eq!(
            settings_from_genesis("nope", Some(&sc(&m))),
            Err(ConfigError::NotAConfig)
        );
        assert_eq!(
            settings_from_genesis(r#"{"config":{}}"#, Some(&sc(&m))),
            Ok(None)
        );
    }
}
