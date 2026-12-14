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
    assert!(rules_at(Some(&s), Some(&m), None, 999).is_none());
}

#[test]
fn c25_exactly_at_t() {
    let s = settings(&[at(1, 1000)]);
    let m = mldsa();
    let r = rules_at(Some(&s), Some(&m), None, 1000).unwrap();
    assert_eq!(r.entry, at(1, 1000));
    assert_eq!(r.mldsa, m);
    assert!(rules_at(Some(&s), Some(&m), None, 1001).is_some());
}

#[test]
fn c25_no_settings() {
    assert!(rules_at(None, Some(&mldsa()), None, u64::MAX).is_none());
    let empty = settings(&[]);
    assert!(rules_at(Some(&empty), Some(&mldsa()), None, u64::MAX).is_none());
    // Without the ML-DSA settings the verifiers cannot run: the transaction type is off.
    let s = settings(&[at(1, 0)]);
    assert!(rules_at(Some(&s), None, None, 5).is_none());
}

#[test]
fn c25_greatest_time_not_above() {
    let s = settings(&[at(1, 100), at(2, 200), at(3, 300)]);
    let m = mldsa();
    let rev = |t| rules_at(Some(&s), Some(&m), None, t).map(|r| r.entry.rev);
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
    e2.gas[0] = Some(99_999);
    let s = settings(&[at(1, 100), e2]);
    let r = rules_at(Some(&s), Some(&mldsa()), None, 499).unwrap();
    assert_eq!(r.entry.rev, 1);
    assert_eq!(protocol_verifier(&r, &MLDSA65_VERIFIER).unwrap().1, 66_200);
    let r = rules_at(Some(&s), Some(&mldsa()), None, 500).unwrap();
    assert_eq!(protocol_verifier(&r, &MLDSA65_VERIFIER).unwrap().1, 99_999);
}

#[test]
fn verifier_gas_follows_the_entry() {
    let r = rules();
    assert_eq!(protocol_verifier(&r, &MLDSA65_VERIFIER).unwrap().1, 66_200);
    assert_eq!(protocol_verifier(&r, &MLDSA87_VERIFIER).unwrap().1, 112_600);
}

