// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The verdict of a protocol verifier's claim, remembered: the same claim is verified once in the node.
//!
//! The builder checks a proof frame's claim when it builds a block, and the engine checks it again when it imports the block.
//! The check is a pure function of the verifier, the frame's gas, the verifier's configured gas, the ML-DSA settings in force and the claim's key, message and proof, so
//! its verdict can be kept, keyed on all of them: a bounded table of the most recent claims for which the ML-DSA check ran. A claim that is refused before it (a proof of another length, a frame whose gas is under the
//! configured gas, a public key that does not hash to `key`) costs next to nothing to refuse, so its verdict is answered without the table and never pushes out a verdict
//! the table exists for. A hit gives the verdict a miss would have given, and nothing a block shows (gas, status, refusal) depends on which it was. The guest never uses
//! this table: it verifies every claim it runs.

use std::collections::{HashMap, VecDeque};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex, OnceLock,
};

use ostia_frames::{
    protocol_verifier, resolve_claim, verifier_gas, FrameTx, Keccak, ProofEval, Rules, Verifier, Word, PROOF_LEN_65, PROOF_LEN_87, WARM_ACCESS_GAS,
};

/// How many verdicts are kept (a proof is 5,261 or 7,219 bytes).
const CAPACITY: usize = 256;

/// The length of the public key at the start of a proof (FIPS 204): ML-DSA-65 and ML-DSA-87.
const KEY_LEN_65: usize = 1952;
const KEY_LEN_87: usize = 2592;

/// The ML-DSA settings in force, as fields: `ostia_mldsa::Settings` has no `Hash`. `l87` is `(time87, base87)`.
#[derive(PartialEq, Eq, Hash)]
struct MlDsaKey {
    time: u64,
    base44: u64,
    base65: u64,
    per_word: u64,
    l87: Option<(u64, u64)>,
}

impl MlDsaKey {
    /// Every field of the settings: a field added to `ostia_mldsa::Settings` makes this fail to compile until the key takes it.
    fn of(s: &ostia_mldsa::Settings) -> Self {
        let ostia_mldsa::Settings { time, base44, base65, per_word, l87 } = *s;
        Self { time, base44, base65, per_word, l87: l87.map(|ostia_mldsa::Level87 { time87, base87 }| (time87, base87)) }
    }
}

/// Everything the verdict depends on.
#[derive(PartialEq, Eq, Hash)]
struct Key {
    level: u8,
    exec_limit: u64,
    configured_gas: u64,
    mldsa: MlDsaKey,
    key: Word,
    msg: Word,
    proof: Vec<u8>,
}

#[derive(Default)]
struct Table {
    verdicts: HashMap<Arc<Key>, bool>,
    order: VecDeque<Arc<Key>>,
}

static TABLE: OnceLock<Mutex<Table>> = OnceLock::new();
static VERIFICATIONS: AtomicU64 = AtomicU64::new(0);

/// How many claims this process has verified with the ML-DSA check (a verdict taken from the table, and a claim refused before the check, are not counted).
pub fn claim_verifications() -> u64 {
    VERIFICATIONS.load(Ordering::Relaxed)
}

/// `ostia_frames::eval_proof_frame`, with the verdict of a protocol verifier's claim kept.
pub(crate) fn eval_proof_frame(rules: &Rules, tx: &FrameTx<'_>, i: usize, sig_hash: &Word, keccak: Keccak) -> ProofEval {
    // The verdict, which is always the core crate's; the table only decides whether it is worth keeping.
    let decide = || ostia_frames::eval_proof_frame(rules, tx, i, sig_hash, keccak);
    let Some(frame) = tx.frames().get(i) else { return decide() };
    let Some(v) = protocol_verifier(rules, &tx.resolved_target(i)) else { return decide() };
    let (key, msg, proof) = resolve_claim(frame, sig_hash);
    let (level, proof_len, key_len) = match v {
        Verifier::MlDsa65 => (65, PROOF_LEN_65, KEY_LEN_65),
        Verifier::MlDsa87 => (87, PROOF_LEN_87, KEY_LEN_87),
    };
    let configured_gas = verifier_gas(rules, v);
    // Refused before the ML-DSA check: nothing to save, and nothing worth a place in the table.
    let gas_covers = frame.exec_limit.checked_sub(WARM_ACCESS_GAS).is_some_and(|after| after >= configured_gas);
    if frame.data.len() < 64 || proof.len() != proof_len || !gas_covers || keccak(&[&proof[..key_len]]) != key {
        return decide();
    }
    let k = Key { level, exec_limit: frame.exec_limit, configured_gas, mldsa: MlDsaKey::of(&rules.mldsa), key, msg, proof: proof.to_vec() };
    let table = TABLE.get_or_init(Default::default);
    if let Some(holds) = table.lock().unwrap_or_else(|e| e.into_inner()).verdicts.get(&k) {
        return if *holds { ProofEval::Holds } else { ProofEval::Fails };
    }
    VERIFICATIONS.fetch_add(1, Ordering::Relaxed);
    let verdict = decide();
    let holds = match verdict {
        ProofEval::Holds => true,
        ProofEval::Fails => false,
        ProofEval::ContractVerifier => return verdict,
    };
    let k = Arc::new(k);
    let mut t = table.lock().unwrap_or_else(|e| e.into_inner());
    if t.verdicts.insert(k.clone(), holds).is_none() {
        t.order.push_back(k);
        while t.order.len() > CAPACITY {
            if let Some(old) = t.order.pop_front() {
                t.verdicts.remove(&old);
            }
        }
    }
    verdict
}
