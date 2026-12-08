// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Reads the settings from the chain config: `"ostiaMlDsa": {"time": T, "base44": 39168,
//! "base65": 65720, "perWord": 42}`, and `"time87"` and `"base87"` for ML-DSA-87, together or neither.
//! The four keys or the whole object absent; anything else (a missing key, an unknown key, a value
//! that is not an unsigned 64-bit integer, a `time87` below `time`) is an error, so that the node
//! and the guest stop alike.

use crate::{Level87, Settings};
use serde_json::Value;

/// The key in the chain config.
const KEY: &str = "ostiaMlDsa";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigError {
    /// The text is not JSON, or has no `config` object.
    NotAConfig,
    /// `ostiaMlDsa` is not an object.
    NotAnObject,
    /// One of the four keys is missing, or one of `time87` and `base87` is there without the other.
    MissingKey(&'static str),
    /// A key other than the four, `time87` and `base87`.
    UnknownKey,
    /// A value that is not an unsigned 64-bit integer.
    BadValue(&'static str),
    /// `time87` is below `time`: 0x14 would start before the other two.
    Time87BeforeTime,
}

/// The settings in a genesis file's `config`: `Ok(None)` when it has no `ostiaMlDsa`.
pub fn settings_from_genesis(genesis_json: &str) -> Result<Option<Settings>, ConfigError> {
    let genesis: Value = serde_json::from_str(genesis_json).map_err(|_| ConfigError::NotAConfig)?;
    settings_from_config(genesis.get("config").ok_or(ConfigError::NotAConfig)?)
}

/// The settings in a chain config object: `Ok(None)` when it has no `ostiaMlDsa`.
pub fn settings_from_config(config: &Value) -> Result<Option<Settings>, ConfigError> {
    let Some(object) = config.as_object().ok_or(ConfigError::NotAConfig)?.get(KEY) else {
        return Ok(None);
    };
    let object = object.as_object().ok_or(ConfigError::NotAnObject)?;
    const KEYS: [&str; 6] = ["time", "base44", "base65", "perWord", "time87", "base87"];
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
    let time = get("time")?;
    let base44 = get("base44")?;
    let base65 = get("base65")?;
    let per_word = get("perWord")?;
    let l87 = match (object.contains_key("time87"), object.contains_key("base87")) {
        (false, false) => None,
        (true, false) => return Err(ConfigError::MissingKey("base87")),
        (false, true) => return Err(ConfigError::MissingKey("time87")),
        (true, true) => {
            let time87 = get("time87")?;
            let base87 = get("base87")?;
            if time87 < time {
                return Err(ConfigError::Time87BeforeTime);
            }
            Some(Level87 { time87, base87 })
        }
    };
    Ok(Some(Settings {
        time,
        base44,
        base65,
        per_word,
        l87,
    }))
}
