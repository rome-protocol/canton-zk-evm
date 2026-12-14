// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The pool's rules for a type `0x06` transaction (rule set 1).
//!
//! Every rule that decides validity is `ostia-frames`'s; this module adds the pool's own policy on top of them, in the order of the EIP's acceptance algorithm: the static
//! checks, the recognition of the validation prefix and its declared limits, the checks against the block that read no state and cost O(1), the proof frames' claims (which read
//! no state, so they come before any state is read, and are the dearest step of a transaction that is refused, so they come after every cheap check), and only then the state (the sender's nonce, the payer's balance, the code the prefix needs) and the simulation of the validation prefix.
//!
//! A claim is checked once for a transaction and a rule set, and a later head simulates again only the transactions whose dependencies it changed (see [`Tracking`]).

use super::validator::Verdicts;
use crate::{
    activation::ChainSettings,
    exec::validate::{PrefixReport, SimError, TraceViolation},
    frame_tx::{keccak_parts, FrameTransaction},
};
use std::collections::{HashMap, HashSet};
use alloy_consensus::Transaction;
use alloy_primitives::{Address, B256, U256};
use ostia_frames::{Anchors, FrameTx, Mode, Rules, APPROVE_EXECUTION, APPROVE_PAYMENT, APPROVE_SCOPE_MASK, ATOMIC_BATCH_FLAG, EXPIRY_DATA_LENGTH, EXPIRY_VERIFIER};

/// The most execution gas the validation prefix may declare (EIP-8141's `MAX_VERIFY_GAS`).
pub const MAX_VERIFY_GAS: u64 = 300_000;

/// The structural rule of the validation prefix that a transaction breaks.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum PrefixRule {
    #[error("the validation prefix is none of the four recognized shapes")]
    Unrecognized,
    #[error("the frame that pays must be a VERIFY frame with scope 1")]
    PayFlags,
    #[error("a frame of the validation prefix has the atomic batch flag")]
    AtomicInPrefix,
    #[error("a VERIFY frame follows the validation prefix")]
    VerifyAfterPrefix,
    #[error("the deploy frame must come first after the proof and expiry frames, and there may be only one")]
    DeployNotFirst,
    #[error("the expiry frame must come first after the proof frames")]
    ExpiryNotFirst,
}

/// Why the pool refuses a type `0x06` transaction. The name of the rule is in the text.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
pub enum Refusal {
    #[error("type 0x06 is not active at this block time")]
    NotActive,
    #[error("chain id {have} is not this chain's {want}")]
    ChainId { have: u64, want: u64 },
    #[error("static rule: {0:?}")]
    Static(ostia_frames::Error),
    #[error("the transaction is {size} bytes, over the pool's limit of {limit}")]
    Oversize { size: usize, limit: usize },
    #[error("the transaction's gas {gas} is over the block gas limit {limit}")]
    GasLimit { gas: u64, limit: u64 },
    #[error("the transaction's gas {gas} is over the node's transaction gas limit {limit}")]
    ExceedsTxGasLimit { gas: u64, limit: u64 },
    #[error("validation prefix: {0}")]
    Prefix(PrefixRule),
    #[error("the validation prefix declares {sum} gas, over MAX_VERIFY_GAS ({MAX_VERIFY_GAS})")]
    VerifyGas { sum: u64 },
    #[error("proof frame {index}: its claim does not hold")]
    ClaimFails { index: usize },
    #[error("proof frame {index} names a verifier that is not a protocol verifier")]
    ProofVerifierNotProtocol { index: usize },
    #[error("the expiry frame's deadline {deadline} is below the block time {now}")]
    Expired { deadline: u64, now: u64 },
    #[error("there is no code at the expiry verifier, so no expiry frame can pass")]
    NoExpiryCode,
    #[error("nonce {have}: the sender's next nonce is {want}, and the pool holds one pending transaction for a sender")]
    Nonce { have: u64, want: u64 },
    #[error("the sender has no code, and the transaction has no deploy frame")]
    SenderNoCode,
    #[error("the transaction has a deploy frame, and the sender already has code")]
    SenderHasCode,
    #[error("the payer {0} has no code: a sponsor without code cannot approve")]
    PayerNoCode(Address),
    #[error("max_fee {max_fee} is below the least the block's base fee needs, {required}")]
    MaxFee { max_fee: U256, required: U256 },
    #[error("the payer's balance {balance} does not cover the transaction's {cost}")]
    PayerBalance { balance: U256, cost: U256 },
    #[error("the sender's balance {balance} does not cover the frames' value {cost}")]
    SenderBalance { balance: U256, cost: U256 },
    #[error("the validation prefix does not approve: {0}")]
    PrefixFails(String),
    #[error("validation trace: {0}")]
    Trace(TraceViolation),
    #[error("the paymaster {0} already has a pending transaction: the pool holds one for a paymaster")]
    PayerBusy(Address),
    #[error("the pending transactions of {account} would take {demand} from its balance {balance}")]
    Exposure { account: Address, balance: U256, demand: U256 },
    #[error("the replacement does not raise both max_fee and max_priority_fee_per_gas by at least {bump} percent")]
    ReplacementUnderpriced { bump: u128 },
    #[error("max_priority_fee_per_gas {have} is below the pool's minimum {minimum}")]
    PriorityFeeBelowMinimum { have: U256, minimum: u128 },
    #[error("max_fee {max_fee} is over the node's transaction fee cap {cap}")]
    ExceedsFeeCap { max_fee: U256, cap: u128 },
}

