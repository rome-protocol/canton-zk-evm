// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The ML-DSA price schedule: the settings of a block by its timestamp, the list in `ostiaMlDsa`, and its rules against `ostiaFrames`.
use ostia_frames::*;
use ostia_mldsa::{Level87, Settings};

/// The chain's first entry, as today's genesis has it: 0x12 and 0x13 from 100, 0x14 from 1000.
fn base() -> Settings {
    Settings {
        time: 100,
        base44: 39_168,
        base65: 65_720,
        per_word: 42,
        l87: Some(Level87 {
            time87: 1000,
            base87: 112_000,
        }),
    }
}

fn new_prices(time: u64) -> PriceEntry {
    PriceEntry {
        time,
        base44: 24_000,
        base65: 37_400,
        base87: 56_800,
        per_word: 6,
    }
}

#[test]
fn one_entry_is_the_settings_at_every_time() {
    let s = MlDsaSchedule::single(base());
    for t in [0, 99, 100, 999, 1000, 1001, u64::MAX] {
        assert_eq!(s.at(t), base(), "time {t}");
    }
    assert_eq!(*s.base(), base());
    assert!(s.prices().is_empty());
    // An empty list is the same schedule.
    assert_eq!(MlDsaSchedule::new(base(), &[]), Ok(s));
}

#[test]
fn the_prices_change_at_their_time_and_nothing_else_does() {
    let s = MlDsaSchedule::new(base(), &[new_prices(1000)]).unwrap();
    for t in [0, 100, 999] {
        assert_eq!(s.at(t), base(), "time {t}");
    }
    for t in [1000, 1001, u64::MAX] {
        let at = s.at(t);
        assert_eq!(
            (at.base44, at.base65, at.per_word),
            (24_000, 37_400, 6),
            "time {t}"
        );
        assert_eq!(
            at.l87,
            Some(Level87 {
                time87: 1000,
                base87: 56_800
            }),
            "time {t}"
        );
        // The moments at which the addresses start to exist are the first entry's.
        assert_eq!(at.time, 100);
        for addr in [0x12, 0x13, 0x14] {
            assert_eq!(
                ostia_mldsa::serves(addr, Some(&at), t),
                ostia_mldsa::serves(addr, Some(&base()), t),
                "{addr:#x} at {t}"
            );
        }
    }
}

#[test]
fn gas_before_and_from_the_time() {
    let s = MlDsaSchedule::new(base(), &[new_prices(1000)]).unwrap();
    // (address, fixed part, message bytes) at the old and the new price
    for (addr, fixed, old, new) in [
        (0x12u8, 3732usize, 39_168u64, 24_000u64),
        (0x13, 5261, 65_720, 37_400),
        (0x14, 7219, 112_000, 56_800),
    ] {
        for (msg, words) in [
            (0usize, 0u64),
            (1, 1),
            (32, 1),
            (33, 2),
            (1024, 32),
            (102_400, 3200),
        ] {
            assert_eq!(
                ostia_mldsa::gas(addr, &s.at(999), fixed + msg),
                old + 42 * words,
                "{addr:#x} {msg} before"
            );
            assert_eq!(
                ostia_mldsa::gas(addr, &s.at(1000), fixed + msg),
                new + 6 * words,
                "{addr:#x} {msg} from"
            );
        }
    }
}

#[test]
fn several_entries_each_apply_from_their_time() {
    let mut second = new_prices(2000);
    second.base65 = 40_000;
    let s = MlDsaSchedule::new(base(), &[new_prices(1000), second]).unwrap();
    assert_eq!(s.at(1999).base65, 37_400);
    assert_eq!(s.at(2000).base65, 40_000);
    assert_eq!(s.at(u64::MAX).base65, 40_000);
    assert_eq!(s.at(999).base65, 65_720);
}

