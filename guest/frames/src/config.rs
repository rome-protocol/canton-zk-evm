// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Reads the rule sets from the chain config: `"ostiaFrames": [{"rev": 1, "time": T, "mldsa65Gas": 66200,
//! "mldsa87Gas": 112600}, {"rev": 2, "time": T, "verifiers": {"0x7713": 66200}}]`. Each entry has exactly
//! its revision's keys; the field is absent or valid, so that the node and the guest stop alike.

use crate::claims::{precompile_served, VERIFIERS};
use crate::rules::{min_verifier_gas, RuleEntry, Settings, MAX_RULE_SETS};
use crate::schedule::MlDsaSchedule;
use crate::tx::Address;
use crate::{MLDSA65_VERIFIER, MLDSA87_VERIFIER};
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
    UnknownVerifier,
    PrecompileNotServed(Address),
    VerifierGasBelowCost(Address),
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
    slhdsa: Option<&ostia_slhdsa::Settings>,
) -> Result<Option<Settings>, ConfigError> {
    let genesis: Value = serde_json::from_str(genesis_json).map_err(|_| ConfigError::NotAConfig)?;
    settings_from_config(
        genesis.get("config").ok_or(ConfigError::NotAConfig)?,
        mldsa,
        slhdsa,
    )
}

/// The rule sets in a chain config object: `Ok(None)` when it has no `ostiaFrames`.
pub fn settings_from_config(
    config: &Value,
    mldsa: Option<&MlDsaSchedule>,
    slhdsa: Option<&ostia_slhdsa::Settings>,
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
    let blank = RuleEntry {
        rev: 0,
        time: 0,
        gas: [None; VERIFIERS.len()],
    };
    let mut out = Settings {
        len: 0,
        entries: [blank; MAX_RULE_SETS],
    };
    for v in list {
        let o = v.as_object().ok_or(ConfigError::NotAnObject)?;
        let rev = num(v, "rev")?;
        let keys: &[&str] = match rev {
            1 => &["rev", "time", "mldsa65Gas", "mldsa87Gas"],
            2 => &["rev", "time", "verifiers"],
            _ => return Err(ConfigError::UnknownRev(rev)),
        };
        if o.keys().any(|k| !keys.contains(&k.as_str())) {
            return Err(ConfigError::UnknownKey);
        }
        let time = num(v, "time")?;
        let gas = if rev == 1 {
            rev1_gas(num(v, "mldsa65Gas")?, num(v, "mldsa87Gas")?)
        } else {
            rev2_gas(v)?
        };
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
        let l87 = sched.base().l87.ok_or(ConfigError::NeedsMlDsa)?;
        let s_start = sched.at(time);
        for (i, row) in VERIFIERS.iter().enumerate() {
            if gas[i].is_some()
                && !precompile_served(row.scheme.precompile, Some(&s_start), slhdsa, time)
            {
                return Err(ConfigError::PrecompileNotServed(row.address));
            }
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
        let mut s_at = s_start;
        let mut later = sched
            .prices()
            .iter()
            .map(|p| p.time)
            .filter(|t| *t > time && next.is_none_or(|n| *t < n));
        loop {
            for (i, row) in VERIFIERS.iter().enumerate() {
                if gas[i].is_some_and(|g| g < min_verifier_gas(row, &s_at, slhdsa)) {
                    return Err(ConfigError::VerifierGasBelowCost(row.address));
                }
            }
            match later.next() {
                Some(t) => s_at = sched.at(t),
                None => break,
            }
        }
        out.entries[out.len] = RuleEntry {
            rev: rev as u32,
            time,
            gas,
        };
        out.len += 1;
    }
    if out.len == 0 && mldsa.is_some_and(|m| !m.prices().is_empty()) {
        return Err(ConfigError::PricesNeedRuleSet);
    }
    Ok(Some(out))
}

fn num(v: &Value, k: &'static str) -> Result<u64, ConfigError> {
    v.get(k)
        .ok_or(ConfigError::MissingKey(k))?
        .as_u64()
        .ok_or(ConfigError::BadValue(k))
}

/// Rule set 1's two keys: the gas of `0x7713` and of `0x7714`; every other row is not held.
fn rev1_gas(g65: u64, g87: u64) -> [Option<u64>; VERIFIERS.len()] {
    VERIFIERS.map(|row| match row.address {
        MLDSA65_VERIFIER => Some(g65),
        MLDSA87_VERIFIER => Some(g87),
        _ => None,
    })
}

/// Rule set 2's `verifiers`: a non-empty object of unsigned integers keyed by the rows' addresses.
fn rev2_gas(v: &Value) -> Result<[Option<u64>; VERIFIERS.len()], ConfigError> {
    let map = v
        .get("verifiers")
        .ok_or(ConfigError::MissingKey("verifiers"))?
        .as_object()
        .ok_or(ConfigError::NotAnObject)?;
    if map.is_empty() {
        return Err(ConfigError::BadValue("verifiers"));
    }
    let mut gas = [None; VERIFIERS.len()];
    for (k, g) in map {
        let i = row_of(k).ok_or(ConfigError::UnknownVerifier)?;
        gas[i] = Some(g.as_u64().ok_or(ConfigError::BadValue("verifiers"))?);
    }
    Ok(gas)
}

/// The row a key names: `0x` and the address's lower-case hex without leading zeros.
fn row_of(key: &str) -> Option<usize> {
    VERIFIERS.iter().position(|r| {
        let digits = r
            .address
            .iter()
            .flat_map(|b| [b >> 4, b & 15])
            .skip_while(|d| *d == 0);
        key.strip_prefix("0x").is_some_and(|h| {
            h.bytes()
                .eq(digits.map(|d| b"0123456789abcdef"[d as usize]))
        })
    })
}