/// The validation prefix of a transaction.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Prefix {
    /// Who pays: the sender, or the target of the paying VERIFY frame.
    pub payer: Address,
    /// The number of frames in the prefix, the proof frames included.
    pub len: usize,
    /// The sum of the execution limits of the prefix.
    pub verify_gas: u64,
    /// The deadline of the expiry frame, when there is one.
    pub expiry: Option<u64>,
    /// The index of the expiry frame and of the deploy frame, when there are such.
    pub expiry_frame: Option<usize>,
    pub deploy_frame: Option<usize>,
}

/// An account as the pool reads it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct AccountView {
    pub nonce: u64,
    pub balance: U256,
    /// Whether the account has code (a delegation indicator counts as code).
    pub has_code: bool,
    pub code_hash: Option<B256>,
}

/// The state the pool reads.
pub trait StateView {
    type Error;
    fn account(&self, address: Address) -> Result<AccountView, Self::Error>;
    /// The value of a storage slot of `address`.
    fn storage(&self, address: Address, slot: U256) -> Result<U256, Self::Error>;
}

/// The head block as far as the pool needs it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Head {
    pub number: u64,
    pub timestamp: u64,
    pub base_fee: u64,
    pub gas_limit: u64,
}

/// What an admission read of the state that a later head can change: the sender's account, the payer's, and the slots of the sender's storage the prefix read, each with the
/// value it had. A head that left all of them as they are leaves the verdict of the simulation as it was.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Deps {
    pub sender: AccountView,
    /// The payer's account (the sender's, when the sender pays).
    pub payer: AccountView,
    pub storage: Vec<(U256, U256)>,
}