#[test]
fn the_list_is_checked() {
    assert_eq!(
        MlDsaSchedule::new(base(), &[new_prices(1000), new_prices(1000)]),
        Err(ScheduleError::TimeNotIncreasing)
    );
    assert_eq!(
        MlDsaSchedule::new(base(), &[new_prices(2000), new_prices(1000)]),
        Err(ScheduleError::TimeNotIncreasing)
    );
    // The first entry is the chain config's own keys, at `time`: a later entry starts after it.
    assert_eq!(
        MlDsaSchedule::new(base(), &[new_prices(100)]),
        Err(ScheduleError::TimeNotIncreasing)
    );
    assert_eq!(
        MlDsaSchedule::new(base(), &[new_prices(99)]),
        Err(ScheduleError::TimeNotIncreasing)
    );
    assert!(MlDsaSchedule::new(base(), &[new_prices(101)]).is_ok());
    let five: Vec<PriceEntry> = (0..MAX_PRICE_ENTRIES as u64 + 1)
        .map(|i| new_prices(1000 + i))
        .collect();
    assert_eq!(
        MlDsaSchedule::new(base(), &five),
        Err(ScheduleError::TooManyPrices)
    );
    assert!(MlDsaSchedule::new(base(), &five[..MAX_PRICE_ENTRIES]).is_ok());
    // The entries carry a price of ML-DSA-87: a chain without it has no list.
    let no87 = Settings {
        l87: None,
        ..base()
    };
    assert_eq!(
        MlDsaSchedule::new(no87, &[new_prices(1000)]),
        Err(ScheduleError::Needs87)
    );
    assert!(MlDsaSchedule::new(no87, &[]).is_ok());
}

#[test]
fn a_block_at_the_largest_time_is_priced_by_the_last_entry() {
    let s = MlDsaSchedule::new(base(), &[new_prices(u64::MAX)]).unwrap();
    assert_eq!(s.at(u64::MAX - 1), base());
    assert_eq!(s.at(u64::MAX).base65, 37_400);
}

#[cfg(feature = "config")]
mod config {
    use super::*;
    use serde_json::{json, Value};

    fn field() -> Value {
        json!({"time": 100, "base44": 39168, "base65": 65720, "perWord": 42, "time87": 1000, "base87": 112000})
    }

    fn with_prices(list: Value) -> Value {
        let mut v = field();
        v["prices"] = list;
        json!({ "ostiaMlDsa": v })
    }

    fn price(time: u64) -> Value {
        json!({"time": time, "base44": 24000, "base65": 37400, "base87": 56800, "perWord": 6})
    }

    fn read(v: &Value) -> Result<Option<MlDsaSchedule>, ScheduleConfigError> {
        mldsa_schedule_from_config(v)
    }

    #[test]
    fn no_list_is_todays_single_entry_exactly() {
        let config = json!({ "ostiaMlDsa": field() });
        let s = read(&config).unwrap().unwrap();
        // The ML-DSA crate's own reader gives the settings, and the schedule is those at every time.
        let crate_settings = ostia_mldsa::settings_from_config(&config).unwrap().unwrap();
        assert_eq!(s, MlDsaSchedule::single(crate_settings));
        for t in [0, 100, 1000, u64::MAX] {
            assert_eq!(s.at(t), crate_settings);
        }
        // An empty list too.
        assert_eq!(read(&with_prices(json!([]))).unwrap().unwrap(), s);
    }

    #[test]
    fn absent_field_and_the_crates_errors() {
        assert_eq!(read(&json!({})), Ok(None));
        assert_eq!(
            read(&json!(5)),
            Err(ScheduleConfigError::Base(
                ostia_mldsa::ConfigError::NotAConfig
            ))
        );
        assert_eq!(
            read(&json!({"ostiaMlDsa": 5})),
            Err(ScheduleConfigError::Base(
                ostia_mldsa::ConfigError::NotAnObject
            ))
        );
        let mut v = with_prices(json!([price(1000)]));
        v["ostiaMlDsa"].as_object_mut().unwrap().remove("base65");
        assert_eq!(
            read(&v),
            Err(ScheduleConfigError::Base(
                ostia_mldsa::ConfigError::MissingKey("base65")
            ))
        );
        let mut v = with_prices(json!([price(1000)]));
        v["ostiaMlDsa"]["extra"] = json!(1);
        assert_eq!(
            read(&v),
            Err(ScheduleConfigError::Base(
                ostia_mldsa::ConfigError::UnknownKey
            ))
        );
    }

