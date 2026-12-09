// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Reads the rule sets from the chain config: `"ostiaFrames": [{"rev": 1, "time": T,
//! "mldsa65Gas": 66200, "mldsa87Gas": 112600}]`. Each entry has exactly these four keys; the
//! field is absent or valid, so that the node and the guest stop alike.

use crate::claims::Verifier;
use crate::rules::{min_verifier_gas, RuleEntry, Settings, MAX_RULE_SETS};
use serde_json::Value;

const KEY: &str = "ostiaFrames";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigError {
    NotAConfig,
    NotAnArray,
    NotAnObject,
    MissingKey(&'static str),
    UnknownKey,
    BadValue(&'static str),
    TooManyRuleSets,
    UnknownRev(u64),
    RevNotIncreasing,
    TimeNotIncreasing,
    /// An entry with no `ostiaMlDsa`, or with no `time87` and `base87` in it.
    NeedsMlDsa,
    /// An entry whose `time` is below `ostiaMlDsa.time`.
    StartsBeforeMlDsaTime,
    /// An entry whose `time` is below `ostiaMlDsa.time87`.
    StartsBeforeTime87,
    Mldsa65GasBelowCost,
    Mldsa87GasBelowCost,
}

/// The rule sets in a genesis file's `config`: `Ok(None)` when it has no `ostiaFrames`.
pub fn settings_from_genesis(
    genesis_json: &str,
    mldsa: Option<&ostia_mldsa::Settings>,
) -> Result<Option<Settings>, ConfigError> {
    let genesis: Value = serde_json::from_str(genesis_json).map_err(|_| ConfigError::NotAConfig)?;
    settings_from_config(genesis.get("config").ok_or(ConfigError::NotAConfig)?, mldsa)
}

/// The rule sets in a chain config object: `Ok(None)` when it has no `ostiaFrames`.
pub fn settings_from_config(
    config: &Value,
    mldsa: Option<&ostia_mldsa::Settings>,
) -> Result<Option<Settings>, ConfigError> {
    let Some(list) = config.as_object().ok_or(ConfigError::NotAConfig)?.get(KEY) else {
        return Ok(None);
    };
    let list = list.as_array().ok_or(ConfigError::NotAnArray)?;
    if list.len() > MAX_RULE_SETS {
        return Err(ConfigError::TooManyRuleSets);
    }
    const KEYS: [&str; 4] = ["rev", "time", "mldsa65Gas", "mldsa87Gas"];
    let blank = RuleEntry {
        rev: 0,
        time: 0,
        mldsa65_gas: 0,
        mldsa87_gas: 0,
    };
    let mut out = Settings {
        len: 0,
        entries: [blank; MAX_RULE_SETS],
    };
    for v in list {
        let o = v.as_object().ok_or(ConfigError::NotAnObject)?;
        if o.keys().any(|k| !KEYS.contains(&k.as_str())) {
            return Err(ConfigError::UnknownKey);
        }
        let get = |k: &'static str| -> Result<u64, ConfigError> {
            o.get(k)
                .ok_or(ConfigError::MissingKey(k))?
                .as_u64()
                .ok_or(ConfigError::BadValue(k))
        };
        let rev = get("rev")?;
        let time = get("time")?;
        let g65 = get("mldsa65Gas")?;
        let g87 = get("mldsa87Gas")?;
        if rev != 1 {
            return Err(ConfigError::UnknownRev(rev));
        }
        if out.len > 0 {
            let prev = out.entries[out.len - 1];
            if rev <= prev.rev as u64 {
                return Err(ConfigError::RevNotIncreasing);
            }
            if time <= prev.time {
                return Err(ConfigError::TimeNotIncreasing);
            }
        }
        let m = mldsa.ok_or(ConfigError::NeedsMlDsa)?;
        let l87 = m.l87.ok_or(ConfigError::NeedsMlDsa)?;
        if time < m.time {
            return Err(ConfigError::StartsBeforeMlDsaTime);
        }
        if time < l87.time87 {
            return Err(ConfigError::StartsBeforeTime87);
        }
        if g65 < min_verifier_gas(Verifier::MlDsa65, m) {
            return Err(ConfigError::Mldsa65GasBelowCost);
        }
        if g87 < min_verifier_gas(Verifier::MlDsa87, m) {
            return Err(ConfigError::Mldsa87GasBelowCost);
        }
        out.entries[out.len] = RuleEntry {
            rev: rev as u32,
            time,
            mldsa65_gas: g65,
            mldsa87_gas: g87,
        };
        out.len += 1;
    }
    Ok(Some(out))
}