impl Deps {
    /// Whether `state` differs from what was read: the sender's nonce, code and balance, the payer's balance and code, and the sender's slots.
    fn changed<S: StateView>(&self, sender: Address, payer: Address, state: &S) -> Result<bool, S::Error> {
        let now = state.account(sender)?;
        if now.nonce != self.sender.nonce || now.code_hash != self.sender.code_hash || now.has_code != self.sender.has_code || now.balance != self.sender.balance {
            return Ok(true);
        }
        if payer != sender {
            let now = state.account(payer)?;
            if now.balance != self.payer.balance || now.code_hash != self.payer.code_hash || now.has_code != self.payer.has_code {
                return Ok(true);
            }
        }
        for (slot, value) in &self.storage {
            if state.storage(sender, *slot)? != *value {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// What the pool takes from a transaction it admits.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Admission {
    pub prefix: Prefix,
    pub anchors: Anchors,
    /// What the check read, to compare with a later head.
    pub deps: Deps,
    /// The rule set (its `rev`) the transaction was checked under, and so the one its claims hold under.
    pub rule_rev: u32,
    /// How many proof frames' claims this check verified (none when the transaction's claims already held under this rule set).
    pub claim_checks: usize,
}

/// A refusal, or an error of the state it was reading.
#[derive(Debug, thiserror::Error)]
pub enum AdmitError<E> {
    #[error(transparent)]
    Refused(#[from] Refusal),
    #[error("reading the state: {0}")]
    State(E),
    #[error("simulating the validation prefix: {0}")]
    Simulation(String),
}

/// A frame transaction the pool holds, as the payer rules read it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pending {
    pub hash: B256,
    pub sender: Address,
    pub nonce: u64,
    pub payer: Address,
    pub max_fee: U256,
    pub max_priority_fee: U256,
    /// The sum of the frames' value, which the sender pays.
    pub value: U256,
}

impl Pending {
    /// The row of a transaction whose payer is `payer`.
    pub fn of(tx: &FrameTransaction, payer: Address) -> Self {
        Self {
            hash: tx.tx_hash(),
            sender: tx.sender(),
            nonce: Transaction::nonce(tx),
            payer,
            max_fee: tx.max_fee(),
            max_priority_fee: tx.max_priority_fee(),
            value: Transaction::value(tx),
        }
    }
}

/// The simulation of a validation prefix (EIP-8141, "Validation Trace Rules"): it accepts a prefix that approves a payer without breaking a trace rule.
///
/// The pool checks the proof frames' claims before it simulates, once for a transaction, so a simulation takes them as holding: it runs the other frames and does not run
/// the verifiers again. It reports the slots of the sender's storage that the prefix read.
pub trait Simulator {
    fn simulate(&self, tx: &FrameTransaction, prefix: &Prefix) -> Result<PrefixReport, SimError>;
}

/// What the pool admits against: the head, the chain's settings, the state, the simulator and the frame transactions the pool holds.
pub struct Env<'a, S, M> {
    pub head: Head,
    pub settings: &'a ChainSettings,
    pub chain_id: u64,
    pub max_size: usize,
    /// The percent by which a replacement must raise both fee fields.
    pub price_bump: u128,
    /// The node's own fee settings, and whether the transaction was sent to this node (as against received from a peer).
    pub policy: FeePolicy,
    pub local: bool,
    pub state: &'a S,
    pub sim: &'a M,
    pub pending: &'a [Pending],
    /// The accounts the head's own block changed, when a sweep knows them (see [`revalidate`]).
    pub changed: Option<&'a HashSet<Address>>,
    /// The verdicts on claims the pool has kept: a claim it holds an answer for is not verified again (see [`Verdicts`]).
    pub verdicts: Option<&'a Verdicts>,
}

/// The pool's own settings (its gas and fee limits), which reth's validator enforces for types 0 to 4 only.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct FeePolicy {
    /// `--txpool.max-tx-gas-limit`, which the pool applies to the transaction's gas reservation.
    pub max_tx_gas_limit: Option<u64>,
    /// `--txpool.minimum-priority-fee`.
    pub minimum_priority_fee: Option<u128>,
    /// `--rpc.txfeecap` in wei (zero or none: no cap); it applies to a transaction sent to this node, as for the stock types.
    pub fee_cap: Option<u128>,
}

/// The node's fee settings for a frame transaction: `max_priority_fee_per_gas` against the minimum, and `max_fee` (the most the transaction may pay) against the cap for a local one.
pub fn check_fee_policy(tx: &FrameTransaction, policy: &FeePolicy, local: bool) -> Result<(), Refusal> {
    if let Some(cap) = policy.fee_cap.filter(|cap| *cap != 0).filter(|_| local) {
        let max_fee = tx.max_fee();
        if max_fee > U256::from(cap) {
            return Err(Refusal::ExceedsFeeCap { max_fee, cap });
        }
    }
    if let Some(minimum) = policy.minimum_priority_fee {
        let have = tx.max_priority_fee();
        if have < U256::from(minimum) {
            return Err(Refusal::PriorityFeeBelowMinimum { have, minimum });
        }
    }
    Ok(())
}

/// `existing * (100 + bump) / 100`, rounded up (reth's own rule for the stock types).
fn bumped(existing: U256, bump: u128) -> U256 {
    (existing.saturating_mul(U256::from(100u128 + bump)) + U256::from(99)) / U256::from(100)
}

/// Whether `replacement` fails to raise both `max_fee` (the total) and `max_priority_fee_per_gas` by at least `bump` percent over `existing` (EIP-8141, "Replacement and
/// Eviction"). The comparison is of the totals, not of reth's per-gas figure.
pub fn replacement_underpriced(existing: (U256, U256), replacement: (U256, U256), bump: u128) -> bool {
    replacement.0 < bumped(existing.0, bump) || replacement.1 < bumped(existing.1, bump)
}

/// The checks that read no state and run no verifier: the activation, the chain id, the static rules, the validation prefix and its declared gas, in that order. Before the
/// first rule set's time (or with no `ostiaFrames`) the type is not a transaction type. Returns the rule set the transaction is checked under.
pub fn check_shape(tx: &FrameTransaction, settings: &ChainSettings, chain_id: u64, timestamp: u64) -> Result<(Rules, Anchors, Prefix), Refusal> {
    let rules = ostia_frames::rules_at(settings.frames.as_ref(), settings.mldsa.map(|m| m.at(timestamp)).as_ref(), settings.slhdsa.as_ref(), timestamp).ok_or(Refusal::NotActive)?;
    let have = Transaction::chain_id(tx).unwrap_or(u64::MAX);
    if have != chain_id {
        return Err(Refusal::ChainId { have, want: chain_id });
    }
    tx.with_fields(|fields| {
        let anchors = ostia_frames::static_checks(fields, &rules).map_err(Refusal::Static)?;
        let prefix = recognize_prefix(fields)?;
        if prefix.verify_gas > MAX_VERIFY_GAS {
            return Err(Refusal::VerifyGas { sum: prefix.verify_gas });
        }
        Ok((rules, anchors, prefix))
    })
}

/// The claims of the proof frames, in order; the first that fails stops the check. Returns how many were verified. Each is an ML-DSA verification, so a transaction that is
/// refused for anything cheaper must not get here.
pub fn check_claims(tx: &FrameTransaction, rules: &Rules) -> Result<usize, Refusal> {
    tx.with_fields(|fields| {
        let sig_hash = tx.sig_hash().0;
        let mut checked = 0;
        for (index, frame) in fields.frames().iter().enumerate() {
            if frame.mode != Mode::Proof {
                continue;
            }
            checked += 1;
            match ostia_frames::eval_proof_frame(rules, fields, index, &sig_hash, keccak_parts) {
                ostia_frames::ProofEval::Holds => {}
                ostia_frames::ProofEval::Fails => return Err(Refusal::ClaimFails { index }),
                // A contract verifier needs a run of its code in a pure context, which the pool does not do: the pool takes only what it can check in full.
                ostia_frames::ProofEval::ContractVerifier => return Err(Refusal::ProofVerifierNotProtocol { index }),
            }
        }
        Ok(checked)
    })
}

/// The validation prefix of a decoded transaction: the proof frames, at most one expiry frame, at most one deploy frame, and then one of the two approving shapes.
/// A rule of the EIP's structure (E:1011-1022) that the shape does not already hold is named in the refusal.
pub fn recognize_prefix(tx: &FrameTx<'_>) -> Result<Prefix, Refusal> {
    let frames = tx.frames();
    let is_expiry = |f: &ostia_frames::Frame<'_>| f.mode == Mode::Verify && f.target == Some(EXPIRY_VERIFIER);
    let mut i = 0;
    while i < frames.len() && frames[i].mode == Mode::Proof {
        i += 1;
    }
    let mut expiry = None;
    let mut expiry_frame = None;
    if frames.get(i).is_some_and(is_expiry) {
        expiry_frame = Some(i);
        let data = frames[i].data;
        expiry = data.get(..EXPIRY_DATA_LENGTH).and_then(|d| <[u8; 8]>::try_from(d).ok()).map(u64::from_be_bytes);
        i += 1;
    }
    if frames[i..].iter().any(is_expiry) {
        return Err(Refusal::Prefix(PrefixRule::ExpiryNotFirst));
    }
    let mut deploy_frame = None;
    if frames.get(i).is_some_and(|f| f.mode == Mode::Default) {
        deploy_frame = Some(i);
        if frames[i].flags & ATOMIC_BATCH_FLAG != 0 {
            return Err(Refusal::Prefix(PrefixRule::AtomicInPrefix));
        }
        i += 1;
        if frames.get(i).is_some_and(|f| f.mode == Mode::Default) {
            return Err(Refusal::Prefix(PrefixRule::DeployNotFirst));
        }
    }
    let Some(approve) = frames.get(i).filter(|f| f.mode == Mode::Verify) else {
        return Err(Refusal::Prefix(PrefixRule::Unrecognized));
    };
    let (payer, len) = match approve.flags & APPROVE_SCOPE_MASK {
        // Approve and pay: the sender's own VERIFY frame (the static rules hold its target to the sender or none).
        scope if scope == APPROVE_EXECUTION | APPROVE_PAYMENT => (tx.sender, i + 1),
        APPROVE_EXECUTION => {
            let Some(pay) = frames.get(i + 1) else {
                return Err(Refusal::Prefix(PrefixRule::Unrecognized));
            };
            if pay.mode != Mode::Verify || pay.flags != APPROVE_PAYMENT {
                return Err(Refusal::Prefix(PrefixRule::PayFlags));
            }
            (pay.target.unwrap_or(tx.sender), i + 2)
        }
        _ => return Err(Refusal::Prefix(PrefixRule::Unrecognized)),
    };
    if frames[..len].iter().any(|f| f.flags & ATOMIC_BATCH_FLAG != 0) {
        return Err(Refusal::Prefix(PrefixRule::AtomicInPrefix));
    }
    if frames[len..].iter().any(|f| f.mode == Mode::Verify) {
        return Err(Refusal::Prefix(PrefixRule::VerifyAfterPrefix));
    }
    let verify_gas = frames[..len].iter().fold(0u64, |sum, f| sum.saturating_add(f.exec_limit));
    Ok(Prefix { payer: Address::from(payer), len, verify_gas, expiry, expiry_frame, deploy_frame })
}

/// What the frame transactions the pool holds (except `skip`) ask of an account's balance: the `max_fee` of those it pays for and the value of those it sends.
fn demand<'a>(pending: impl Iterator<Item = &'a Pending>, account: Address, skip: Option<B256>) -> U256 {
    pending.filter(|p| Some(p.hash) != skip).fold(U256::ZERO, |sum, p| {
        let mut sum = sum;
        if p.payer == account {
            sum = sum.saturating_add(p.max_fee);
        }
        if p.sender == account {
            sum = sum.saturating_add(p.value);
        }
        sum
    })
}

