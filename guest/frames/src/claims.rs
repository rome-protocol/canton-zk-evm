// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Claims, the claim set behind `HASCLAIM`, and the protocol verifiers: the rows of one table.

use crate::rules::Rules;
use crate::tx::{Address, Frame, FrameTx, Mode};
use crate::u256::Word;
use crate::{addr16, Keccak, MAX_FRAMES, MLDSA65_VERIFIER, MLDSA87_VERIFIER, WARM_ACCESS_GAS};
use ostia_frames_proved::verifier::{self, word_at, Crypto};

pub use ostia_frames_proved::verifier::Scheme;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Claim {
    /// The verifier's address, left-padded.
    pub verifier: Word,
    pub key: Word,
    /// The resolved message.
    pub msg: Word,
}

/// The claims of a transaction's proof frames, built once after its signature hash; `claims[..len]` is sorted, for `has`.
pub struct ClaimSet {
    claims: [Claim; MAX_FRAMES],
    len: usize,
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
    set.claims[..set.len].sort_unstable();
    set
}

impl ClaimSet {
    /// `HASCLAIM`: whole-word match against some proof frame. It depends only on the set, not on
    /// order, count or proofs. A verifier word with any of its upper 12 bytes set matches nothing.
    pub fn has(&self, verifier: &Word, key: &Word, msg: &Word) -> bool {
        let asked = Claim {
            verifier: *verifier,
            key: *key,
            msg: *msg,
        };
        self.claims[..self.len].binary_search(&asked).is_ok()
    }
}

/// A protocol verifier: its address, and the scheme of the precompile that checks its claims.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct VerifierRow {
    pub address: Address,
    pub scheme: Scheme,
}

const fn row(address: Address, precompile: u8) -> VerifierRow {
    let sizes = match precompile {
        0x12..=0x14 => ostia_mldsa::sizes(precompile),
        _ => ostia_slhdsa::sizes(precompile),
    };
    let (key_len, sig_len) = match sizes {
        Some(sizes) => sizes,
        None => panic!("a verifier's precompile has sizes"),
    };
    VerifierRow {
        address,
        scheme: Scheme {
            precompile,
            key_len,
            sig_len,
        },
    }
}

/// The protocol verifiers, in strictly increasing order of address. Code, never config: a rule set holds the gas of the rows it has in force.
pub const VERIFIERS: [VerifierRow; 3] = [
    row(MLDSA65_VERIFIER, 0x13),
    row(MLDSA87_VERIFIER, 0x14),
    row(addr16(0x7715), 0x15),
];

const _: () = {
    let mut i = 1;
    while i < VERIFIERS.len() {
        let (a, b) = (VERIFIERS[i - 1].address, VERIFIERS[i].address);
        let mut j = 0;
        while j < a.len() - 1 && a[j] == b[j] {
            j += 1;
        }
        assert!(a[j] < b[j]);
        i += 1;
    }
};

/// The largest input of a precompile's run: key, signature and a 32-byte message, over the rows.
const RUN_INPUT_MAX: usize = {
    let (mut max, mut i) = (0, 0);
    while i < VERIFIERS.len() {
        let n = VERIFIERS[i].scheme.key_len + VERIFIERS[i].scheme.sig_len + 32;
        max = if n > max { n } else { max };
        i += 1;
    }
    max
};

/// The row at `target` and its configured gas, when the rule set in force holds it: `0x7713` and `0x7714` under rule set 1, and `0x7715` under a rule set 2 that lists it.
pub fn protocol_verifier(rules: &Rules, target: &Address) -> Option<(VerifierRow, u64)> {
    for (i, row) in VERIFIERS.iter().enumerate() {
        if row.address == *target {
            return rules.entry.gas[i].map(|g| (*row, g));
        }
    }
    None
}

/// Whether the precompile exists at block time `t`. This, the two functions below and `row` are the one place that maps a precompile's byte to its crate.
#[cfg(feature = "config")]
pub(crate) fn precompile_served(
    p: u8,
    m: Option<&ostia_mldsa::Settings>,
    s: Option<&ostia_slhdsa::Settings>,
    t: u64,
) -> bool {
    match p {
        0x12..=0x14 => ostia_mldsa::serves(p, m, t),
        0x15..=0x17 => ostia_slhdsa::serves(p, s, t),
        _ => false,
    }
}

/// The gas of the precompile for an input of `input_len` bytes; `u64::MAX` for a byte that is no precompile, or for an SLH-DSA one with no settings.
pub(crate) fn precompile_gas(
    p: u8,
    m: &ostia_mldsa::Settings,
    s: Option<&ostia_slhdsa::Settings>,
    input_len: usize,
) -> u64 {
    match p {
        0x12..=0x14 => ostia_mldsa::gas(p, m, input_len),
        0x15..=0x17 => s.map_or(u64::MAX, |s| ostia_slhdsa::gas(p, s, input_len)),
        _ => u64::MAX,
    }
}

/// Whether the precompile, run with no gas limit, answers 1 on `input`.
pub(crate) fn precompile_accepts(
    p: u8,
    m: &ostia_mldsa::Settings,
    s: Option<&ostia_slhdsa::Settings>,
    input: &[u8],
) -> bool {
    match p {
        0x12..=0x14 => {
            matches!(ostia_mldsa::run(p, m, input, u64::MAX), Ok((_, out)) if out[31] == 1)
        }
        0x15..=0x17 => s.is_some_and(
            |s| matches!(ostia_slhdsa::run(p, s, input, u64::MAX), Ok((_, out)) if out[31] == 1),
        ),
        _ => false,
    }
}

/// The engine's side of a claim: its keccak, and the precompile of the rules' settings, called with the input `public key || signature || message`.
struct Env<'r> {
    rules: &'r Rules,
    keccak: Keccak,
}

impl Crypto for Env<'_> {
    fn keccak(&self, d: &[u8]) -> Word {
        (self.keccak)(&[d])
    }

    fn verify(&self, precompile: u8, pk: &[u8], sig: &[u8], msg: &Word) -> bool {
        let n = pk.len() + sig.len();
        let mut input = [0u8; RUN_INPUT_MAX];
        input[..pk.len()].copy_from_slice(pk);
        input[pk.len()..n].copy_from_slice(sig);
        input[n..n + 32].copy_from_slice(msg);
        precompile_accepts(
            precompile,
            &self.rules.mldsa,
            self.rules.slhdsa.as_ref(),
            &input[..n + 32],
        )
    }
}

/// The check on the input `key || msg || proof` against the verifier at `target`: false when it is none of the rules in force, else `verifier::verify_claim` on its scheme and gas.
pub fn verify_claim(
    rules: &Rules,
    target: &Address,
    input: &[u8],
    frame_gas_after_access: u64,
    keccak: Keccak,
) -> bool {
    let Some((row, gas)) = protocol_verifier(rules, target) else {
        return false;
    };
    verifier::verify_claim(
        &Env { rules, keccak },
        row.scheme,
        input,
        frame_gas_after_access,
        gas,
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
    let Some((row, gas)) = protocol_verifier(rules, &tx.resolved_target(i)) else {
        return ProofEval::ContractVerifier;
    };
    let Some(after) = f.exec_limit.checked_sub(WARM_ACCESS_GAS) else {
        return ProofEval::Fails;
    };
    let (key, msg, proof) = resolve_claim(f, sig_hash);
    let env = Env { rules, keccak };
    if f.data.len() < 64 || !verifier::check(&env, row.scheme, &key, &msg, proof, after, gas) {
        return ProofEval::Fails;
    }
    ProofEval::Holds
}
