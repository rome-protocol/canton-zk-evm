// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
#![cfg(feature = "config")]
use ostia_mldsa::{settings_from_genesis, ConfigError, Level87, Settings};

fn genesis(object: &str) -> String {
    format!(r#"{{"config": {{"chainId": 770101, "osakaTime": 0{object}}}, "alloc": {{}}}}"#)
}

#[test]
fn no_setting_means_none() {
    assert_eq!(settings_from_genesis(&genesis("")), Ok(None));
}

#[test]
fn all_four_keys_are_the_settings() {
    let g = genesis(
        r#", "ostiaMlDsa": {"time": 1800000000, "base44": 39168, "base65": 65720, "perWord": 42}"#,
    );
    assert_eq!(
        settings_from_genesis(&g),
        Ok(Some(Settings {
            time: 1_800_000_000,
            base44: 39_168,
            base65: 65_720,
            per_word: 42,
            l87: None
        }))
    );
    // the largest values
    let g = genesis(
        r#", "ostiaMlDsa": {"time": 18446744073709551615, "base44": 0, "base65": 0, "perWord": 0}"#,
    );
    assert_eq!(settings_from_genesis(&g).unwrap().unwrap().time, u64::MAX);
}

#[test]
fn time87_and_base87_together_are_the_level() {
    let g = genesis(
        r#", "ostiaMlDsa": {"time": 1800000000, "base44": 39168, "base65": 65720, "perWord": 42, "time87": 1800003600, "base87": 112000}"#,
    );
    assert_eq!(
        settings_from_genesis(&g),
        Ok(Some(Settings {
            time: 1_800_000_000,
            base44: 39_168,
            base65: 65_720,
            per_word: 42,
            l87: Some(Level87 {
                time87: 1_800_003_600,
                base87: 112_000
            })
        }))
    );
    // time87 equal to time is allowed; the largest values
    let g = genesis(
        r#", "ostiaMlDsa": {"time": 7, "base44": 0, "base65": 0, "perWord": 0, "time87": 7, "base87": 18446744073709551615}"#,
    );
    let s = settings_from_genesis(&g).unwrap().unwrap();
    assert_eq!(s.l87.unwrap().base87, u64::MAX);
    let g = genesis(
        r#", "ostiaMlDsa": {"time": 7, "base44": 0, "base65": 0, "perWord": 0, "time87": 18446744073709551615, "base87": 0}"#,
    );
    assert_eq!(
        settings_from_genesis(&g)
            .unwrap()
            .unwrap()
            .l87
            .unwrap()
            .time87,
        u64::MAX
    );
}

#[test]
fn a_partial_or_odd_object_stops() {
    let cases = [
        (
            r#", "ostiaMlDsa": {"time": 1, "base44": 2, "base65": 3}"#,
            ConfigError::MissingKey("perWord"),
        ),
        (
            r#", "ostiaMlDsa": {"base44": 2, "base65": 3, "perWord": 4}"#,
            ConfigError::MissingKey("time"),
        ),
        (r#", "ostiaMlDsa": {}"#, ConfigError::MissingKey("time")),
        (
            r#", "ostiaMlDsa": {"time": 1, "base44": 2, "base65": 3, "perWord": 4, "base87": 5}"#,
            ConfigError::MissingKey("time87"),
        ),
        (
            r#", "ostiaMlDsa": {"time": 1, "base44": 2, "base65": 3, "perWord": 4, "time87": 5}"#,
            ConfigError::MissingKey("base87"),
        ),
        (
            r#", "ostiaMlDsa": {"time": 1, "base44": 2, "base65": 3, "perWord": 4, "time87": 5, "base87": 6, "base88": 7}"#,
            ConfigError::UnknownKey,
        ),
        (
            r#", "ostiaMlDsa": {"time": 1, "base44": 2, "base65": 3, "perWord": 4, "time87": -5, "base87": 6}"#,
            ConfigError::BadValue("time87"),
        ),
        (
            r#", "ostiaMlDsa": {"time": 1, "base44": 2, "base65": 3, "perWord": 4, "time87": 5, "base87": "6"}"#,
            ConfigError::BadValue("base87"),
        ),
        (
            r#", "ostiaMlDsa": {"time": 1, "base44": 2, "base65": 3, "perWord": 4, "time87": 5, "base87": 18446744073709551616}"#,
            ConfigError::BadValue("base87"),
        ),
        (
            r#", "ostiaMlDsa": {"time": 10, "base44": 2, "base65": 3, "perWord": 4, "time87": 9, "base87": 6}"#,
            ConfigError::Time87BeforeTime,
        ),
        (
            r#", "ostiaMlDsa": {"time": 18446744073709551615, "base44": 2, "base65": 3, "perWord": 4, "time87": 0, "base87": 6}"#,
            ConfigError::Time87BeforeTime,
        ),
        (
            r#", "ostiaMlDsa": {"time": 1, "base44": 2, "base65": 3, "per_word": 4}"#,
            ConfigError::UnknownKey,
        ),
        (
            r#", "ostiaMlDsa": {"time": -1, "base44": 2, "base65": 3, "perWord": 4}"#,
            ConfigError::BadValue("time"),
        ),
        (
            r#", "ostiaMlDsa": {"time": 1.5, "base44": 2, "base65": 3, "perWord": 4}"#,
            ConfigError::BadValue("time"),
        ),
        (
            r#", "ostiaMlDsa": {"time": "1", "base44": 2, "base65": 3, "perWord": 4}"#,
            ConfigError::BadValue("time"),
        ),
        (
            r#", "ostiaMlDsa": {"time": 1, "base44": 18446744073709551616, "base65": 3, "perWord": 4}"#,
            ConfigError::BadValue("base44"),
        ),
        (r#", "ostiaMlDsa": null"#, ConfigError::NotAnObject),
        (r#", "ostiaMlDsa": [1, 2, 3, 4]"#, ConfigError::NotAnObject),
        (r#", "ostiaMlDsa": 7"#, ConfigError::NotAnObject),
    ];
    for (object, want) in cases {
        assert_eq!(
            settings_from_genesis(&genesis(object)),
            Err(want),
            "{object}"
        );
    }
}

#[test]
fn not_a_genesis_stops() {
    assert_eq!(
        settings_from_genesis("not json"),
        Err(ConfigError::NotAConfig)
    );
    assert_eq!(settings_from_genesis("{}"), Err(ConfigError::NotAConfig));
    assert_eq!(
        settings_from_genesis(r#"{"config": 5}"#),
        Err(ConfigError::NotAConfig)
    );
}