/// What a check of a transaction is for: a new one the pool is asked to take, or one the pool holds that is checked again at a new head.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    New,
    /// A transaction the pool holds. The size, the node's own limits, the price of a replacement and the fee budget are conditions of taking it in, and of the block that
    /// includes it, not of holding it: `max_fee` against the base fee is not checked (reth keeps such a transaction until the base fee falls). `claims_rev` is the rule set
    /// its claims were verified under, when they were.
    Held { claims_rev: Option<u32> },
}

/// The whole of the pool's check, in the order of the EIP's acceptance algorithm: the size, the checks that read no state (the static rules and the prefix, then, because each is
/// cheap and none reads state, the gas limit, the deadline, the fees and a replacement's price), the proof frames' claims, the state (the sender's next nonce, the code the prefix
/// needs, the balances), the simulation of the validation prefix, and the payers' exposure over the transactions the pool already holds.
pub fn admit<S: StateView, M: Simulator>(tx: &FrameTransaction, env: &Env<'_, S, M>) -> Result<Admission, AdmitError<S::Error>> {
    admit_at(tx, env, Stage::New)
}

/// What the checks up to the sender's nonce leave for the rest of the check.
struct Through {
    anchors: Anchors,
    prefix: Prefix,
    rule_rev: u32,
    claim_checks: usize,
    /// The transaction this one replaces.
    skip: Option<B256>,
    sender_account: AccountView,
}

