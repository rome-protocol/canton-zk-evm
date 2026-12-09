// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The price schedule of the ML-DSA precompiles: the `ostia_mldsa::Settings` of a block, by its timestamp.
//!
//! `ostiaMlDsa` keeps its keys as they are (the first entry: `base44`, `base65`, `perWord` and, with `time87`, `base87`) and may carry a list
//! `prices` of later entries, each `{time, base44, base65, base87, perWord}`. A block is priced by the last entry whose `time` is not above
//! its timestamp. `time` and `time87`, the moments at which the addresses start to exist, never change: only the prices do. With no list the
//! schedule is the one entry, and `at` returns the settings it was made from for every timestamp.
//!
//! The ML-DSA crate's `Settings` stay as they are (the proofs cover them): the node and the guest read the schedule and pass the settings
//! of the block to `ostia_mldsa::run`, as before.

use ostia_mldsa::{Level87, Settings};

/// The most price entries after the first entry.
pub const MAX_PRICE_ENTRIES: usize = 4;

/// One later entry of the price list. Values of the chain config, never constants.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PriceEntry {
    /// The first block timestamp at which these prices apply.
    pub time: u64,
    /// Base gas of ML-DSA-44.
    pub base44: u64,
    /// Base gas of ML-DSA-65.
    pub base65: u64,
    /// Base gas of ML-DSA-87.
    pub base87: u64,
    /// Gas per 32-byte word of message, at every level.
    pub per_word: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScheduleError {
    /// More than `MAX_PRICE_ENTRIES` entries in the list.
    TooManyPrices,
    /// An entry whose `time` is not above the one before it (the first entry's is `ostiaMlDsa.time`).
    TimeNotIncreasing,
    /// A price list with no `time87` and `base87` in `ostiaMlDsa`: the entries carry a price for ML-DSA-87.
    Needs87,
}

/// The first entry (the settings of `ostiaMlDsa`) and the later ones, strictly increasing in `time`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MlDsaSchedule {
    base: Settings,
    len: usize,
    entries: [PriceEntry; MAX_PRICE_ENTRIES],
}

const BLANK: PriceEntry = PriceEntry {
    time: 0,
    base44: 0,
    base65: 0,
    base87: 0,
    per_word: 0,
};

impl MlDsaSchedule {
    /// The schedule of one entry: `at` is `base` at every timestamp. This is a chain with no price list.
    pub const fn single(base: Settings) -> Self {
        Self {
            base,
            len: 0,
            entries: [BLANK; MAX_PRICE_ENTRIES],
        }
    }

    /// The first entry and the later ones. Their times must be strictly increasing from `base.time`, and a list needs ML-DSA-87 in `base`.
    pub fn new(base: Settings, prices: &[PriceEntry]) -> Result<Self, ScheduleError> {
        if prices.len() > MAX_PRICE_ENTRIES {
            return Err(ScheduleError::TooManyPrices);
        }
        if !prices.is_empty() && base.l87.is_none() {
            return Err(ScheduleError::Needs87);
        }
        let mut prev = base.time;
        for e in prices {
            if e.time <= prev {
                return Err(ScheduleError::TimeNotIncreasing);
            }
            prev = e.time;
        }
        let mut s = Self::single(base);
        s.entries[..prices.len()].copy_from_slice(prices);
        s.len = prices.len();
        Ok(s)
    }

    /// The first entry: the settings of the chain config's own keys.
    pub fn base(&self) -> &Settings {
        &self.base
    }

    /// The later entries, in order.
    pub fn prices(&self) -> &[PriceEntry] {
        &self.entries[..self.len]
    }

    /// The settings of a block with this timestamp: the first entry's, with the prices of the last later entry whose `time` is not above it.
    pub fn at(&self, block_timestamp: u64) -> Settings {
        let mut s = self.base;
        for e in self.prices() {
            if e.time <= block_timestamp {
                s.base44 = e.base44;
                s.base65 = e.base65;
                s.per_word = e.per_word;
                if let Some(l) = s.l87 {
                    s.l87 = Some(Level87 {
                        time87: l.time87,
                        base87: e.base87,
                    });
                }
            }
        }
        s
    }
}

#[cfg(feature = "config")]
mod parse {
    use super::{MlDsaSchedule, PriceEntry, ScheduleError, MAX_PRICE_ENTRIES};
    use serde_json::{Map, Value};

