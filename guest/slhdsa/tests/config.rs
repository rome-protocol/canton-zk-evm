// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
#![cfg(feature = "config")]
use ostia_slhdsa::{settings_from_config, ConfigError, Settings};
use serde_json::{json, Value};

fn config(object: &str) -> Value {
    serde_json::from_str(&format!(r#"{{"chainId": 770101, "osakaTime": 0{object}}}"#)).unwrap()
}

#[test]
fn no_field_means_none() {
    assert_eq!(settings_from_config(&config("")), Ok(None));
}

#[test]
fn the_five_keys_are_the_settings() {
    let c = config(
        r#", "ostiaSlhDsa": {"time": 1800000000, "base128s": 31113, "base192s": 91255, "base256s": 136595, "perWord": 30}"#,
    );
    assert_eq!(
        settings_from_config(&c),
        Ok(Some(Settings {
            time: 1_800_000_000,
            base128s: 31_113,
            base192s: 91_255,
            base256s: 136_595,
            per_word: 30
        }))
    );
    // the largest and the smallest values
    let c = config(
        r#", "ostiaSlhDsa": {"time": 18446744073709551615, "base128s": 0, "base192s": 18446744073709551615, "base256s": 0, "perWord": 18446744073709551615}"#,
    );
    assert_eq!(
        settings_from_config(&c),
        Ok(Some(Settings {
            time: u64::MAX,
            base128s: 0,
            base192s: u64::MAX,
            base256s: 0,
            per_word: u64::MAX
        }))
    );
}

#[test]
fn a_config_that_is_not_an_object_stops() {
    for c in [json!(null), json!(5), json!("config"), json!([1, 2])] {
        assert_eq!(
            settings_from_config(&c),
            Err(ConfigError::NotAConfig),
            "{c}"
        );
    }
}

#[test]
fn a_partial_or_odd_object_stops() {
    let cases = [
        // one error each: a missing key, for every key
        (
            r#", "ostiaSlhDsa": {"base128s": 2, "base192s": 3, "base256s": 4, "perWord": 5}"#,
            ConfigError::MissingKey("time"),
        ),
        (
            r#", "ostiaSlhDsa": {"time": 1, "base192s": 3, "base256s": 4, "perWord": 5}"#,
            ConfigError::MissingKey("base128s"),
        ),
        (
            r#", "ostiaSlhDsa": {"time": 1, "base128s": 2, "base256s": 4, "perWord": 5}"#,
            ConfigError::MissingKey("base192s"),
        ),
        (
            r#", "ostiaSlhDsa": {"time": 1, "base128s": 2, "base192s": 3, "perWord": 5}"#,
            ConfigError::MissingKey("base256s"),
        ),
        (
            r#", "ostiaSlhDsa": {"time": 1, "base128s": 2, "base192s": 3, "base256s": 4}"#,
            ConfigError::MissingKey("perWord"),
        ),
        (r#", "ostiaSlhDsa": {}"#, ConfigError::MissingKey("time")),
        // an unknown key, with and without the five; a near miss of a name
        (
            r#", "ostiaSlhDsa": {"time": 1, "base128s": 2, "base192s": 3, "base256s": 4, "perWord": 5, "base512s": 6}"#,
            ConfigError::UnknownKey,
        ),
        (
            r#", "ostiaSlhDsa": {"time": 1, "base128s": 2, "base192s": 3, "base256s": 4, "per_word": 5}"#,
            ConfigError::UnknownKey,
        ),
        (r#", "ostiaSlhDsa": {"time87": 1}"#, ConfigError::UnknownKey),
        // a value that is not a u64: negative, fractional, text, too large, null, a list
        (
            r#", "ostiaSlhDsa": {"time": -1, "base128s": 2, "base192s": 3, "base256s": 4, "perWord": 5}"#,
            ConfigError::BadValue("time"),
        ),
        (
            r#", "ostiaSlhDsa": {"time": 1, "base128s": 2.5, "base192s": 3, "base256s": 4, "perWord": 5}"#,
            ConfigError::BadValue("base128s"),
        ),
        (
            r#", "ostiaSlhDsa": {"time": 1, "base128s": 2, "base192s": "3", "base256s": 4, "perWord": 5}"#,
            ConfigError::BadValue("base192s"),
        ),
        (
            r#", "ostiaSlhDsa": {"time": 1, "base128s": 2, "base192s": 3, "base256s": 18446744073709551616, "perWord": 5}"#,
            ConfigError::BadValue("base256s"),
        ),
        (
            r#", "ostiaSlhDsa": {"time": 1, "base128s": 2, "base192s": 3, "base256s": 4, "perWord": null}"#,
            ConfigError::BadValue("perWord"),
        ),
        (
            r#", "ostiaSlhDsa": {"time": [1], "base128s": 2, "base192s": 3, "base256s": 4, "perWord": 5}"#,
            ConfigError::BadValue("time"),
        ),
        // a field that is not an object
        (r#", "ostiaSlhDsa": null"#, ConfigError::NotAnObject),
        (
            r#", "ostiaSlhDsa": [1, 2, 3, 4, 5]"#,
            ConfigError::NotAnObject,
        ),
        (r#", "ostiaSlhDsa": 7"#, ConfigError::NotAnObject),
        (r#", "ostiaSlhDsa": "time""#, ConfigError::NotAnObject),
    ];
    for (object, want) in cases {
        assert_eq!(settings_from_config(&config(object)), Err(want), "{object}");
    }
}