/// The checks that read no state and run no verifier, in order, from the size to a replacement's price, then the proof frames' claims and the sender's nonce.
fn through_nonce<S: StateView, M: Simulator>(tx: &FrameTransaction, env: &Env<'_, S, M>, stage: Stage) -> Result<Through, AdmitError<S::Error>> {
    let Env { head, settings, chain_id, max_size, state, .. } = *env;
    let new = stage == Stage::New;
    let size = tx.as_bytes().len();
    if new && size > max_size {
        return Err(Refusal::Oversize { size, limit: max_size }.into());
    }
    let (rules, anchors, prefix) = check_shape(tx, settings, chain_id, head.timestamp)?;
    // None of these reads state or runs a verifier: a transaction that fails one never costs a verification.
    if anchors.execution_reservation > head.gas_limit {
        return Err(Refusal::GasLimit { gas: anchors.execution_reservation, limit: head.gas_limit }.into());
    }
    if let Some(limit) = env.policy.max_tx_gas_limit.filter(|_| new) {
        if anchors.execution_reservation > limit {
            return Err(Refusal::ExceedsTxGasLimit { gas: anchors.execution_reservation, limit }.into());
        }
    }
    if let Some(deadline) = prefix.expiry.filter(|deadline| *deadline < head.timestamp) {
        return Err(Refusal::Expired { deadline, now: head.timestamp }.into());
    }
    let max_fee = tx.max_fee();
    if new {
        tx.with_fields(|fields| match ostia_frames::fees(fields, &anchors, &ostia_frames::U256::from_u64(head.base_fee)) {
            Ok(_) => Ok(()),
            Err(ostia_frames::Error::InsufficientMaxFee) => Err(Refusal::MaxFee { max_fee, required: U256::from(head.base_fee) * U256::from(anchors.execution_reservation) }),
            Err(other) => Err(Refusal::Static(other)),
        })?;
        check_fee_policy(tx, &env.policy, env.local)?;
    }
    let hash = tx.tx_hash();
    // The pool holds one pending transaction for a sender: one at the same nonce replaces it, if it raises both fee fields.
    let replaced = env.pending.iter().find(|p| p.sender == tx.sender() && p.nonce == Transaction::nonce(tx) && p.hash != hash);
    if let Some(old) = replaced.filter(|_| new) {
        if replacement_underpriced((old.max_fee, old.max_priority_fee), (max_fee, tx.max_priority_fee()), env.price_bump) {
            return Err(Refusal::ReplacementUnderpriced { bump: env.price_bump }.into());
        }
    }
    // The claims read no state, and are the first thing that costs: once for a transaction and a rule set.
    let claim_checks = match stage {
        Stage::Held { claims_rev: Some(rev) } if rev == rules.entry.rev => 0,
        _ => env.verdicts.map_or_else(|| check_claims(tx, &rules), |verdicts| verdicts.check(tx, &rules))?,
    };
    let sender_account = state.account(tx.sender()).map_err(AdmitError::State)?;
    if tx.nonce() != sender_account.nonce {
        return Err(Refusal::Nonce { have: tx.nonce(), want: sender_account.nonce }.into());
    }
    Ok(Through { anchors, prefix, rule_rev: rules.entry.rev, claim_checks, skip: replaced.map(|p| p.hash), sender_account })
}