    #[test]
    fn a_reader_that_does_not_know_the_list_refuses_it() {
        // The ML-DSA crate's own reader takes `prices` for an unknown key, so nothing that has not moved to the schedule can read a config that carries one.
        assert_eq!(
            ostia_mldsa::settings_from_config(&with_prices(json!([price(1000)]))),
            Err(ostia_mldsa::ConfigError::UnknownKey)
        );
    }

    #[test]
    fn a_good_list() {
        let s = read(&with_prices(json!([price(1000)]))).unwrap().unwrap();
        assert_eq!(s.prices(), &[new_prices(1000)]);
        assert_eq!(*s.base(), base());
        assert_eq!(s.at(999), base());
        assert_eq!(s.at(1000).l87.unwrap().base87, 56_800);
    }

    #[test]
    fn the_list_has_exactly_the_five_keys() {
        for k in ["time", "base44", "base65", "base87", "perWord"] {
            let mut p = price(1000);
            p.as_object_mut().unwrap().remove(k);
            let want = match k {
                "time" => "time",
                "base44" => "base44",
                "base65" => "base65",
                "base87" => "base87",
                _ => "perWord",
            };
            assert_eq!(
                read(&with_prices(json!([p]))),
                Err(ScheduleConfigError::PriceMissingKey(want))
            );
        }
        let mut p = price(1000);
        p["extra"] = json!(1);
        assert_eq!(
            read(&with_prices(json!([p]))),
            Err(ScheduleConfigError::PriceUnknownKey)
        );
        for bad in [json!("1"), json!(-1), json!(1.5), json!(null)] {
            let mut p = price(1000);
            p["base65"] = bad;
            assert_eq!(
                read(&with_prices(json!([p]))),
                Err(ScheduleConfigError::PriceBadValue("base65"))
            );
        }
        assert_eq!(
            read(&with_prices(json!({}))),
            Err(ScheduleConfigError::PricesNotAnArray)
        );
        assert_eq!(
            read(&with_prices(json!([5]))),
            Err(ScheduleConfigError::PriceNotAnObject)
        );
    }

    #[test]
    fn the_list_is_checked_as_a_whole() {
        assert_eq!(
            read(&with_prices(json!([price(1000), price(1000)]))),
            Err(ScheduleConfigError::Schedule(
                ScheduleError::TimeNotIncreasing
            ))
        );
        assert_eq!(
            read(&with_prices(json!([price(100)]))),
            Err(ScheduleConfigError::Schedule(
                ScheduleError::TimeNotIncreasing
            ))
        );
        let five = json!([price(1), price(2), price(3), price(4), price(5)]);
        assert_eq!(
            read(&with_prices(five)),
            Err(ScheduleConfigError::Schedule(ScheduleError::TooManyPrices))
        );
        let mut v = with_prices(json!([price(1000)]));
        let o = v["ostiaMlDsa"].as_object_mut().unwrap();
        o.remove("time87");
        o.remove("base87");
        assert_eq!(
            read(&v),
            Err(ScheduleConfigError::Schedule(ScheduleError::Needs87))
        );
    }

