// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
#![cfg(feature = "config")]
use ostia_mldsa::{settings_from_genesis, ConfigError, Settings};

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
            per_word: 42
        }))
    );
    // the largest values
    let g = genesis(
        r#", "ostiaMlDsa": {"time": 18446744073709551615, "base44": 0, "base65": 0, "perWord": 0}"#,
    );
    assert_eq!(settings_from_genesis(&g).unwrap().unwrap().time, u64::MAX);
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
            ConfigError::UnknownKey,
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