/// The checks of [`admit`] up to the sender's nonce, on a head and a view of the pool that may be older than the ones the admission will take: a transaction that fails one is
/// refused as [`admit`] refuses it, without waiting for the pool's lock. With no view of the pool, a replacement's price is not checked.
pub fn precheck<S: StateView, M: Simulator>(tx: &FrameTransaction, env: &Env<'_, S, M>) -> Result<(), AdmitError<S::Error>> {
    through_nonce(tx, env, Stage::New)?;
    Ok(())
}

fn admit_at<S: StateView, M: Simulator>(tx: &FrameTransaction, env: &Env<'_, S, M>, stage: Stage) -> Result<Admission, AdmitError<S::Error>> {
    let state = env.state;
    let Through { anchors, prefix, rule_rev, claim_checks, skip, sender_account } = through_nonce(tx, env, stage)?;
    let (sender, hash, max_fee) = (tx.sender(), tx.tx_hash(), tx.max_fee());
    let deploys = prefix.deploy_frame.is_some();
    if !deploys && !sender_account.has_code {
        return Err(Refusal::SenderNoCode.into());
    }
    // The deploy frame creates the sender's code: it cannot where there is code already, and the simulation does not run for a transaction that cannot be valid.
    if deploys && sender_account.has_code {
        return Err(Refusal::SenderHasCode.into());
    }
    if prefix.expiry.is_some() && !state.account(Address::new(EXPIRY_VERIFIER)).map_err(AdmitError::State)?.has_code {
        return Err(Refusal::NoExpiryCode.into());
    }
    let value = Transaction::value(tx);
    let payer_account = if prefix.payer == sender {
        sender_account
    } else {
        let payer_account = state.account(prefix.payer).map_err(AdmitError::State)?;
        if !payer_account.has_code {
            return Err(Refusal::PayerNoCode(prefix.payer).into());
        }
        payer_account
    };
    if prefix.payer == sender {
        let cost = max_fee.saturating_add(value);
        if payer_account.balance < cost {
            return Err(Refusal::PayerBalance { balance: payer_account.balance, cost }.into());
        }
    } else {
        if payer_account.balance < max_fee {
            return Err(Refusal::PayerBalance { balance: payer_account.balance, cost: max_fee }.into());
        }
        if sender_account.balance < value {
            return Err(Refusal::SenderBalance { balance: sender_account.balance, cost: value }.into());
        }
    }
    // The validation prefix runs, on the head's state, and must approve a payer without breaking a trace rule. The claims were checked above.
    let report = match env.sim.simulate(tx, &prefix) {
        Ok(report) => report,
        Err(SimError::Trace(violation)) => return Err(Refusal::Trace(violation).into()),
        Err(SimError::Prefix(text)) => return Err(Refusal::PrefixFails(text).into()),
        Err(SimError::Internal(text)) => return Err(AdmitError::Simulation(text)),
    };
    let mut storage = Vec::with_capacity(report.storage_reads.len());
    for slot in report.storage_reads {
        storage.push((slot, state.storage(sender, slot).map_err(AdmitError::State)?));
    }
    // The payer's exposure: a paymaster (a payer with code that is not the sender) is used by one pending transaction at a time, and the pending transactions of every payer
    // may not ask more of its balance than it holds.
    if prefix.payer != sender && env.pending.iter().any(|p| Some(p.hash) != skip && p.hash != hash && p.payer == prefix.payer && p.sender != prefix.payer) {
        return Err(Refusal::PayerBusy(prefix.payer).into());
    }
    let others = || env.pending.iter().filter(|p| p.hash != hash);
    let mut asks = demand(others(), prefix.payer, skip).saturating_add(max_fee);
    if prefix.payer == sender {
        asks = asks.saturating_add(value);
    }
    if asks > payer_account.balance {
        return Err(Refusal::Exposure { account: prefix.payer, balance: payer_account.balance, demand: asks }.into());
    }
    if prefix.payer != sender {
        let asks = demand(others(), sender, skip).saturating_add(value);
        if asks > sender_account.balance {
            return Err(Refusal::Exposure { account: sender, balance: sender_account.balance, demand: asks }.into());
        }
    }
    Ok(Admission {
        prefix,
        anchors,
        deps: Deps { sender: sender_account, payer: payer_account, storage },
        rule_rev,
        claim_checks,
    })
}