    /// The key of the price list inside `ostiaMlDsa`.
    const PRICES: &str = "prices";

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ScheduleConfigError {
        /// `ostiaMlDsa` without its price list is not valid: the ML-DSA crate's own reader says why.
        Base(ostia_mldsa::ConfigError),
        /// `prices` is not an array.
        PricesNotAnArray,
        /// An entry of `prices` that is not an object.
        PriceNotAnObject,
        /// One of the five keys of an entry is missing.
        PriceMissingKey(&'static str),
        /// A key other than `time`, `base44`, `base65`, `base87` and `perWord` in an entry.
        PriceUnknownKey,
        /// A value that is not an unsigned 64-bit integer.
        PriceBadValue(&'static str),
        /// The list as a whole is not valid.
        Schedule(ScheduleError),
    }

    /// The schedule in a genesis file's `config`: `Ok(None)` when it has no `ostiaMlDsa`.
    pub fn mldsa_schedule_from_genesis(
        genesis_json: &str,
    ) -> Result<Option<MlDsaSchedule>, ScheduleConfigError> {
        let genesis: Value = serde_json::from_str(genesis_json)
            .map_err(|_| ScheduleConfigError::Base(ostia_mldsa::ConfigError::NotAConfig))?;
        mldsa_schedule_from_config(
            genesis
                .get("config")
                .ok_or(ScheduleConfigError::Base(ostia_mldsa::ConfigError::NotAConfig))?,
        )
    }

    /// The schedule in a chain config object: `Ok(None)` when it has no `ostiaMlDsa`. The keys other than `prices` are read by the ML-DSA crate's own
    /// reader, which refuses `prices` as an unknown key: a reader that does not know the list cannot take a config that has one.
    pub fn mldsa_schedule_from_config(
        config: &Value,
    ) -> Result<Option<MlDsaSchedule>, ScheduleConfigError> {
        use ScheduleConfigError as E;
        let Some(field) = config
            .as_object()
            .ok_or(E::Base(ostia_mldsa::ConfigError::NotAConfig))?
            .get("ostiaMlDsa")
        else {
            return Ok(None);
        };
        let (rest, list) = match field.as_object() {
            Some(m) => {
                let mut m = m.clone();
                let list = m.remove(PRICES);
                (Value::Object(m), list)
            }
            None => (field.clone(), None),
        };
        let mut wrapped = Map::new();
        wrapped.insert("ostiaMlDsa".into(), rest);
        let base = ostia_mldsa::settings_from_config(&Value::Object(wrapped))
            .map_err(E::Base)?
            .ok_or(E::Base(ostia_mldsa::ConfigError::NotAnObject))?;
        let Some(list) = list else {
            return Ok(Some(MlDsaSchedule::single(base)));
        };
        let list = list.as_array().ok_or(E::PricesNotAnArray)?;
        if list.len() > MAX_PRICE_ENTRIES {
            return Err(E::Schedule(ScheduleError::TooManyPrices));
        }
        const KEYS: [&str; 5] = ["time", "base44", "base65", "base87", "perWord"];
        let mut entries = [PriceEntry {
            time: 0,
            base44: 0,
            base65: 0,
            base87: 0,
            per_word: 0,
        }; MAX_PRICE_ENTRIES];
        for (i, v) in list.iter().enumerate() {
            let o = v.as_object().ok_or(E::PriceNotAnObject)?;
            if o.keys().any(|k| !KEYS.contains(&k.as_str())) {
                return Err(E::PriceUnknownKey);
            }
            let get = |k: &'static str| -> Result<u64, E> {
                o.get(k)
                    .ok_or(E::PriceMissingKey(k))?
                    .as_u64()
                    .ok_or(E::PriceBadValue(k))
            };
            entries[i] = PriceEntry {
                time: get("time")?,
                base44: get("base44")?,
                base65: get("base65")?,
                base87: get("base87")?,
                per_word: get("perWord")?,
            };
        }
        MlDsaSchedule::new(base, &entries[..list.len()])
            .map(Some)
            .map_err(E::Schedule)
    }
}

#[cfg(feature = "config")]
pub use parse::{mldsa_schedule_from_config, mldsa_schedule_from_genesis, ScheduleConfigError};
