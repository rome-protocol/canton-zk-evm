// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The `ostiaFrames` settings and their activation rule.

use crate::claims::Verifier;
use crate::PROOF_LEN_65;

pub const MAX_RULE_SETS: usize = 4;

/// One entry of the genesis list. Values of the chain config, never constants.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RuleEntry {
    pub rev: u32,
    /// The first block timestamp at which this rule set applies.
    pub time: u64,
    /// The gas of a claim at `0x7713`.
    pub mldsa65_gas: u64,
    /// The gas of a claim at `0x7714`.
    pub mldsa87_gas: u64,
}

/// The whole field: at most `MAX_RULE_SETS` entries, strictly increasing in `rev` and in `time`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Settings {
    pub len: usize,
    pub entries: [RuleEntry; MAX_RULE_SETS],
}

/// What the engines hold for one block: the entry in force at its timestamp, and the settings
/// of the ML-DSA crate the verifiers run on.
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub entry: RuleEntry,
    pub mldsa: ostia_mldsa::Settings,
}

/// The entry with the greatest `time` not above the timestamp. `None` before the first `time`,
/// with no settings, or with no ML-DSA settings to run the verifiers on: a type 0x06 transaction
/// is then refused by the pool and invalid in a block.
pub fn rules_at(
    s: Option<&Settings>,
    mldsa: Option<&ostia_mldsa::Settings>,
    block_timestamp: u64,
) -> Option<Rules> {
    let s = s?;
    let mldsa = *mldsa?;
    let n = s.len.min(MAX_RULE_SETS);
    let mut best: Option<RuleEntry> = None;
    for e in &s.entries[..n] {
        if e.time <= block_timestamp && best.is_none_or(|b| e.time >= b.time) {
            best = Some(*e);
        }
    }
    best.map(|entry| Rules { entry, mldsa })
}

/// The lowest gas a verifier's configured value may have: the precompile's gas for its fixed
/// part plus one message word, plus the keccak of the key (30 + 6 per word). 66,158 on the live
/// settings for ML-DSA-65.
pub fn min_verifier_gas(v: Verifier, m: &ostia_mldsa::Settings) -> u64 {
    let (addr, proof_len, pk_len) = match v {
        Verifier::MlDsa65 => (0x13u8, PROOF_LEN_65, 1952usize),
        Verifier::MlDsa87 => (0x14u8, crate::PROOF_LEN_87, 2592usize),
    };
    let key_hash = 30 + 6 * pk_len.div_ceil(32) as u64;
    ostia_mldsa::gas(addr, m, proof_len + 32).saturating_add(key_hash)
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: ostia_mldsa::Settings = ostia_mldsa::Settings {
        time: 10,
        base44: 39_168,
        base65: 65_720,
        per_word: 42,
        l87: Some(ostia_mldsa::Level87 {
            time87: 10,
            base87: 112_000,
        }),
    };
    const E1: RuleEntry = RuleEntry {
        rev: 1,
        time: 100,
        mldsa65_gas: 66_200,
        mldsa87_gas: 112_600,
    };

    fn two() -> Settings {
        let mut s = Settings {
            len: 2,
            entries: [E1; MAX_RULE_SETS],
        };
        s.entries[1] = RuleEntry {
            rev: 2,
            time: 200,
            ..E1
        };
        s
    }

    #[test]
    fn activation() {
        let s = two();
        assert!(rules_at(Some(&s), Some(&M), 99).is_none());
        assert_eq!(rules_at(Some(&s), Some(&M), 100).unwrap().entry.rev, 1);
        assert_eq!(rules_at(Some(&s), Some(&M), 199).unwrap().entry.rev, 1);
        assert_eq!(rules_at(Some(&s), Some(&M), 200).unwrap().entry.rev, 2);
        assert_eq!(rules_at(Some(&s), Some(&M), u64::MAX).unwrap().entry.rev, 2);
        assert!(rules_at(None, Some(&M), 1000).is_none());
        assert!(rules_at(Some(&s), None, 1000).is_none());
    }

    #[test]
    fn min_gas_of_the_live_settings() {
        assert_eq!(min_verifier_gas(Verifier::MlDsa65, &M), 66_158);
        assert_eq!(min_verifier_gas(Verifier::MlDsa87, &M), 112_558);
    }
}