/// What the pool keeps of a transaction it admitted, to decide at a later head whether it must be checked again.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Tracked {
    /// The rule set the transaction was checked under: its claims hold under it.
    pub rule_rev: u32,
    pub payer: Address,
    /// The gas reservation, which a lower block gas limit can put out of reach.
    pub reservation: u64,
    /// The expiry deadline, when there is an expiry frame.
    pub expiry: Option<u64>,
    pub deps: Deps,
    /// The number of the last head at which the transaction was checked or found unchanged.
    pub checked: u64,
    /// Whether a sweep set `checked`, so that what the transaction read is the state of that head. An admission's record leaves it unset: the head it read may not be the one a
    /// sweep applied at that number.
    pub swept: bool,
}

impl Tracked {
    pub fn of(admission: &Admission, head: u64) -> Self {
        Self {
            rule_rev: admission.rule_rev,
            payer: admission.prefix.payer,
            reservation: admission.anchors.execution_reservation,
            expiry: admission.prefix.expiry,
            deps: admission.deps.clone(),
            checked: head,
            swept: false,
        }
    }
}

/// The frame transactions the pool has admitted, with what each read and the rule set it was checked under.
#[derive(Clone, Default, Debug)]
pub struct Tracking {
    entries: HashMap<B256, Tracked>,
}

impl Tracking {
    pub fn insert(&mut self, hash: B256, tracked: Tracked) {
        self.entries.insert(hash, tracked);
    }

    pub fn remove(&mut self, hash: &B256) {
        self.entries.remove(hash);
    }

    pub fn get(&self, hash: &B256) -> Option<&Tracked> {
        self.entries.get(hash)
    }

    /// Forgets every transaction `keep` refuses.
    pub fn retain(&mut self, keep: impl Fn(&B256) -> bool) {
        self.entries.retain(|hash, _| keep(hash));
    }

    /// Records the sweep at `head` as having found the transaction as it was. `read` is whether the head's state was read for it.
    fn touch(&mut self, hash: &B256, head: u64, read: bool) {
        if let Some(tracked) = self.entries.get_mut(hash) {
            tracked.checked = head;
            tracked.swept = read;
        }
    }
}

/// How much of the pool a new head makes the sweep look at.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Sweep {
    /// The head is not the child of the last one that was seen (a reorganization, or blocks that were missed), or there was none: the head's own block does not cover what
    /// changed since the last sweep.
    pub full: bool,
    /// The number of the head of the last sweep. A transaction last checked at an older head was not in that sweep (it was admitted against an older head and entered the pool
    /// after it ran), so it is checked again.
    pub previous: Option<u64>,
}