#[test]
fn min_verifier_gas_of_the_live_settings() {
    assert_eq!(min_verifier_gas(&VERIFIERS[0], &mldsa(), None), 66_158);
    // 0x14's gas for the 7,251-byte input (112,000 + 42) plus the key's hash (30 + 6 * 81).
    assert_eq!(min_verifier_gas(&VERIFIERS[1], &mldsa(), None), 112_558);
    // Settings with no ML-DSA-87: 0x14 costs u64::MAX, so no gas value covers it.
    let no87 = ostia_mldsa::Settings {
        l87: None,
        ..mldsa()
    };
    assert_eq!(min_verifier_gas(&VERIFIERS[1], &no87, None), u64::MAX);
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
        settings_from_config(v, Some(&sc(&m)), None)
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
                gas: [Some(66_200), Some(112_600), None]
            }
        );
    }

    #[test]
    fn absent_field_is_none() {
        assert_eq!(read(&json!({})), Ok(None));
        assert_eq!(read(&json!({"ostiaMlDsa": {}})), Ok(None));
        // Without the ML-DSA settings an absent field is still fine.
        assert_eq!(settings_from_config(&json!({}), None, None), Ok(None));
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
        v["ostiaFrames"][0]["rev"] = json!(3);
        assert_eq!(read(&v), Err(ConfigError::UnknownRev(3)));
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
            settings_from_config(&good(), None, None),
            Err(ConfigError::NeedsMlDsa)
        );
        let late = ostia_mldsa::Settings {
            time: 1001,
            ..mldsa()
        };
        assert_eq!(
            settings_from_config(&good(), Some(&sc(&late)), None),
            Err(ConfigError::PrecompileNotServed(MLDSA65_VERIFIER))
        );
        let exact = ostia_mldsa::Settings {
            time: 1000,
            ..mldsa()
        };
        assert!(settings_from_config(&good(), Some(&sc(&exact)), None).is_ok());
    }

    #[test]
    fn needs_the_level_87_settings_and_their_time() {
        // `ostiaMlDsa` with no `time87` and `base87`: the rule set needs both.
        let no87 = ostia_mldsa::Settings {
            l87: None,
            ..mldsa()
        };
        assert_eq!(
            settings_from_config(&good(), Some(&sc(&no87)), None),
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
            settings_from_config(&good(), Some(&sc(&at(1001))), None),
            Err(ConfigError::PrecompileNotServed(MLDSA87_VERIFIER))
        );
        assert!(settings_from_config(&good(), Some(&sc(&at(1000))), None).is_ok());
        // An entry that starts before `time` and one that starts before `time87` are told apart.
        let both = ostia_mldsa::Settings {
            time: 1001,
            ..at(1001)
        };
        assert_eq!(
            settings_from_config(&good(), Some(&sc(&both)), None),
            Err(ConfigError::PrecompileNotServed(MLDSA65_VERIFIER))
        );
    }

    #[test]
    fn the_87_gas_may_not_be_below_the_cost() {
        let mut v = good();
        v["ostiaFrames"][0]["mldsa87Gas"] = json!(112_557);
        assert_eq!(
            read(&v),
            Err(ConfigError::VerifierGasBelowCost(MLDSA87_VERIFIER))
        );
        v["ostiaFrames"][0]["mldsa87Gas"] = json!(112_558);
        assert!(read(&v).is_ok());
        v["ostiaFrames"][0]["mldsa87Gas"] = json!(u64::MAX);
        assert!(read(&v).is_ok());
        // The 65 value is judged first, then the 87 value, each against its own cost.
        v["ostiaFrames"][0]["mldsa87Gas"] = json!(0);
        v["ostiaFrames"][0]["mldsa65Gas"] = json!(66_157);
        assert_eq!(
            read(&v),
            Err(ConfigError::VerifierGasBelowCost(MLDSA65_VERIFIER))
        );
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
            settings_from_config(&good(), Some(&sc(&high)), None),
            Err(ConfigError::VerifierGasBelowCost(MLDSA87_VERIFIER))
        );
    }

    #[test]
    fn the_65_gas_may_not_be_below_the_cost() {
        let mut v = good();
        v["ostiaFrames"][0]["mldsa65Gas"] = json!(66_157);
        assert_eq!(
            read(&v),
            Err(ConfigError::VerifierGasBelowCost(MLDSA65_VERIFIER))
        );
        v["ostiaFrames"][0]["mldsa65Gas"] = json!(66_158);
        assert!(read(&v).is_ok());
        v["ostiaFrames"][0]["mldsa65Gas"] = json!(u64::MAX);
        assert!(read(&v).is_ok());
    }

    // ---- rule set 2: the `verifiers` map ----

    fn good2() -> Value {
        json!({"ostiaFrames": [{"rev": 2, "time": 1000, "verifiers": {"0x7713": 66200, "0x7714": 112600}}]})
    }

    fn entry2(time: u64, verifiers: Value) -> Value {
        json!({"rev": 2, "time": time, "verifiers": verifiers})
    }

    fn rev1(time: u64) -> Value {
        json!({"rev": 1, "time": time, "mldsa65Gas": 66200, "mldsa87Gas": 112600})
    }

    fn with_entries(entries: Vec<Value>) -> Value {
        json!({ "ostiaFrames": entries })
    }

    #[test]
    fn a_rev_2_field_is_read() {
        let s = read(&good2()).unwrap().unwrap();
        assert_eq!(s.len, 1);
        assert_eq!(
            s.entries[0],
            RuleEntry {
                rev: 2,
                time: 1000,
                gas: [Some(66_200), Some(112_600), None]
            }
        );
        // A map of one row holds that row only, whatever the order of the keys.
        let one = with_entries(vec![entry2(1000, json!({"0x7713": 70_000}))]);
        assert_eq!(
            read(&one).unwrap().unwrap().entries[0].gas,
            [Some(70_000), None, None]
        );
        let other = with_entries(vec![entry2(
            1000,
            json!({"0x7714": 120_000, "0x7713": 70_000}),
        )]);
        assert_eq!(
            read(&other).unwrap().unwrap().entries[0].gas,
            [Some(70_000), Some(120_000), None]
        );
    }

    #[test]
    fn a_rev_2_entry_has_exactly_rev_time_and_verifiers() {
        for k in ["rev", "time", "verifiers"] {
            let mut v = good2();
            v["ostiaFrames"][0].as_object_mut().unwrap().remove(k);
            let want = match k {
                "rev" => "rev",
                "time" => "time",
                _ => "verifiers",
            };
            assert_eq!(read(&v), Err(ConfigError::MissingKey(want)), "{k}");
        }
        let mut v = good2();
        v["ostiaFrames"][0]["extra"] = json!(1);
        assert_eq!(read(&v), Err(ConfigError::UnknownKey));
        // Each revision has its own four or three keys.
        let mut v = good2();
        v["ostiaFrames"][0]["mldsa65Gas"] = json!(66_200);
        assert_eq!(read(&v), Err(ConfigError::UnknownKey));
        let mut v = good();
        v["ostiaFrames"][0]["verifiers"] = json!({"0x7713": 66_200});
        assert_eq!(read(&v), Err(ConfigError::UnknownKey));
        for bad in [json!("1000"), json!(-1), json!(1.5), json!(null)] {
            let mut v = good2();
            v["ostiaFrames"][0]["time"] = bad;
            assert_eq!(read(&v), Err(ConfigError::BadValue("time")));
        }
    }

    #[test]
    fn the_verifiers_map_is_a_non_empty_object_of_gas_keyed_by_rows() {
        let with = |verifiers: Value| read(&with_entries(vec![entry2(1000, verifiers)]));
        for not_an_object in [json!(5), json!("0x7713"), json!([]), json!(null)] {
            assert_eq!(with(not_an_object), Err(ConfigError::NotAnObject));
        }
        assert_eq!(with(json!({})), Err(ConfigError::BadValue("verifiers")));
        // A key is a row's address as `0x` and its lower-case hex with no leading zeros: nothing else names a row.
        for key in [
            "0x7712", "0x7716", "0x81a1", "7713", "0x07713", "0x007713", "0X7713", " 0x7713",
            "0x7713 ", "0x", "0x0", "", "0x77g3",
        ] {
            assert_eq!(
                with(json!({ key: 66_200 })),
                Err(ConfigError::UnknownVerifier),
                "{key:?}"
            );
        }
        for bad in [
            json!("66200"),
            json!(-1),
            json!(1.5),
            json!(null),
            json!([66_200]),
        ] {
            assert_eq!(
                with(json!({"0x7713": bad})),
                Err(ConfigError::BadValue("verifiers"))
            );
        }
        // The key is judged before its value.
        assert_eq!(
            with(json!({"0x7712": "x"})),
            Err(ConfigError::UnknownVerifier)
        );
    }

    #[test]
    fn the_floor_of_each_row_is_accepted_and_one_below_it_refused() {
        let one =
            |row: &str, gas: u64| read(&with_entries(vec![entry2(1000, json!({ row: gas }))]));
        assert!(one("0x7713", 66_158).is_ok());
        assert_eq!(
            one("0x7713", 66_157),
            Err(ConfigError::VerifierGasBelowCost(MLDSA65_VERIFIER))
        );
        assert!(one("0x7714", 112_558).is_ok());
        assert_eq!(
            one("0x7714", 112_557),
            Err(ConfigError::VerifierGasBelowCost(MLDSA87_VERIFIER))
        );
        // The row that the entry does not hold has no floor.
        assert!(one("0x7713", u64::MAX).is_ok());
    }

    #[test]
    fn exactly_rev_1_and_rev_2_are_read_and_both_may_start_a_list() {
        for rev in [0, 3, 4, u64::MAX] {
            let mut v = good();
            v["ostiaFrames"][0]["rev"] = json!(rev);
            assert_eq!(read(&v), Err(ConfigError::UnknownRev(rev)));
        }
        let revs = |list: Vec<Value>| {
            read(&with_entries(list)).map(|s| {
                s.unwrap().entries[..s.unwrap().len]
                    .iter()
                    .map(|e| e.rev)
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(
            revs(vec![rev1(1000), entry2(2000, json!({"0x7713": 66_200}))]),
            Ok(vec![1, 2])
        );
        assert_eq!(
            revs(vec![entry2(1000, json!({"0x7713": 66_200}))]),
            Ok(vec![2])
        );
        assert_eq!(
            revs(vec![entry2(1000, json!({"0x7713": 66_200})), rev1(2000)]),
            Err(ConfigError::RevNotIncreasing)
        );
        assert_eq!(
            revs(vec![rev1(1000), rev1(2000)]),
            Err(ConfigError::RevNotIncreasing)
        );
        assert_eq!(
            revs(vec![rev1(1000), entry2(1000, json!({"0x7713": 66_200}))]),
            Err(ConfigError::TimeNotIncreasing)
        );
        assert_eq!(
            revs(vec![rev1(2000), entry2(1000, json!({"0x7713": 66_200}))]),
            Err(ConfigError::TimeNotIncreasing)
        );
    }

    #[test]
    fn the_ml_dsa_settings_are_needed_at_every_rev() {
        let no_87 = ostia_mldsa::Settings {
            l87: None,
            time: 10,
            ..mldsa()
        };
        let first_row_only = with_entries(vec![entry2(1000, json!({"0x7713": 66_200}))]);
        for field in [good(), good2(), first_row_only] {
            assert_eq!(
                settings_from_config(&field, None, None),
                Err(ConfigError::NeedsMlDsa)
            );
            assert_eq!(
                settings_from_config(&field, Some(&sc(&no_87)), None),
                Err(ConfigError::NeedsMlDsa)
            );
        }
    }

    #[test]
    fn a_row_needs_its_precompile_served_at_the_entrys_time() {
        // 0x14 from 1500: an entry at 1000 that holds `0x7714` is refused, one that holds `0x7713` only is not.
        let late_87 = ostia_mldsa::Settings {
            time: 10,
            l87: Some(ostia_mldsa::Level87 {
                time87: 1500,
                base87: 112_000,
            }),
            ..mldsa()
        };
        let at = |field: &Value| settings_from_config(field, Some(&sc(&late_87)), None);
        assert_eq!(
            at(&good2()),
            Err(ConfigError::PrecompileNotServed(MLDSA87_VERIFIER))
        );
        assert_eq!(
            at(&good()),
            Err(ConfigError::PrecompileNotServed(MLDSA87_VERIFIER))
        );
        assert!(at(&with_entries(vec![entry2(1000, json!({"0x7713": 66_200}))])).is_ok());
        assert!(at(&with_entries(vec![entry2(
            1500,
            json!({"0x7713": 66_200, "0x7714": 112_600})
        )]))
        .is_ok());
    }

    #[test]
    fn the_first_failure_of_an_entry_is_the_error_in_the_order_of_the_rules() {
        // The revision is read first: an unknown one is `UnknownRev` whatever else the entry holds.
        let mut v = good();
        v["ostiaFrames"][0]["rev"] = json!(3);
        v["ostiaFrames"][0]["extra"] = json!(1);
        assert_eq!(read(&v), Err(ConfigError::UnknownRev(3)));
        // The keys and values of its revision come before the order of revisions and of times.
        let mut bad = rev1(2000);
        bad["extra"] = json!(1);
        assert_eq!(
            read(&with_entries(vec![
                entry2(1000, json!({"0x7713": 66_200})),
                bad
            ])),
            Err(ConfigError::UnknownKey)
        );
        // The order of revisions comes before the order of times.
        assert_eq!(
            read(&with_entries(vec![rev1(1000), rev1(500)])),
            Err(ConfigError::RevNotIncreasing)
        );
        // The settings come before the rows' precompiles, which come in the order of the rows: both rows before `time` name the first.
        let m = ostia_mldsa::Settings {
            time: 5000,
            ..mldsa()
        };
        assert_eq!(
            settings_from_config(&good2(), Some(&sc(&m)), None),
            Err(ConfigError::PrecompileNotServed(MLDSA65_VERIFIER))
        );
        // The precompile is judged before the gas: a `0x7714` before `time87` with its gas below the floor is not served.
        let late_87 = ostia_mldsa::Settings {
            time: 10,
            l87: Some(ostia_mldsa::Level87 {
                time87: 1500,
                base87: 112_000,
            }),
            ..mldsa()
        };
        let cheap = with_entries(vec![entry2(1000, json!({"0x7714": 1}))]);
        assert_eq!(
            settings_from_config(&cheap, Some(&sc(&late_87)), None),
            Err(ConfigError::PrecompileNotServed(MLDSA87_VERIFIER))
        );
        // The gas is judged in the order of the rows: a `0x7713` below its floor is named before a `0x7714` below its own.
        let both_cheap = with_entries(vec![entry2(1000, json!({"0x7713": 1, "0x7714": 1}))]);
        assert_eq!(
            read(&both_cheap),
            Err(ConfigError::VerifierGasBelowCost(MLDSA65_VERIFIER))
        );
    }

    // ---- rule set 1 reads as it did ----

    /// The reader of `ostiaFrames` as it was before rule set 2 (`guest/frames/src/config.rs` at 33a352a7), copied as the reference: what it takes of a config and
    /// what it refuses, with the name of its error as text. It knows `rev` 1 only.
    mod before {
        use ostia_frames::MlDsaSchedule;
        use serde_json::Value;

        pub type Read = Result<Option<Vec<(u64, u64, u64, u64)>>, String>;

        /// The lowest gas of a verifier: the precompile's gas for its proof and a message word, plus the keccak of the key.
        fn floor(addr: u8, proof_len: usize, pk_len: usize, m: &ostia_mldsa::Settings) -> u64 {
            let key_hash = 30 + 6 * pk_len.div_ceil(32) as u64;
            ostia_mldsa::gas(addr, m, proof_len + 32).saturating_add(key_hash)
        }

        pub fn read(config: &Value, mldsa: Option<&MlDsaSchedule>) -> Read {
            let Some(list) = config.as_object().ok_or("NotAConfig")?.get("ostiaFrames") else {
                return match mldsa {
                    Some(m) if !m.prices().is_empty() => Err("PricesNeedRuleSet".into()),
                    _ => Ok(None),
                };
            };
            let list = list.as_array().ok_or("NotAnArray")?;
            if list.len() > 4 {
                return Err("TooManyRuleSets".into());
            }
            const KEYS: [&str; 4] = ["rev", "time", "mldsa65Gas", "mldsa87Gas"];
            let mut out: Vec<(u64, u64, u64, u64)> = Vec::new();
            for v in list {
                let o = v.as_object().ok_or("NotAnObject")?;
                if o.keys().any(|k| !KEYS.contains(&k.as_str())) {
                    return Err("UnknownKey".into());
                }
                let get = |k: &'static str| -> Result<u64, String> {
                    o.get(k)
                        .ok_or(format!("MissingKey({k:?})"))?
                        .as_u64()
                        .ok_or(format!("BadValue({k:?})"))
                };
                let (rev, time, g65, g87) = (
                    get("rev")?,
                    get("time")?,
                    get("mldsa65Gas")?,
                    get("mldsa87Gas")?,
                );
                if rev != 1 {
                    return Err(format!("UnknownRev({rev})"));
                }
                if let Some(prev) = out.last() {
                    if rev <= prev.0 {
                        return Err("RevNotIncreasing".into());
                    }
                    if time <= prev.1 {
                        return Err("TimeNotIncreasing".into());
                    }
                }
                let sched = mldsa.ok_or("NeedsMlDsa")?;
                let m = sched.base();
                let l87 = m.l87.ok_or("NeedsMlDsa")?;
                if time < m.time {
                    return Err("StartsBeforeMlDsaTime".into());
                }
                if time < l87.time87 {
                    return Err("StartsBeforeTime87".into());
                }
                if out.is_empty() && !sched.prices().is_empty() {
                    if sched.prices()[0].time != time {
                        return Err("PriceTimeNotRuleSetTime".into());
                    }
                    if l87.time87 != time {
                        return Err("Time87NotRuleSetTime".into());
                    }
                }
                let next = list
                    .get(out.len() + 1)
                    .and_then(|n| n.get("time")?.as_u64());
                let mut s_at = sched.at(time);
                let mut later = sched
                    .prices()
                    .iter()
                    .map(|p| p.time)
                    .filter(|t| *t > time && next.is_none_or(|n| *t < n));
                loop {
                    if g65 < floor(0x13, 5261, 1952, &s_at) {
                        return Err("Mldsa65GasBelowCost".into());
                    }
                    if g87 < floor(0x14, 7219, 2592, &s_at) {
                        return Err("Mldsa87GasBelowCost".into());
                    }
                    match later.next() {
                        Some(t) => s_at = sched.at(t),
                        None => break,
                    }
                }
                out.push((rev, time, g65, g87));
            }
            if out.is_empty() && mldsa.is_some_and(|m| !m.prices().is_empty()) {
                return Err("PricesNeedRuleSet".into());
            }
            Ok(Some(out))
        }
    }

    /// What the reader of today makes of the same config, in the reference's terms: `ConfigError`'s own names, but for the three that rule set 2 renamed.
    fn now(config: &Value, mldsa: Option<&MlDsaSchedule>) -> before::Read {
        match settings_from_config(config, mldsa, None) {
            Ok(s) => Ok(s.map(|s| {
                s.entries[..s.len]
                    .iter()
                    .map(|e| (e.rev as u64, e.time, e.gas[0].unwrap(), e.gas[1].unwrap()))
                    .collect()
            })),
            Err(ConfigError::PrecompileNotServed(a)) if a == MLDSA65_VERIFIER => {
                Err("StartsBeforeMlDsaTime".into())
            }
            Err(ConfigError::PrecompileNotServed(_)) => Err("StartsBeforeTime87".into()),
            Err(ConfigError::VerifierGasBelowCost(a)) if a == MLDSA65_VERIFIER => {
                Err("Mldsa65GasBelowCost".into())
            }
            Err(ConfigError::VerifierGasBelowCost(_)) => Err("Mldsa87GasBelowCost".into()),
            Err(e) => Err(format!("{e:?}")),
        }
    }

    /// A small deterministic generator (xorshift): the same configs on every run.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
        fn pick<T: Copy>(&mut self, of: &[T]) -> T {
            of[self.below(of.len() as u64) as usize]
        }
    }

    /// A random `ostiaMlDsa` schedule, valid or not (`None` when the generator made an invalid one: the config then has no schedule at all).
    fn random_schedule(r: &mut Rng) -> Option<MlDsaSchedule> {
        let time = r.pick(&[0, 10, 999, 1000]);
        let l87 = r.pick(&[None, Some(0), Some(999), Some(1000), Some(1001), Some(2000)]);
        let base = ostia_mldsa::Settings {
            time,
            base44: 39_168,
            base65: r.pick(&[65_720, 37_380, 70_000]),
            per_word: r.pick(&[42, 6]),
            l87: l87.map(|time87| ostia_mldsa::Level87 {
                time87,
                base87: r.pick(&[112_000, 56_743, 130_000]),
            }),
        };
        let mut prices = Vec::new();
        for _ in 0..r.pick(&[0, 0, 1, 2]) {
            let t =
                prices.last().map_or(time, |p: &PriceEntry| p.time) + r.pick(&[1, 500, 1000, 1001]);
            prices.push(PriceEntry {
                time: t,
                base44: 24_000,
                base65: r.pick(&[37_400, 50_000, 65_720]),
                base87: r.pick(&[56_800, 90_000, 112_000]),
                per_word: r.pick(&[6, 42]),
            });
        }
        MlDsaSchedule::new(base, &prices).ok()
    }

    /// A random `ostiaFrames` of `rev` 1 entries, with every way the reader refuses one: a missing key, an unknown key, a value of the wrong type, a time or a rev that does
    /// not rise, a gas at, below and above its floor. (A `rev` other than 1 is not here: rule set 2 reads the keys of an entry by its `rev`.)
    fn random_field(r: &mut Rng) -> Value {
        let mut list = Vec::new();
        let mut time = r.pick(&[0, 500, 999, 1000, 1001, 1001, 1500, 2000, 2000, 3000]);
        for _ in 0..r.pick(&[0, 1, 1, 1, 2, 2, 3, 5]) {
            let mut e = json!({
                "rev": 1,
                "time": time,
                "mldsa65Gas": r.pick(&[0, 37_781, 37_782, 66_157, 66_158, 66_200, 99_999, u64::MAX, 200_000, 200_000, 200_000, 200_000]),
                "mldsa87Gas": r.pick(&[0, 57_264, 57_265, 112_557, 112_558, 112_600, 200_000, u64::MAX, 200_000, 200_000, 200_000, 200_000]),
            });
            match r.below(40) {
                0 => {
                    e.as_object_mut().unwrap().remove(r.pick(&[
                        "rev",
                        "time",
                        "mldsa65Gas",
                        "mldsa87Gas",
                    ]));
                }
                1 => e["extra"] = json!(1),
                2 => {
                    let wrong = [json!("1"), json!(-1), json!(1.5), json!(null)];
                    e[r.pick(&["time", "mldsa65Gas", "mldsa87Gas", "rev"])] =
                        wrong[r.below(4) as usize].clone();
                }
                3 => e = json!(5),
                _ => {}
            }
            list.push(e);
            time += r.pick(&[0, 1, 500, 1000]);
        }
        json!({ "ostiaFrames": list })
    }

    #[test]
    fn rule_set_1_reads_as_it_did_on_random_configs() {
        let mut r = Rng(0x2545_f491_4f6c_dd1d);
        let (mut ok, mut refused) = (0, 0);
        for i in 0..20_000 {
            let schedule = random_schedule(&mut r);
            let field = random_field(&mut r);
            let (was, is) = (
                before::read(&field, schedule.as_ref()),
                now(&field, schedule.as_ref()),
            );
            assert_eq!(is, was, "config {i}: {field} on {schedule:?}");
            match is {
                Ok(Some(entries)) if !entries.is_empty() => ok += 1,
                Err(_) => refused += 1,
                _ => {}
            }
        }
        // The generator reaches both outcomes often.
        assert!(ok > 500 && refused > 2000, "{ok} read, {refused} refused");
    }

    #[test]
    fn rule_set_1_of_the_release_reads_as_it_did() {
        // The release as the genesis tool writes it: prices from the time of the first rule set, `0x14` and the rule set at that time, the release's gas.
        let base = ostia_mldsa::Settings {
            time: 0,
            base44: 39_168,
            base65: 65_720,
            per_word: 42,
            l87: Some(ostia_mldsa::Level87 {
                time87: 1000,
                base87: 112_000,
            }),
        };
        let release = PriceEntry {
            time: 1000,
            base44: 24_057,
            base65: 37_380,
            base87: 56_743,
            per_word: 6,
        };
        let schedule = MlDsaSchedule::new(base, &[release]).unwrap();
        for (g65, g87) in [
            (37_800, 57_300),
            (37_782, 57_265),
            (37_781, 57_265),
            (37_782, 57_264),
        ] {
            let field = json!({"ostiaFrames": [{"rev": 1, "time": 1000, "mldsa65Gas": g65, "mldsa87Gas": g87}]});
            let (was, is) = (
                before::read(&field, Some(&schedule)),
                now(&field, Some(&schedule)),
            );
            assert_eq!(is, was, "{g65} {g87}");
            assert_eq!(is.is_ok(), g65 >= 37_782 && g87 >= 57_265);
        }
    }

    // ---- rule set 2 holding `0x7715`: the SLH-DSA settings ----

    fn slh(time: u64) -> ostia_slhdsa::Settings {
        ostia_slhdsa::Settings { time, ..slhdsa() }
    }

    fn read_slh(
        v: &Value,
        s: Option<&ostia_slhdsa::Settings>,
    ) -> Result<Option<Settings>, ConfigError> {
        let m = ostia_mldsa::Settings {
            time: 10,
            ..mldsa()
        };
        settings_from_config(v, Some(&sc(&m)), s)
    }

    fn three(g: u64) -> Value {
        with_entries(vec![entry2(
            1000,
            json!({"0x7713": 66_200, "0x7714": 112_600, "0x7715": g}),
        )])
    }

    #[test]
    fn a_rev_2_entry_may_hold_the_slh_dsa_row() {
        let s = read_slh(&three(31_200), Some(&slh(1000))).unwrap().unwrap();
        assert_eq!(
            s.entries[0].gas,
            [Some(66_200), Some(112_600), Some(31_200)]
        );
        // A map of that row only holds that row only.
        let one = with_entries(vec![entry2(1000, json!({"0x7715": 31_200}))]);
        assert_eq!(
            read_slh(&one, Some(&slh(1000))).unwrap().unwrap().entries[0].gas,
            [None, None, Some(31_200)]
        );
        // A rev-1 entry never holds it, with or without the SLH-DSA settings.
        assert_eq!(
            read_slh(&good(), Some(&slh(1000)))
                .unwrap()
                .unwrap()
                .entries[0]
                .gas[2],
            None
        );
    }

    #[test]
    fn the_slh_dsa_gas_is_judged_against_its_floor() {
        // 31,113 + 30 (one message word) + (30 + 6 * 1) for the keccak of the 32-byte key.
        let at = |g: u64, s: &ostia_slhdsa::Settings| read_slh(&three(g), Some(s));
        assert_eq!(
            at(31_178, &slh(1000)),
            Err(ConfigError::VerifierGasBelowCost(VERIFIERS[2].address))
        );
        assert!(at(31_179, &slh(1000)).is_ok());
        assert!(at(u64::MAX, &slh(1000)).is_ok());
        // The base of the settings counts: a higher base raises the bar.
        let dear = ostia_slhdsa::Settings {
            base128s: 40_000,
            ..slh(1000)
        };
        assert_eq!(
            at(31_200, &dear),
            Err(ConfigError::VerifierGasBelowCost(VERIFIERS[2].address))
        );
        assert!(at(40_066, &dear).is_ok());
        assert_eq!(
            at(40_065, &dear),
            Err(ConfigError::VerifierGasBelowCost(VERIFIERS[2].address))
        );
    }

    #[test]
    fn the_slh_dsa_row_needs_its_precompile_served_at_the_entrys_time() {
        let not_served = Err(ConfigError::PrecompileNotServed(VERIFIERS[2].address));
        // One second early, and no `ostiaSlhDsa` at all.
        assert_eq!(read_slh(&three(31_200), Some(&slh(1001))), not_served);
        assert_eq!(read_slh(&three(31_200), None), not_served);
        assert!(read_slh(&three(31_200), Some(&slh(1000))).is_ok());
        // The precompile is judged before the gas: a gas below the floor of a row that is not served yet is `PrecompileNotServed`.
        assert_eq!(read_slh(&three(1), Some(&slh(1001))), not_served);
        // The settings alone change nothing for the rows of rule set 1.
        assert_eq!(
            read_slh(&good(), Some(&slh(5_000))),
            read_slh(&good(), None)
        );
    }

    #[test]
    fn slh_dsa_settings_without_ml_dsa_do_not_start_a_rule_set() {
        // A rule set needs `ostiaMlDsa` with `time87` (its `Rules` carry those settings): `ostiaSlhDsa` does not stand in for it.
        let one = with_entries(vec![entry2(1000, json!({"0x7715": 31_200}))]);
        assert_eq!(
            settings_from_config(&one, None, Some(&slh(0))),
            Err(ConfigError::NeedsMlDsa)
        );
        let no_87 = ostia_mldsa::Settings {
            l87: None,
            time: 10,
            ..mldsa()
        };
        assert_eq!(
            settings_from_config(&one, Some(&sc(&no_87)), Some(&slh(0))),
            Err(ConfigError::NeedsMlDsa)
        );
        // And with no rule set there is nothing to read, SLH-DSA settings or not.
        assert_eq!(
            settings_from_config(&json!({}), Some(&sc(&mldsa())), Some(&slh(0))),
            Ok(None)
        );
    }

    #[test]
    fn from_a_genesis_file() {
        let g = json!({"config": {"ostiaMlDsa": {}, "ostiaFrames": [
            {"rev": 1, "time": 1000, "mldsa65Gas": 66200, "mldsa87Gas": 112600}]}});
        let m = mldsa();
        let s = settings_from_genesis(&g.to_string(), Some(&sc(&m)), None)
            .unwrap()
            .unwrap();
        assert_eq!(s.entries[0].time, 1000);
        assert_eq!(
            settings_from_genesis("{}", Some(&sc(&m)), None),
            Err(ConfigError::NotAConfig)
        );
        assert_eq!(
            settings_from_genesis("nope", Some(&sc(&m)), None),
            Err(ConfigError::NotAConfig)
        );
        assert_eq!(
            settings_from_genesis(r#"{"config":{}}"#, Some(&sc(&m)), None),
            Ok(None)
        );
    }
}
