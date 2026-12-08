// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Claims, the claim set behind `HASCLAIM`, and the two ML-DSA protocol verifiers.

use crate::rules::Rules;
use crate::tx::{Address, Frame, FrameTx, Mode};
use crate::u256::Word;
use crate::{
    Keccak, MAX_FRAMES, MLDSA65_VERIFIER, MLDSA87_VERIFIER, PROOF_LEN_65, PROOF_LEN_87,
    WARM_ACCESS_GAS,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Claim {
    /// The verifier's address, left-padded.
    pub verifier: Word,
    pub key: Word,
    /// The resolved message.
    pub msg: Word,
}

/// The claims of a transaction's proof frames, built once after its signature hash.
pub struct ClaimSet {
    claims: [Claim; MAX_FRAMES],
    len: usize,
}

fn word_at(data: &[u8], at: usize) -> Word {
    let mut w = [0u8; 32];
    if data.len() > at {
        let n = (data.len() - at).min(32);
        w[..n].copy_from_slice(&data[at..at + n]);
    }
    w
}

/// `(key, msg, proof)` of a proof frame, a zero `msg` replaced by the signature hash.
pub fn resolve_claim<'a>(frame: &Frame<'a>, sig_hash: &Word) -> (Word, Word, &'a [u8]) {
    let key = word_at(frame.data, 0);
    let mut msg = word_at(frame.data, 32);
    if msg == [0u8; 32] {
        msg = *sig_hash;
    }
    let proof = frame.data.get(64..).unwrap_or(&[]);
    (key, msg, proof)
}

fn pad(a: &Address) -> Word {
    let mut w = [0u8; 32];
    w[12..].copy_from_slice(a);
    w
}

/// The claim of every proof frame, each made once the signature hash is known.
pub fn claim_set(tx: &FrameTx<'_>, sig_hash: &Word) -> ClaimSet {
    let empty = Claim {
        verifier: [0; 32],
        key: [0; 32],
        msg: [0; 32],
    };
    let mut set = ClaimSet {
        claims: [empty; MAX_FRAMES],
        len: 0,
    };
    for (i, f) in tx.frames().iter().enumerate() {
        if f.mode != Mode::Proof {
            continue;
        }
        let (key, msg, _) = resolve_claim(f, sig_hash);
        set.claims[set.len] = Claim {
            verifier: pad(&tx.resolved_target(i)),
            key,
            msg,
        };
        set.len += 1;
    }
    set
}

impl ClaimSet {
    /// `HASCLAIM`: whole-word match against some proof frame. It depends only on the set, not on
    /// order, count or proofs. A verifier word with any of its upper 12 bytes set matches nothing.
    pub fn has(&self, verifier: &Word, key: &Word, msg: &Word) -> bool {
        self.claims[..self.len]
            .iter()
            .any(|c| c.verifier == *verifier && c.key == *key && c.msg == *msg)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verifier {
    MlDsa65,
    MlDsa87,
}

/// Whether the target is a protocol verifier: `0x7713` and `0x7714` only.
pub fn protocol_verifier(_rules: &Rules, target: &Address) -> Option<Verifier> {
    if *target == MLDSA65_VERIFIER {
        Some(Verifier::MlDsa65)
    } else if *target == MLDSA87_VERIFIER {
        Some(Verifier::MlDsa87)
    } else {
        None
    }
}

/// The configured gas of a verifier.
pub fn verifier_gas(rules: &Rules, v: Verifier) -> u64 {
    match v {
        Verifier::MlDsa65 => rules.entry.mldsa65_gas,
        Verifier::MlDsa87 => rules.entry.mldsa87_gas,
    }
}

/// The precompile address, key length, signature length and proof length of a level.
fn level(v: Verifier) -> (u8, usize, usize, usize) {
    match v {
        Verifier::MlDsa65 => (0x13, 1952, 3309, PROOF_LEN_65),
        Verifier::MlDsa87 => (0x14, 2592, 4627, PROOF_LEN_87),
    }
}

/// The largest input of `ostia_mldsa::run`: key, signature and a 32-byte message.
const RUN_INPUT_MAX: usize = PROOF_LEN_87 + 32;

fn check(
    rules: &Rules,
    v: Verifier,
    key: &Word,
    msg: &Word,
    proof: &[u8],
    gas_after_access: u64,
    keccak: Keccak,
) -> bool {
    let (addr, pk_len, _, proof_len) = level(v);
    if proof.len() != proof_len || gas_after_access < verifier_gas(rules, v) {
        return false;
    }
    if keccak(&[&proof[..pk_len]]) != *key {
        return false;
    }
    let mut input = [0u8; RUN_INPUT_MAX];
    input[..proof_len].copy_from_slice(proof);
    input[proof_len..proof_len + 32].copy_from_slice(msg);
    match ostia_mldsa::run(addr, &rules.mldsa, &input[..proof_len + 32], u64::MAX) {
        Ok((_, out)) => out[31] == 1,
        Err(_) => false,
    }
}

/// The check on the input `key || msg || proof`: the proof has exactly the level's length, the
/// keccak of its first `pk_len` bytes is `key`, and the ML-DSA check of FIPS 204 with the empty
/// context over the 32-byte `msg` accepts. `frame_gas_after_access` must cover the configured
/// gas, else false.
pub fn verify_claim(
    rules: &Rules,
    v: Verifier,
    input: &[u8],
    frame_gas_after_access: u64,
    keccak: Keccak,
) -> bool {
    if input.len() < 64 {
        return false;
    }
    let key = word_at(input, 0);
    let msg = word_at(input, 32);
    check(
        rules,
        v,
        &key,
        &msg,
        &input[64..],
        frame_gas_after_access,
        keccak,
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ProofEval {
    Holds,
    Fails,
    /// The target is not a protocol verifier: the adapter runs the pure-context call.
    ContractVerifier,
}

/// The whole decision for proof frame `i` when its target is a protocol verifier. The frame is
/// charged `WARM_ACCESS_GAS` first and then the verifier's gas, out of `exec_limit`; it reads no
/// state. A target that is not a protocol verifier, `0x81a1` to `0x81a3` included, is
/// `ContractVerifier` here (the adapter's default code reverts for an account with no code).
pub fn eval_proof_frame(
    rules: &Rules,
    tx: &FrameTx<'_>,
    i: usize,
    sig_hash: &Word,
    keccak: Keccak,
) -> ProofEval {
    let Some(f) = tx.frames().get(i) else {
        return ProofEval::Fails;
    };
    let Some(v) = protocol_verifier(rules, &tx.resolved_target(i)) else {
        return ProofEval::ContractVerifier;
    };
    let Some(after) = f.exec_limit.checked_sub(WARM_ACCESS_GAS) else {
        return ProofEval::Fails;
    };
    let (key, msg, proof) = resolve_claim(f, sig_hash);
    if f.data.len() < 64 || !check(rules, v, &key, &msg, proof, after, keccak) {
        return ProofEval::Fails;
    }
    ProofEval::Holds
}
