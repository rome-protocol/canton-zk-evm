// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Reads the rule sets from the chain config: `"ostiaFrames": [{"rev": 1, "time": T,
//! "mldsa65Gas": 66200, "mldsa87Gas": 112600}]`. Each entry has exactly these four keys; the
//! field is absent or valid, so that the node and the guest stop alike.

use crate::claims::Verifier;
use crate::rules::{min_verifier_gas, RuleEntry, Settings, MAX_RULE_SETS};
use crate::schedule::MlDsaSchedule;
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
    /// A price list in `ostiaMlDsa` and no rule set in `ostiaFrames`: the prices change at the moment of rule set 1.
    PricesNeedRuleSet,
    /// A price list whose first entry does not start at the `time` of rule set 1.
    PriceTimeNotRuleSetTime,
    /// A price list and a `time87` that is not the `time` of rule set 1.
    Time87NotRuleSetTime,
}

/// The rule sets in a genesis file's `config`: `Ok(None)` when it has no `ostiaFrames`.
pub fn settings_from_genesis(
    genesis_json: &str,
    mldsa: Option<&MlDsaSchedule>,
) -> Result<Option<Settings>, ConfigError> {
    let genesis: Value = serde_json::from_str(genesis_json).map_err(|_| ConfigError::NotAConfig)?;
    settings_from_config(genesis.get("config").ok_or(ConfigError::NotAConfig)?, mldsa)
}

/// The rule sets in a chain config object: `Ok(None)` when it has no `ostiaFrames`.
pub fn settings_from_config(
    config: &Value,
    mldsa: Option<&MlDsaSchedule>,
) -> Result<Option<Settings>, ConfigError> {
    let Some(list) = config.as_object().ok_or(ConfigError::NotAConfig)?.get(KEY) else {
        // The price list of `ostiaMlDsa` changes the prices at the time of rule set 1: without a rule set there is no such time.
        return match mldsa {
            Some(m) if !m.prices().is_empty() => Err(ConfigError::PricesNeedRuleSet),
            _ => Ok(None),
        };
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
        let sched = mldsa.ok_or(ConfigError::NeedsMlDsa)?;
        let m = sched.base();
        let l87 = m.l87.ok_or(ConfigError::NeedsMlDsa)?;
        if time < m.time {
            return Err(ConfigError::StartsBeforeMlDsaTime);
        }
        if time < l87.time87 {
            return Err(ConfigError::StartsBeforeTime87);
        }
        if out.len == 0 && !sched.prices().is_empty() {
            // One moment for the release: the new prices, 0x14 and rule set 1 all start at `time`.
            if sched.prices()[0].time != time {
                return Err(ConfigError::PriceTimeNotRuleSetTime);
            }
            if l87.time87 != time {
                return Err(ConfigError::Time87NotRuleSetTime);
            }
        }
        // The gas of the entry may not be below the cost under any prices that apply while the entry is in force: the ones at its start and
        // those of every price entry that starts before the next rule set.
        let next = list.get(out.len + 1).and_then(|n| n.get("time")?.as_u64());
        let mut s_at = sched.at(time);
        let mut later = sched
            .prices()
            .iter()
            .map(|p| p.time)
            .filter(|t| *t > time && next.is_none_or(|n| *t < n));
        loop {
            if g65 < min_verifier_gas(Verifier::MlDsa65, &s_at) {
                return Err(ConfigError::Mldsa65GasBelowCost);
            }
            if g87 < min_verifier_gas(Verifier::MlDsa87, &s_at) {
                return Err(ConfigError::Mldsa87GasBelowCost);
            }
            match later.next() {
                Some(t) => s_at = sched.at(t),
                None => break,
            }
        }
        out.entries[out.len] = RuleEntry {
            rev: rev as u32,
            time,
            mldsa65_gas: g65,
            mldsa87_gas: g87,
        };
        out.len += 1;
    }
    if out.len == 0 && mldsa.is_some_and(|m| !m.prices().is_empty()) {
        return Err(ConfigError::PricesNeedRuleSet);
    }
    Ok(Some(out))
}
