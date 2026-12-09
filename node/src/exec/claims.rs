// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The verdict of a protocol verifier's claim, remembered: the same claim is verified once in the node.
//!
//! The builder checks a proof frame's claim when it builds a block (and the pool, when it simulates the frames), and the engine checks it again when it imports the block.
//! The check is a pure function of the verifier, the frame's gas, the verifier's configured gas and the claim's key, message and proof, so its verdict can be kept: a
//! bounded table of the most recent claims whose proof is as long as the level's, so that cheap failures never push an honest claim out. A hit gives the verdict a miss
//! would have given, and nothing a block shows (gas, status, refusal) depends on which it was. The guest never uses this table: it verifies every claim it runs.

use std::collections::{HashMap, VecDeque};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex, OnceLock,
};

use ostia_frames::{
    protocol_verifier, resolve_claim, verifier_gas, FrameTx, Keccak, ProofEval, Rules, Verifier, Word, PROOF_LEN_65, PROOF_LEN_87,
};

/// How many verdicts are kept (a proof is 5,261 or 7,219 bytes).
const CAPACITY: usize = 256;

/// Everything the verdict depends on.
#[derive(PartialEq, Eq, Hash)]
struct Key {
    level: u8,
    exec_limit: u64,
    configured_gas: u64,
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

/// How many claims this process has verified for real (a verdict taken from the table is not one).
pub fn claim_verifications() -> u64 {
    VERIFICATIONS.load(Ordering::Relaxed)
}

/// `ostia_frames::eval_proof_frame`, with the verdict of a protocol verifier's claim kept.
pub(crate) fn eval_proof_frame(rules: &Rules, tx: &FrameTx<'_>, i: usize, sig_hash: &Word, keccak: Keccak) -> ProofEval {
    let verify = || {
        VERIFICATIONS.fetch_add(1, Ordering::Relaxed);
        ostia_frames::eval_proof_frame(rules, tx, i, sig_hash, keccak)
    };
    let Some(frame) = tx.frames().get(i) else { return verify() };
    let Some(v) = protocol_verifier(rules, &tx.resolved_target(i)) else { return ostia_frames::eval_proof_frame(rules, tx, i, sig_hash, keccak) };
    let (key, msg, proof) = resolve_claim(frame, sig_hash);
    let (level, proof_len) = match v {
        Verifier::MlDsa65 => (65, PROOF_LEN_65),
        Verifier::MlDsa87 => (87, PROOF_LEN_87),
    };
    if frame.data.len() < 64 || proof.len() != proof_len {
        // Refused before any signature work: nothing to save.
        return verify();
    }
    let k = Key { level, exec_limit: frame.exec_limit, configured_gas: verifier_gas(rules, v), key, msg, proof: proof.to_vec() };
    let table = TABLE.get_or_init(Default::default);
    if let Some(holds) = table.lock().unwrap_or_else(|e| e.into_inner()).verdicts.get(&k) {
        return if *holds { ProofEval::Holds } else { ProofEval::Fails };
    }
    let verdict = verify();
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