    #[test]
    fn from_a_genesis_file() {
        let g = json!({"config": with_prices(json!([price(1000)]))});
        assert_eq!(
            mldsa_schedule_from_genesis(&g.to_string())
                .unwrap()
                .unwrap()
                .prices()
                .len(),
            1
        );
        assert!(mldsa_schedule_from_genesis("nope").is_err());
        assert!(mldsa_schedule_from_genesis("{}").is_err());
        assert_eq!(mldsa_schedule_from_genesis(r#"{"config":{}}"#), Ok(None));
    }

    // The frame rule sets against the price list: one moment for the release.
    fn frames(time: u64, g65: u64, g87: u64) -> Value {
        json!([{"rev": 1, "time": time, "mldsa65Gas": g65, "mldsa87Gas": g87}])
    }

    fn release(mldsa: Value, frames: Option<Value>) -> Result<Option<Settings_>, ConfigError> {
        let m = mldsa_schedule_from_config(&json!({ "ostiaMlDsa": mldsa }))
            .unwrap()
            .unwrap();
        let mut c = json!({});
        if let Some(f) = frames {
            c["ostiaFrames"] = f;
        }
        settings_from_config(&c, Some(&m), None)
    }

    type Settings_ = ostia_frames::Settings;

    /// `ostiaMlDsa` with the new prices from `T = 1000`, which is also `time87`.
    fn mldsa_at_release() -> Value {
        let mut v = field();
        v["prices"] = json!([price(1000)]);
        v
    }

    #[test]
    fn the_release_is_one_moment() {
        // Rule set 1, the new prices and 0x14 all at 1000.
        assert!(release(mldsa_at_release(), Some(frames(1000, 38_500, 57_500))).is_ok());
        // The new prices at another time than rule set 1.
        assert_eq!(
            release(mldsa_at_release(), Some(frames(1001, 38_500, 57_500))),
            Err(ConfigError::PriceTimeNotRuleSetTime)
        );
        let mut early = mldsa_at_release();
        early["prices"] = json!([price(999)]);
        assert_eq!(
            release(early, Some(frames(1000, 38_500, 57_500))),
            Err(ConfigError::PriceTimeNotRuleSetTime)
        );
        // 0x14 at another time than rule set 1 (and the prices at it).
        let mut late87 = mldsa_at_release();
        late87["time87"] = json!(500);
        assert_eq!(
            release(late87, Some(frames(1000, 38_500, 57_500))),
            Err(ConfigError::Time87NotRuleSetTime)
        );
        // A price list with no rule set.
        assert_eq!(
            release(mldsa_at_release(), None),
            Err(ConfigError::PricesNeedRuleSet)
        );
        assert_eq!(
            release(mldsa_at_release(), Some(json!([]))),
            Err(ConfigError::PricesNeedRuleSet)
        );
        // No list: the check does not apply, as before.
        assert!(release(field(), Some(frames(1000, 66_200, 112_600))).is_ok());
        assert_eq!(release(field(), None), Ok(None));
    }

    #[test]
    fn the_verifier_gas_is_judged_against_the_prices_in_force() {
        // At 1000 the prices are the new ones: 0x13 for the 5,293-byte input costs 37,400 + 6, and the key's hash 30 + 6 * 61 = 396, so 37,802.
        assert!(release(mldsa_at_release(), Some(frames(1000, 37_802, 57_322))).is_ok());
        assert_eq!(
            release(mldsa_at_release(), Some(frames(1000, 37_801, 57_322))),
            Err(ConfigError::VerifierGasBelowCost(MLDSA65_VERIFIER))
        );
        // 0x14: 56,800 + 6, and the key's hash 30 + 6 * 81 = 516, so 57,322.
        assert!(release(mldsa_at_release(), Some(frames(1000, 37_802, 57_322))).is_ok());
        assert_eq!(
            release(mldsa_at_release(), Some(frames(1000, 37_802, 57_321))),
            Err(ConfigError::VerifierGasBelowCost(MLDSA87_VERIFIER))
        );
        // Not the old prices: the old floor is not asked of a rule set that starts at the new ones.
        assert!(release(mldsa_at_release(), Some(frames(1000, 37_802, 57_322))).is_ok());
    }

    #[test]
    fn a_later_price_raise_is_judged_too() {
        // A second entry that raises -65 while rule set 1 is in force: the rule set's gas has to cover it.
        let mut v = mldsa_at_release();
        let mut later = price(2000);
        later["base65"] = json!(50_000);
        v["prices"] = json!([price(1000), later]);
        assert_eq!(
            release(v.clone(), Some(frames(1000, 37_802, 57_322))),
            Err(ConfigError::VerifierGasBelowCost(MLDSA65_VERIFIER))
        );
        assert!(release(v.clone(), Some(frames(1000, 50_402, 57_322))).is_ok());
        // A second rule set takes over from its time: the first one is judged against the prices before it.
        let two = json!([
            {"rev": 1, "time": 1000, "mldsa65Gas": 37_802, "mldsa87Gas": 57_322},
            {"rev": 1, "time": 2000, "mldsa65Gas": 50_402, "mldsa87Gas": 57_322}]);
        // (the second is a rev 1 again: it is refused for its rev, which is judged first)
        assert_eq!(release(v, Some(two)), Err(ConfigError::RevNotIncreasing));
    }
}