/// What a sweep found.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Revalidation {
    /// The index of each transaction to remove, with the rule that refuses it.
    pub removed: Vec<(usize, Refusal)>,
    /// How many transactions were checked again in full (the state read, the prefix simulated).
    pub rechecked: usize,
    /// How many proof frames' claims were verified again.
    pub claim_checks: usize,
}

/// Which of `txs` (the frame transactions the pool holds, oldest first) no longer satisfy the pool's rules at the new head (EIP-8141, "Revalidation"). A transaction past its
/// deadline goes without a state read. One that the head did not touch stays, with no simulation: the state it read (see [`Deps`]) is as it was, its rule
/// set is the one in force, and it was seen by the last sweep. Any other is admitted again against the head's state and the ones kept before it, so that when a payer's balance
/// fell, the oldest transactions stay and the later ones that it can no longer cover go; its claims are not verified again under the rule set they were verified under. A gap or a
/// reorganization changes nothing here: what the transactions read is compared with the head's state, whichever head came before. When the head is the child of the last swept
/// one and `env.changed` holds the accounts its block changed, a transaction that the sweep at that parent read (see [`Tracked::swept`]) whose sender and payer are not among them is not even compared.
/// A transaction whose check could not run (the state or the simulation failed) stays. A rise of the base fee removes none: reth holds such a
/// transaction in its base-fee subpool until the fee falls.
pub fn revalidate<S: StateView, M: Simulator>(txs: &[FrameTransaction], tracking: &mut Tracking, sweep: Sweep, env: &Env<'_, S, M>) -> Revalidation {
    let head = env.head;
    let rev = ostia_frames::rules_at(env.settings.frames.as_ref(), env.settings.mldsa.map(|m| m.at(head.timestamp)).as_ref(), env.settings.slhdsa.as_ref(), head.timestamp).map(|rules| rules.entry.rev);
    let mut kept: Vec<Pending> = Vec::new();
    let mut report = Revalidation::default();
    for (index, tx) in txs.iter().enumerate() {
        let hash = tx.tx_hash();
        let tracked = tracking.get(&hash).cloned();
        if let Some(deadline) = tracked.as_ref().and_then(|tracked| tracked.expiry).filter(|deadline| *deadline < head.timestamp) {
            report.removed.push((index, Refusal::Expired { deadline, now: head.timestamp }));
            tracking.remove(&hash);
            continue;
        }
        if let Some(tracked) = tracked.as_ref().filter(|tracked| Some(tracked.rule_rev) == rev && sweep.previous.is_none_or(|previous| tracked.checked >= previous)) {
            if tracked.reservation > head.gas_limit {
                report.removed.push((index, Refusal::GasLimit { gas: tracked.reservation, limit: head.gas_limit }));
                tracking.remove(&hash);
                continue;
            }
            // The block's own changes leave out the sender and the payer, and the last sweep read the state of its head, the parent of this one: nothing to read.
            let outside = !sweep.full
                && tracked.swept
                && sweep.previous == Some(tracked.checked)
                && env.changed.is_some_and(|changed| !changed.contains(&tx.sender()) && !changed.contains(&tracked.payer));
            // Whether the head touched what the check read. A state that cannot be read leaves the transaction as it is, but not as read at this head.
            let changed = if outside { Ok(false) } else { tracked.deps.changed(tx.sender(), tracked.payer, env.state) };
            if !matches!(changed, Ok(true)) {
                kept.push(Pending::of(tx, tracked.payer));
                tracking.touch(&hash, head.number, changed.is_ok());
                continue;
            }
        }
        let round = Env { pending: &kept, ..*env };
        match admit_at(tx, &round, Stage::Held { claims_rev: tracked.as_ref().map(|tracked| tracked.rule_rev) }) {
            Ok(admission) => {
                report.rechecked += 1;
                report.claim_checks += admission.claim_checks;
                kept.push(Pending::of(tx, admission.prefix.payer));
                tracking.insert(hash, Tracked { swept: true, ..Tracked::of(&admission, head.number) });
            }
            Err(AdmitError::Refused(refusal)) => {
                report.removed.push((index, refusal));
                tracking.remove(&hash);
            }
            Err(_) => {
                let payer = tracked.as_ref().map(|tracked| tracked.payer).or_else(|| tx.with_fields(recognize_prefix).ok().map(|prefix| prefix.payer));
                if let Some(payer) = payer {
                    kept.push(Pending::of(tx, payer));
                }
            }
        }
    }
    report
}
