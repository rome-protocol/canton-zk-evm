// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The `ostiaFrames` settings and their activation rule.

use crate::claims::{precompile_gas, VerifierRow, VERIFIERS};

pub const MAX_RULE_SETS: usize = 4;

/// One entry of the genesis list. Values of the chain config, never constants.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RuleEntry {
    pub rev: u32,
    /// The first block timestamp at which this rule set applies.
    pub time: u64,
    /// The configured gas of each row of `VERIFIERS`, `None` for a row this rule set does not hold.
    pub gas: [Option<u64>; VERIFIERS.len()],
}

/// The whole field: at most `MAX_RULE_SETS` entries, strictly increasing in `rev` and in `time`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Settings {
    pub len: usize,
    pub entries: [RuleEntry; MAX_RULE_SETS],
}

/// What the engines hold for one block: the entry in force at its timestamp, and the settings
/// of the ML-DSA and SLH-DSA crates the verifiers run on (`None`: the chain has no `ostiaSlhDsa`).
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub entry: RuleEntry,
    pub mldsa: ostia_mldsa::Settings,
    pub slhdsa: Option<ostia_slhdsa::Settings>,
}

/// The entry with the greatest `time` not above the timestamp. `None` before the first `time`,
/// with no settings, or with no ML-DSA settings to run the verifiers on: a type 0x06 transaction
/// is then refused by the pool and invalid in a block.
pub fn rules_at(
    s: Option<&Settings>,
    mldsa: Option<&ostia_mldsa::Settings>,
    slhdsa: Option<&ostia_slhdsa::Settings>,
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
    best.map(|entry| Rules {
        entry,
        mldsa,
        slhdsa: slhdsa.copied(),
    })
}

/// The lowest gas a row's configured value may have: the precompile's gas for its fixed
/// part plus one message word, plus the keccak of the key (30 + 6 per word). 66,158 on the live
/// settings for ML-DSA-65. `u64::MAX` for an SLH-DSA row with no SLH-DSA settings.
pub fn min_verifier_gas(
    row: &VerifierRow,
    m: &ostia_mldsa::Settings,
    s: Option<&ostia_slhdsa::Settings>,
) -> u64 {
    let scheme = row.scheme;
    let key_hash = 30 + 6 * scheme.key_len.div_ceil(32) as u64;
    precompile_gas(
        scheme.precompile,
        m,
        s,
        scheme.key_len + scheme.sig_len + 32,
    )
    .saturating_add(key_hash)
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
        gas: [Some(66_200), Some(112_600), None],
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
        assert!(rules_at(Some(&s), Some(&M), None, 99).is_none());
        assert_eq!(
            rules_at(Some(&s), Some(&M), None, 100).unwrap().entry.rev,
            1
        );
        assert_eq!(
            rules_at(Some(&s), Some(&M), None, 199).unwrap().entry.rev,
            1
        );
        assert_eq!(
            rules_at(Some(&s), Some(&M), None, 200).unwrap().entry.rev,
            2
        );
        assert_eq!(
            rules_at(Some(&s), Some(&M), None, u64::MAX)
                .unwrap()
                .entry
                .rev,
            2
        );
        assert!(rules_at(None, Some(&M), None, 1000).is_none());
        assert!(rules_at(Some(&s), None, None, 1000).is_none());
    }

    #[test]
    fn min_gas_of_the_live_settings() {
        assert_eq!(min_verifier_gas(&VERIFIERS[0], &M, None), 66_158);
        assert_eq!(min_verifier_gas(&VERIFIERS[1], &M, None), 112_558);
    }

    #[test]
    fn the_slhdsa_row_has_a_floor_only_with_slhdsa_settings() {
        const S: ostia_slhdsa::Settings = ostia_slhdsa::Settings {
            time: 10,
            base128s: 31_113,
            base192s: 91_255,
            base256s: 136_595,
            per_word: 30,
        };
        // 31,113 + 30 (one message word) + (30 + 6 * 1) for the keccak of the 32-byte key.
        assert_eq!(min_verifier_gas(&VERIFIERS[2], &M, Some(&S)), 31_179);
        assert_eq!(min_verifier_gas(&VERIFIERS[2], &M, None), u64::MAX);
        let r = rules_at(Some(&two()), Some(&M), Some(&S), 200).unwrap();
        assert_eq!(r.slhdsa, Some(S));
        assert_eq!(
            rules_at(Some(&two()), Some(&M), None, 200).unwrap().slhdsa,
            None
        );
    }
}
