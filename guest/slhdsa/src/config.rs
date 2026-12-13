// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Reads the settings from the chain config: `"ostiaSlhDsa": {"time": T, "base128s": u64, "base192s": u64,
//! "base256s": u64, "perWord": u64}`, exactly these five keys, or no field at all. Anything else (a missing
//! key, an unknown key, a value that is not an unsigned 64-bit integer, a field that is not an object) is
//! an error, so that the node and the guest stop alike.

use crate::Settings;
use serde_json::Value;

/// The key in the chain config.
const KEY: &str = "ostiaSlhDsa";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigError {
    /// The config is not an object.
    NotAConfig,
    /// `ostiaSlhDsa` is not an object.
    NotAnObject,
    /// One of the five keys is missing.
    MissingKey(&'static str),
    /// A key other than the five.
    UnknownKey,
    /// A value that is not an unsigned 64-bit integer.
    BadValue(&'static str),
}

/// The settings in a chain config object: `Ok(None)` when it has no `ostiaSlhDsa`.
pub fn settings_from_config(config: &Value) -> Result<Option<Settings>, ConfigError> {
    let Some(object) = config.as_object().ok_or(ConfigError::NotAConfig)?.get(KEY) else {
        return Ok(None);
    };
    let object = object.as_object().ok_or(ConfigError::NotAnObject)?;
    const KEYS: [&str; 5] = ["time", "base128s", "base192s", "base256s", "perWord"];
    if object.keys().any(|k| !KEYS.contains(&k.as_str())) {
        return Err(ConfigError::UnknownKey);
    }
    let get = |k: &'static str| -> Result<u64, ConfigError> {
        object
            .get(k)
            .ok_or(ConfigError::MissingKey(k))?
            .as_u64()
            .ok_or(ConfigError::BadValue(k))
    };
    Ok(Some(Settings {
        time: get("time")?,
        base128s: get("base128s")?,
        base192s: get("base192s")?,
        base256s: get("base256s")?,
        per_word: get("perWord")?,
    }))
}
