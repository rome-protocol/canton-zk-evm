// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The pool's rules for a type `0x06` transaction: the validation prefix (the four recognized shapes and the structural rules), the gas it may declare, the expiry frame,
//! the proof frames' claims (checked before any state is read), and the state (the sender's next nonce, the payer's balance, the code the prefix needs).

mod common;

use alloy_primitives::{Address, Bytes, U256};
use common::*;
use ostia_frames::Mode;
use ostia_node::{
    node::frame_pool::{
        admit, check_claims, check_fee_policy, check_shape, precheck, recognize_prefix, replacement_underpriced, revalidate, AccountView, AdmitError, Env, FeePolicy, Head, Sweep, Pending, PrefixRule,
        Refusal, Revalidation, Simulator, StateView, Tracked, Tracking, MAX_VERIFY_GAS,
    },
    node::validator::{FrameBook, Verdicts},
    exec::validate::{PrefixReport, SimError},
    ChainSettings, FrameTransaction,
};
use std::{cell::Cell, collections::HashMap};

const DEPLOYER: Address = Address::new([0x55; 20]);
const SPONSOR: Address = Address::new([0x66; 20]);
const NOW: u64 = T + 10;
const NUMBER: u64 = 100;
const MAX_SIZE: usize = 128 * 1024;

fn settings() -> ChainSettings {
    ChainSettings { mldsa: Some(ostia_frames::MlDsaSchedule::single(mldsa_settings())), slhdsa: None, frames: Some(frame_settings()) }
}

fn head() -> Head {
    Head { number: NUMBER, timestamp: NOW, base_fee: BASE_FEE, gas_limit: 30_000_000 }
}

fn parse(raw: Vec<u8>) -> FrameTransaction {
    FrameTransaction::from_envelope_bytes(Bytes::from(raw)).unwrap()
}

/// A transaction of these frames (no proof frame unless given) at nonce 1.
fn plain(frames: Vec<F>) -> FrameTransaction {
    parse(encode(&frames, nz(1)))
}

/// The checks that read no state: the shape, then the proof frames' claims.
fn check_stateless(tx: &FrameTransaction, settings: &ChainSettings, chain_id: u64, timestamp: u64) -> Result<ostia_node::node::frame_pool::Prefix, Refusal> {
    let (rules, _, prefix) = check_shape(tx, settings, chain_id, timestamp)?;
    check_claims(tx, &rules)?;
    Ok(prefix)
}

fn pure(tx: &FrameTransaction) -> Result<ostia_node::node::frame_pool::Prefix, Refusal> {
    check_stateless(tx, &settings(), CHAIN_ID, NOW)
}

fn prefix_rule(tx: &FrameTransaction) -> PrefixRule {
    match pure(tx) {
        Err(Refusal::Prefix(rule)) => rule,
        other => panic!("expected a refusal of the prefix, got {other:?}"),
    }
}

fn self_verify() -> F {
    verify()
}
fn only_verify() -> F {
    f(Mode::Verify, 2, None, 40_000, &[])
}
fn pay(target: Option<Address>) -> F {
    f(Mode::Verify, 1, target, 30_000, &[])
}
fn deploy() -> F {
    f(Mode::Default, 0, Some(DEPLOYER), 100_000, &[0xde])
}
fn expiry(deadline: u64) -> F {
    f(Mode::Verify, 0, Some(Address::new(ostia_frames::EXPIRY_VERIFIER)), 10_000, &deadline.to_be_bytes())
}

// ---- the four recognized prefixes (AR28) ----

#[test]
fn a_self_verify_prefix_is_recognized_and_the_sender_pays() {
    let tx = plain(vec![self_verify(), call(APP, 100_000)]);
    let prefix = pure(&tx).unwrap();
    assert_eq!(prefix.deploy_frame, None);
    assert_eq!(prefix.payer, SENDER);
    assert_eq!(prefix.len, 1);
    assert_eq!(prefix.verify_gas, 40_000);
    assert_eq!(prefix.expiry, None);
}

#[test]
fn a_deploy_then_self_verify_prefix_is_recognized() {
    let tx = plain(vec![deploy(), self_verify(), call(APP, 100_000)]);
    let prefix = pure(&tx).unwrap();
    assert_eq!(prefix.deploy_frame, Some(0));
    assert_eq!((prefix.payer, prefix.len, prefix.verify_gas), (SENDER, 2, 140_000));
}

#[test]
fn an_only_verify_then_pay_prefix_is_paid_by_the_pay_frames_target() {
    let tx = plain(vec![only_verify(), pay(Some(SPONSOR)), call(APP, 100_000)]);
    let prefix = pure(&tx).unwrap();
    assert_eq!(prefix.deploy_frame, None);
    assert_eq!((prefix.payer, prefix.len, prefix.verify_gas), (SPONSOR, 2, 70_000));
    // A pay frame with no target is the sender.
    let tx = plain(vec![only_verify(), pay(None), call(APP, 100_000)]);
    assert_eq!(pure(&tx).unwrap().payer, SENDER);
}

#[test]
fn a_deploy_then_only_verify_then_pay_prefix_is_recognized() {
    let tx = plain(vec![deploy(), only_verify(), pay(Some(SPONSOR)), call(APP, 100_000)]);
    let prefix = pure(&tx).unwrap();
    assert_eq!(prefix.deploy_frame, Some(0));
    assert_eq!((prefix.payer, prefix.len), (SPONSOR, 3));
}

#[test]
fn proof_frames_and_the_expiry_frame_are_skipped_when_the_prefix_is_matched_and_counted_in_its_gas() {
    let key = key65(1);
    let tx = parse(signed(&key, vec![expiry(NOW + 100), self_verify(), call(APP, 100_000)], nz(1)));
    let prefix = pure(&tx).unwrap();
    assert_eq!(prefix.deploy_frame, None);
    assert_eq!(prefix.expiry, Some(NOW + 100));
    assert_eq!(prefix.len, 3, "the proof, the expiry and the VERIFY frame");
    assert_eq!(prefix.verify_gas, key.limit() + 10_000 + 40_000, "proof frames count against MAX_VERIFY_GAS");
}

#[test]
fn a_prefix_of_no_recognized_shape_is_refused() {
    assert_eq!(prefix_rule(&plain(vec![call(APP, 100_000)])), PrefixRule::Unrecognized, "no VERIFY frame");
    assert_eq!(prefix_rule(&plain(vec![f(Mode::Verify, 1, None, 40_000, &[]), call(APP, 100_000)])), PrefixRule::Unrecognized, "a pay frame with nothing to approve execution");
    assert_eq!(prefix_rule(&plain(vec![f(Mode::Verify, 0, None, 40_000, &[]), call(APP, 100_000)])), PrefixRule::Unrecognized, "a VERIFY frame that approves nothing");
}

// ---- the structural rules (AR29) ----

#[test]
fn an_approve_only_frame_needs_a_pay_frame_after_it_and_a_deploy_frame_after_the_prefix_is_an_ordinary_frame() {
    // Scope 2 alone approves execution only: it needs a pay frame after it.
    assert_eq!(prefix_rule(&plain(vec![only_verify()])), PrefixRule::Unrecognized);
    // A frame of mode DEFAULT after the prefix is not part of it.
    assert_eq!(pure(&plain(vec![self_verify(), deploy(), call(APP, 100_000)])).unwrap().len, 1);
}

#[test]
fn the_pay_frame_must_be_a_verify_frame_with_scope_1() {
    assert_eq!(prefix_rule(&plain(vec![only_verify(), f(Mode::Verify, 3, None, 30_000, &[]), call(APP, 100_000)])), PrefixRule::PayFlags);
    assert_eq!(prefix_rule(&plain(vec![only_verify(), f(Mode::Sender, 0, Some(SPONSOR), 30_000, &[]), call(APP, 100_000)])), PrefixRule::PayFlags);
}

#[test]
fn an_atomic_flag_in_the_prefix_is_refused() {
    // The static rules refuse an atomic frame before a VERIFY frame; the prefix has no atomic frame either way.
    let tx = plain(vec![deploy().flags(4), self_verify(), call(APP, 100_000)]);
    assert!(matches!(pure(&tx), Err(Refusal::Static(ostia_frames::Error::AtomicBeforeVerify))), "{:?}", pure(&tx));
}

#[test]
fn a_verify_frame_after_the_prefix_is_refused() {
    assert_eq!(prefix_rule(&plain(vec![self_verify(), f(Mode::Verify, 3, None, 20_000, &[]), call(APP, 100_000)])), PrefixRule::VerifyAfterPrefix);
}

#[test]
fn the_deploy_frame_must_come_first_after_the_proof_and_expiry_frames_and_only_once() {
    assert_eq!(prefix_rule(&plain(vec![deploy(), deploy(), self_verify(), call(APP, 100_000)])), PrefixRule::DeployNotFirst, "two deploy frames");
}

#[test]
fn the_expiry_frame_must_come_first_after_the_proof_frames() {
    assert_eq!(prefix_rule(&plain(vec![self_verify(), expiry(NOW + 5), call(APP, 100_000)])), PrefixRule::ExpiryNotFirst);
    assert_eq!(prefix_rule(&plain(vec![deploy(), expiry(NOW + 5), self_verify(), call(APP, 100_000)])), PrefixRule::ExpiryNotFirst);
}

// ---- the declared gas (AR26, AR27) ----

#[test]
fn the_prefix_may_declare_up_to_max_verify_gas_and_no_more() {
    assert_eq!(MAX_VERIFY_GAS, 300_000);
    let at = plain(vec![f(Mode::Verify, 3, None, 300_000, &[]), call(APP, 100_000)]);
    assert_eq!(pure(&at).unwrap().verify_gas, 300_000);
    let over = plain(vec![f(Mode::Verify, 3, None, 300_001, &[]), call(APP, 100_000)]);
    assert_eq!(pure(&over).unwrap_err(), Refusal::VerifyGas { sum: 300_001 });
}

#[test]
fn the_frames_after_the_prefix_do_not_count_against_it() {
    let tx = plain(vec![self_verify(), call(APP, 5_000_000)]);
    assert_eq!(pure(&tx).unwrap().verify_gas, 40_000);
}

#[test]
fn an_ml_dsa_87_self_paid_send_fits_and_a_sponsored_first_send_over_the_limit_is_refused() {
    let key = key87(1);
    for verify_limit in [40_000u64, 140_000] {
        let tx = parse(signed(&key, vec![f(Mode::Verify, 3, None, verify_limit, &[]), call(APP, 100_000)], nz(1)));
        let sum = key.limit() + verify_limit;
        assert_eq!(pure(&tx).unwrap().verify_gas, sum);
        assert!(sum == 152_700 || sum == 252_700, "{sum}");
    }
    // A sponsored first send: the proof, a deploy, the approve and the pay frames declare 312,600.
    let key = key65(1);
    let tx = parse(signed(&key, vec![f(Mode::Default, 0, Some(DEPLOYER), 106_300, &[1]), f(Mode::Verify, 2, None, 80_000, &[]), f(Mode::Verify, 1, Some(SPONSOR), 60_000, &[]), call(APP, 100_000)], nz(1)));
    assert_eq!(pure(&tx).unwrap_err(), Refusal::VerifyGas { sum: 66_300 + 106_300 + 80_000 + 60_000 });
}

// ---- activation, static rules, chain id (AR35: the order) ----

#[test]
fn before_the_first_rule_set_the_pool_refuses_the_type() {
    let tx = plain(vec![self_verify(), call(APP, 100_000)]);
    assert_eq!(check_stateless(&tx, &settings(), CHAIN_ID, T - 1).unwrap_err(), Refusal::NotActive);
    assert!(check_stateless(&tx, &ChainSettings { mldsa: Some(ostia_frames::MlDsaSchedule::single(mldsa_settings())), slhdsa: None, frames: None }, CHAIN_ID, NOW).is_err(), "no ostiaFrames: not a transaction type");
    assert_eq!(check_stateless(&tx, &ChainSettings { mldsa: Some(ostia_frames::MlDsaSchedule::single(mldsa_settings())), slhdsa: None, frames: None }, CHAIN_ID, NOW).unwrap_err(), Refusal::NotActive);
    assert!(check_stateless(&tx, &settings(), CHAIN_ID, T).is_ok());
}

#[test]
fn the_static_rules_come_before_the_prefix_and_the_chain_id_is_this_chains() {
    // A proof frame that is not leading is a static error even though the prefix would be fine.
    let late_proof = plain(vec![self_verify(), f(Mode::Proof, 0, Some(Address::new(ostia_frames::MLDSA65_VERIFIER)), 66_300, &[1; 64]), call(APP, 100_000)]);
    assert_eq!(pure(&late_proof).unwrap_err(), Refusal::Static(ostia_frames::Error::ProofNotLeading));
    let tx = plain(vec![self_verify(), call(APP, 100_000)]);
    assert_eq!(check_stateless(&tx, &settings(), CHAIN_ID + 1, NOW).unwrap_err(), Refusal::ChainId { have: CHAIN_ID, want: CHAIN_ID + 1 });
}

// ---- the proof frames' claims (AR35) ----

#[test]
fn a_valid_claim_passes_and_a_forged_one_is_refused_at_its_frame() {
    let key = key65(1);
    let good = parse(signed(&key, vec![self_verify(), call(APP, 100_000)], nz(1)));
    assert!(pure(&good).is_ok());
    let forged = parse(signed_with(&key, vec![self_verify(), call(APP, 100_000)], nz(1), |_, mut sig| {
        sig[10] ^= 1;
        sig
    }));
    assert_eq!(pure(&forged).unwrap_err(), Refusal::ClaimFails { index: 0 });
}

#[test]
fn the_first_claim_that_fails_stops_the_check() {
    let key = key65(1);
    // Two proof frames: the second is the forged one. (The same key signs the same signature hash twice.)
    let pk = key.pk();
    let sig_len = key.sign(&[0; 32]).len();
    let build = |proof1: &[u8], proof2: &[u8]| {
        let mut d1 = key.key_hash().to_vec();
        d1.extend_from_slice(&[0; 32]);
        d1.extend_from_slice(proof1);
        let mut d2 = key.key_hash().to_vec();
        d2.extend_from_slice(&[0; 32]);
        d2.extend_from_slice(proof2);
        let frames = vec![
            f(Mode::Proof, 0, Some(key.verifier()), key.limit(), &d1),
            f(Mode::Proof, 0, Some(key.verifier()), key.limit(), &d2),
            self_verify(),
            call(APP, 100_000),
        ];
        encode(&frames, nz(1))
    };
    let placeholder = vec![0u8; pk.len() + sig_len];
    let sig_hash = parse(build(&placeholder, &placeholder)).sig_hash();
    let mut good = pk.clone();
    good.extend_from_slice(&key.sign(sig_hash.as_slice()));
    let tx = parse(build(&good, &good));
    assert!(pure(&tx).is_ok(), "both claims hold");
    let tx = parse(build(&good, &placeholder));
    assert_eq!(pure(&tx).unwrap_err(), Refusal::ClaimFails { index: 1 });
    let tx = parse(build(&placeholder, &placeholder));
    assert_eq!(pure(&tx).unwrap_err(), Refusal::ClaimFails { index: 0 }, "the first failing claim is the one named");
}

#[test]
fn a_proof_frame_to_a_verifier_that_is_not_a_protocol_verifier_is_refused() {
    let mut data = vec![7u8; 32];
    data.extend_from_slice(&[0u8; 32]);
    let tx = parse(encode(&[f(Mode::Proof, 0, Some(Address::new([0x77; 20])), 66_300, &data), self_verify(), call(APP, 100_000)], nz(1)));
    assert_eq!(pure(&tx).unwrap_err(), Refusal::ProofVerifierNotProtocol { index: 0 });
}

// ---- the state ----

#[derive(Default)]
struct World {
    accounts: HashMap<Address, AccountView>,
    slots: HashMap<(Address, U256), U256>,
    reads: Cell<usize>,
    fail: bool,
}

impl StateView for World {
    type Error = &'static str;
    fn account(&self, address: Address) -> Result<AccountView, Self::Error> {
        self.reads.set(self.reads.get() + 1);
        if self.fail {
            return Err("the database is gone");
        }
        Ok(self.accounts.get(&address).copied().unwrap_or_default())
    }
    fn storage(&self, address: Address, slot: U256) -> Result<U256, Self::Error> {
        self.reads.set(self.reads.get() + 1);
        if self.fail {
            return Err("the database is gone");
        }
        Ok(self.slots.get(&(address, slot)).copied().unwrap_or_default())
    }
}

fn contract(nonce: u64, balance: u128) -> AccountView {
    AccountView { nonce, balance: U256::from(balance), has_code: true, code_hash: Some(alloy_primitives::B256::repeat_byte(9)) }
}

fn world() -> World {
    let mut w = World::default();
    w.accounts.insert(SENDER, contract(nz(1), 10u128.pow(18)));
    w
}

/// A simulator that gives the answer it holds and counts its runs.
struct Sim {
    answer: Result<PrefixReport, SimError>,
    runs: Cell<usize>,
}

impl Sim {
    fn approves() -> Self {
        Self { answer: Ok(PrefixReport::default()), runs: Cell::new(0) }
    }
    /// A simulation that approves and reports that the prefix read these slots of the sender's storage.
    fn reading(slots: &[u64]) -> Self {
        Self { answer: Ok(PrefixReport { storage_reads: slots.iter().map(|s| U256::from(*s)).collect() }), runs: Cell::new(0) }
    }
    fn refuses(error: SimError) -> Self {
        Self { answer: Err(error), runs: Cell::new(0) }
    }
}

impl Simulator for Sim {
    fn simulate(&self, _tx: &FrameTransaction, _prefix: &ostia_node::node::frame_pool::Prefix) -> Result<PrefixReport, SimError> {
        self.runs.set(self.runs.get() + 1);
        self.answer.clone()
    }
}

fn env<'a>(w: &'a World, sim: &'a Sim, pending: &'a [Pending]) -> Env<'a, World, Sim> {
    // The settings live as long as the program: a leaked copy keeps the helper's signature small.
    let settings: &'static ChainSettings = Box::leak(Box::new(settings()));
    Env { head: head(), settings, chain_id: CHAIN_ID, max_size: MAX_SIZE, price_bump: 10, policy: FeePolicy::default(), local: true, state: w, sim, pending, changed: None, verdicts: None }
}

fn admit_in(tx: &FrameTransaction, w: &World) -> Result<ostia_node::node::frame_pool::Admission, AdmitError<&'static str>> {
    admit(tx, &env(w, &Sim::approves(), &[]))
}

fn admit_with(tx: &FrameTransaction, w: &World, pending: &[Pending]) -> Result<ostia_node::node::frame_pool::Admission, AdmitError<&'static str>> {
    admit(tx, &env(w, &Sim::approves(), pending))
}

fn refused(r: Result<ostia_node::node::frame_pool::Admission, AdmitError<&'static str>>) -> Refusal {
    match r {
        Err(AdmitError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_transaction_that_passes_everything_is_admitted_with_what_the_pool_keeps() {
    let tx = plain(vec![self_verify(), call(APP, 100_000)]);
    let w = world();
    let admission = admit_in(&tx, &w).expect("admitted");
    assert_eq!(admission.prefix.payer, SENDER);
    assert_eq!(admission.deps.sender.nonce, 1);
    assert_eq!(admission.deps.sender.code_hash, Some(alloy_primitives::B256::repeat_byte(9)));
    assert_eq!(admission.deps.payer.balance, U256::from(10u128.pow(18)));
    assert_eq!(admission.deps.sender.balance, U256::from(10u128.pow(18)));
    assert_eq!(admission.anchors.execution_reservation, tx.anchors(&ostia_frames::rules_at(settings().frames.as_ref(), settings().mldsa.map(|m| m.at(NOW)).as_ref(), None, NOW).unwrap()).unwrap().execution_reservation);
}

#[test]
fn the_claims_are_checked_before_any_state_is_read() {
    let key = key65(1);
    let forged = parse(signed_with(&key, vec![self_verify(), call(APP, 100_000)], nz(1), |_, mut sig| {
        sig[3] ^= 1;
        sig
    }));
    let w = World { fail: true, ..world() };
    assert_eq!(refused(admit_in(&forged, &w)), Refusal::ClaimFails { index: 0 });
    assert_eq!(w.reads.get(), 0, "the state was not read");
    // And a valid transaction does read it: the database error is the answer.
    let good = parse(signed(&key, vec![self_verify(), call(APP, 100_000)], nz(1)));
    assert!(matches!(admit_in(&good, &w), Err(AdmitError::State("the database is gone"))));
}

#[test]
fn the_pool_holds_one_pending_transaction_for_a_sender_at_the_senders_next_nonce() {
    let w = world(); // the sender's nonce is 1
    let tx = |nonce| parse(encode(&[self_verify(), call(APP, 100_000)], nonce));
    assert!(admit_in(&tx(nz(1)), &w).is_ok());
    assert_eq!(refused(admit_in(&tx(nz(2)), &w)), Refusal::Nonce { have: 2, want: 1 }, "a second pending transaction would carry the next nonce");
    assert_eq!(refused(admit_in(&tx(nz(0)), &w)), Refusal::Nonce { have: 0, want: 1 }, "a nonce already used");
}

#[test]
fn a_sender_without_code_needs_a_deploy_frame() {
    let mut w = world();
    w.accounts.insert(SENDER, AccountView { nonce: 1, balance: U256::from(10u128.pow(18)), has_code: false, code_hash: None });
    assert_eq!(refused(admit_in(&plain(vec![self_verify(), call(APP, 100_000)]), &w)), Refusal::SenderNoCode);
    assert!(admit_in(&plain(vec![deploy(), self_verify(), call(APP, 100_000)]), &w).is_ok(), "the deploy frame installs the code");
}

#[test]
fn a_sponsor_without_code_is_refused_and_a_sponsor_with_code_is_the_payer() {
    let tx = plain(vec![only_verify(), pay(Some(SPONSOR)), call(APP, 100_000)]);
    let mut w = world();
    assert_eq!(refused(admit_in(&tx, &w)), Refusal::PayerNoCode(SPONSOR));
    w.accounts.insert(SPONSOR, contract(nz(1), 10u128.pow(18)));
    let admission = admit_in(&tx, &w).expect("a sponsor with code");
    assert_eq!(admission.prefix.payer, SPONSOR);
    assert_eq!(admission.deps.payer.balance, U256::from(10u128.pow(18)));
    assert_eq!(admission.deps.sender.balance, U256::from(10u128.pow(18)), "the sender's own balance is kept too: the pool compares a sender's balance with the sender's cost");
}

#[test]
fn the_payers_balance_must_cover_max_fee_and_the_senders_the_value_when_they_differ() {
    let max_fee = 100_000_000_000u64;
    let mut w = world();
    w.accounts.insert(SENDER, contract(nz(1), 1_000)); // far below max_fee
    let tx = plain(vec![self_verify(), call(APP, 100_000)]);
    assert_eq!(refused(admit_in(&tx, &w)), Refusal::PayerBalance { balance: U256::from(1_000), cost: U256::from(max_fee) });
    // The sender pays its own frames' value too.
    let mut w = world();
    w.accounts.insert(SENDER, contract(nz(1), u128::from(max_fee) + 4_999));
    let with_value = plain(vec![self_verify(), call(APP, 100_000).value(5_000)]);
    assert_eq!(refused(admit_in(&with_value, &w)), Refusal::PayerBalance { balance: U256::from(u128::from(max_fee) + 4_999), cost: U256::from(max_fee + 5_000) });
    // A sponsor pays max_fee, the sender its value.
    let sponsored = plain(vec![only_verify(), pay(Some(SPONSOR)), call(APP, 100_000).value(5_000)]);
    let mut w = World::default();
    w.accounts.insert(SENDER, contract(nz(1), 4_999));
    w.accounts.insert(SPONSOR, contract(nz(1), u128::from(max_fee)));
    assert_eq!(refused(admit_in(&sponsored, &w)), Refusal::SenderBalance { balance: U256::from(4_999), cost: U256::from(5_000) });
    w.accounts.insert(SENDER, contract(nz(1), 5_000));
    assert!(admit_in(&sponsored, &w).is_ok());
}

#[test]
fn max_fee_must_cover_the_base_fee_for_the_whole_reservation() {
    let w = world();
    let tx = parse(encode_with_fee(&[self_verify(), call(APP, 100_000)], nz(1), 1_000));
    assert!(matches!(refused(admit_in(&tx, &w)), Refusal::MaxFee { .. }));
}

#[test]
fn the_reservation_must_fit_the_block_gas_limit_and_the_transaction_the_pool_size_limit() {
    let w = world();
    let tx = plain(vec![self_verify(), call(APP, 100_000)]);
    let small = Head { gas_limit: 100_000, ..head() };
    let sim = Sim::approves();
    let small_env = Env { head: small, ..env(&w, &sim, &[]) };
    assert!(matches!(refused(admit(&tx, &small_env)), Refusal::GasLimit { limit: 100_000, .. }));
    let tiny_env = Env { max_size: 10, ..env(&w, &sim, &[]) };
    assert!(matches!(refused(admit(&tx, &tiny_env)), Refusal::Oversize { limit: 10, .. }));
}

#[test]
fn an_expiry_frame_needs_code_at_the_expiry_verifier_and_a_deadline_not_passed() {
    let tx = |deadline| plain(vec![expiry(deadline), self_verify(), call(APP, 100_000)]);
    let mut w = world();
    assert_eq!(refused(admit_in(&tx(NOW + 100), &w)), Refusal::NoExpiryCode);
    w.accounts.insert(Address::new(ostia_frames::EXPIRY_VERIFIER), contract(nz(1), 0));
    assert!(admit_in(&tx(NOW + 100), &w).is_ok());
    assert!(admit_in(&tx(NOW), &w).is_ok(), "a deadline at the block time has not passed");
    assert_eq!(refused(admit_in(&tx(NOW - 1), &w)), Refusal::Expired { deadline: NOW - 1, now: NOW });
}

#[test]
fn recognize_prefix_reads_the_decoded_transaction() {
    let tx = plain(vec![self_verify(), call(APP, 100_000)]);
    let prefix = tx.with_fields(|fields| recognize_prefix(fields)).unwrap();
    assert_eq!(prefix.deploy_frame, None);
    assert_eq!((prefix.payer, prefix.len), (SENDER, 1));
}

// ---- the simulation of the validation prefix (AR32, AR35) ----

#[test]
fn the_prefix_is_simulated_after_the_state_checks_and_a_refusal_of_it_is_the_pools() {
    let tx = plain(vec![self_verify(), call(APP, 100_000)]);
    let w = world();
    let sim = Sim::refuses(SimError::Prefix("VerifyFailed".into()));
    assert_eq!(refused(admit(&tx, &env(&w, &sim, &[]))), Refusal::PrefixFails("VerifyFailed".into()));
    assert_eq!(sim.runs.get(), 1);
    // A transaction the cheaper checks refuse never reaches the simulation.
    let mut poor = world();
    poor.accounts.insert(SENDER, contract(nz(1), 1_000));
    let sim = Sim::approves();
    assert!(matches!(refused(admit(&tx, &env(&poor, &sim, &[]))), Refusal::PayerBalance { .. }));
    assert_eq!(sim.runs.get(), 0);
    // A simulation that could not run is an error of the pool, not a refusal of the transaction.
    let sim = Sim { answer: Err(SimError::Internal("no state".into())), runs: Cell::new(0) };
    assert!(matches!(admit(&tx, &env(&w, &sim, &[])), Err(AdmitError::Simulation(text)) if text == "no state"));
}

#[test]
fn the_claims_come_before_the_simulation() {
    let key = key65(1);
    let forged = parse(signed_with(&key, vec![self_verify(), call(APP, 100_000)], nz(1), |_, mut sig| {
        sig[3] ^= 1;
        sig
    }));
    let w = world();
    let sim = Sim::approves();
    assert_eq!(refused(admit(&forged, &env(&w, &sim, &[]))), Refusal::ClaimFails { index: 0 });
    assert_eq!(sim.runs.get(), 0, "ar35-order-claims-before-state: nothing ran");
}

// ---- the payer's exposure (AR34, AR36) ----

fn pending_of(tx: &FrameTransaction, payer: Address) -> Pending {
    Pending::of(tx, payer)
}

/// A pending transaction of another sender that SPONSOR pays for.
fn sponsored_by_sponsor(sender: Address, max_fee: u64) -> Pending {
    let raw = encode_from(sender, &[only_verify(), pay(Some(SPONSOR)), call(APP, 100_000)], nz(1), max_fee);
    pending_of(&parse(raw), SPONSOR)
}

fn sponsored_tx() -> FrameTransaction {
    plain(vec![only_verify(), pay(Some(SPONSOR)), call(APP, 100_000)])
}

#[test]
fn ar34_a_second_pending_transaction_for_a_paymaster_is_refused() {
    let mut w = world();
    w.accounts.insert(SPONSOR, contract(nz(1), 10u128.pow(18)));
    let other = Address::new([0x88; 20]);
    let held = [sponsored_by_sponsor(other, 100_000_000_000)];
    assert_eq!(refused(admit_with(&sponsored_tx(), &w, &held)), Refusal::PayerBusy(SPONSOR));
    // The sponsor's own transaction, paid by itself, is not a use of it as a paymaster.
    let own = encode_from(SPONSOR, &[self_verify(), call(APP, 100_000)], nz(1), 100_000_000_000);
    let held = [pending_of(&parse(own), SPONSOR)];
    assert!(admit_with(&sponsored_tx(), &w, &held).is_ok());
}

#[test]
fn ar34_a_replacement_for_the_pending_transaction_of_a_paymaster_is_not_a_second_one() {
    let mut w = world();
    w.accounts.insert(SPONSOR, contract(nz(1), 10u128.pow(18)));
    // The same sender and nonce, the same paymaster: the new transaction takes the old one's place, at a price 10 percent higher in both fields.
    let old = pending_of(&parse(encode_priced(SENDER, &[only_verify(), pay(Some(SPONSOR)), call(APP, 100_000)], nz(1), 100_000_000_000, 10)), SPONSOR);
    let new = parse(encode_priced(SENDER, &[only_verify(), pay(Some(SPONSOR)), call(APP, 100_000)], nz(1), 110_000_000_000, 11));
    let admission = admit_with(&new, &w, &[old]).expect("a replacement");
    assert_eq!(admission.prefix.payer, SPONSOR);
}

#[test]
fn ar36_the_pending_transactions_of_a_payer_may_not_ask_more_than_its_balance() {
    // A pays for B's transaction and sends its own: the two max_fees together must fit its balance.
    let a = Address::new([0x99; 20]);
    let b = Address::new([0x98; 20]);
    let fee = 100_000_000_000u64;
    let b_tx = parse(encode_from(b, &[only_verify(), pay(Some(a)), call(APP, 100_000)], nz(1), fee));
    let held = [pending_of(&b_tx, a)];
    let a_own = parse(encode_from(a, &[self_verify(), call(APP, 100_000)], nz(1), fee));
    let mut w = World::default();
    w.accounts.insert(a, contract(nz(1), u128::from(fee) * 3 / 2));
    assert_eq!(
        refused(admit_with(&a_own, &w, &held)),
        Refusal::Exposure { account: a, balance: U256::from(u128::from(fee) * 3 / 2), demand: U256::from(2 * fee) }
    );
    w.accounts.insert(a, contract(nz(1), u128::from(fee) * 2));
    assert!(admit_with(&a_own, &w, &held).is_ok(), "exactly the sum is covered");
}

#[test]
fn ar36_the_senders_value_counts_against_its_balance_with_what_it_pays_for_others() {
    let a = Address::new([0x99; 20]);
    let b = Address::new([0x98; 20]);
    let fee = 100_000_000_000u64;
    // B's transaction is paid by A; B has value to send.
    let b_tx = parse(encode_from(b, &[only_verify(), pay(Some(a)), call(APP, 100_000).value(7_000)], nz(1), fee));
    let mut w = World::default();
    w.accounts.insert(a, contract(nz(1), 10u128.pow(18)));
    w.accounts.insert(b, contract(nz(1), 6_999));
    assert_eq!(refused(admit_with(&b_tx, &w, &[])), Refusal::SenderBalance { balance: U256::from(6_999), cost: U256::from(7_000) });
    w.accounts.insert(b, contract(nz(1), 7_000));
    assert!(admit_with(&b_tx, &w, &[]).is_ok());
    let c = Address::new([0x97; 20]);
    let paid_by_b = parse(encode_from(c, &[only_verify(), pay(Some(b)), call(APP, 100_000)], nz(1), 3_000));
    let held = [pending_of(&paid_by_b, b)];
    // B's own value (7,000) and the 3,000 it covers for C do not fit 7,000.
    assert_eq!(refused(admit_with(&b_tx, &w, &held)), Refusal::Exposure { account: b, balance: U256::from(7_000), demand: U256::from(10_000) });
}

#[test]
fn ar36_a_replacement_may_name_another_payer() {
    let other_sponsor = Address::new([0x67; 20]);
    let mut w = world();
    w.accounts.insert(SPONSOR, contract(nz(1), 10u128.pow(18)));
    w.accounts.insert(other_sponsor, contract(nz(1), 10u128.pow(18)));
    let old = pending_of(&parse(encode_priced(SENDER, &[only_verify(), pay(Some(SPONSOR)), call(APP, 100_000)], nz(1), 100_000_000_000, 10)), SPONSOR);
    let new = parse(encode_priced(SENDER, &[only_verify(), pay(Some(other_sponsor)), call(APP, 100_000)], nz(1), 110_000_000_000, 11));
    let admission = admit_with(&new, &w, &[old]).expect("the replacement is paid by another sponsor");
    assert_eq!(admission.prefix.payer, other_sponsor);
}

// ---- replacement (D9, AR36) ----

fn old_pending() -> Pending {
    pending_of(&parse(encode_priced(SENDER, &[self_verify(), call(APP, 100_000)], nz(1), 100_000_000_000, 10)), SENDER)
}

#[test]
fn ar36_replace_10_percent_is_taken_and_9_percent_is_refused() {
    let w = world();
    let tx = |max_fee, priority| parse(encode_priced(SENDER, &[self_verify(), call(APP, 100_000)], nz(1), max_fee, priority));
    let old = [old_pending()];
    assert!(admit_with(&tx(110_000_000_000, 11), &w, &old).is_ok(), "10 percent higher in both fields");
    assert_eq!(refused(admit_with(&tx(109_000_000_000, 11), &w, &old)), Refusal::ReplacementUnderpriced { bump: 10 }, "9 percent on max_fee");
    assert_eq!(refused(admit_with(&tx(110_000_000_000, 10), &w, &old)), Refusal::ReplacementUnderpriced { bump: 10 }, "the priority fee not raised");
    // The same price with other frames (a transaction identical to the pending one is the pending one, not a replacement).
    let same_price = parse(encode_priced(SENDER, &[self_verify(), call(APP, 100_001)], nz(1), 100_000_000_000, 10));
    assert_eq!(refused(admit_with(&same_price, &w, &old)), Refusal::ReplacementUnderpriced { bump: 10 }, "the same price");
}

#[test]
fn a_replacement_with_a_lower_max_fee_and_a_smaller_reservation_is_refused() {
    // reth's own figure is max_fee over the reservation: a smaller reservation makes a lower total look dearer per gas. The totals are compared.
    let w = world();
    let smaller = parse(encode_priced(SENDER, &[self_verify(), call(APP, 10_000)], nz(1), 100_000_000_000 - 1, 11));
    let old = [old_pending()];
    let per_gas = |tx: &FrameTransaction| alloy_consensus::Transaction::max_fee_per_gas(tx);
    assert!(per_gas(&smaller) > per_gas(&parse(encode_priced(SENDER, &[self_verify(), call(APP, 100_000)], nz(1), 100_000_000_000, 10))), "per gas it is dearer");
    assert_eq!(refused(admit_with(&smaller, &w, &old)), Refusal::ReplacementUnderpriced { bump: 10 });
}

#[test]
fn the_replacement_price_rule_is_on_the_totals() {
    let u = |v: u64| U256::from(v);
    assert!(!replacement_underpriced((u(100), u(10)), (u(110), u(11)), 10));
    assert!(replacement_underpriced((u(100), u(10)), (u(109), u(11)), 10));
    assert!(replacement_underpriced((u(100), u(10)), (u(110), u(10)), 10));
    assert!(!replacement_underpriced((u(101), u(10)), (u(112), u(11)), 10), "rounded up: 101 * 1.1 = 111.1, so 112 is needed");
    assert!(replacement_underpriced((u(101), u(10)), (u(111), u(11)), 10));
    assert!(!replacement_underpriced((u(100), u(10)), (u(125), u(13)), 25), "the pool's configured bump");
}

// ---- the node's own fee settings ----

#[test]
fn the_minimum_priority_fee_and_the_fee_cap_apply_to_a_frame_transaction() {
    let tx = |max_fee, priority| parse(encode_priced(SENDER, &[self_verify(), call(APP, 100_000)], nz(1), max_fee, priority));
    let policy = FeePolicy { minimum_priority_fee: Some(10), fee_cap: Some(200_000_000_000), ..FeePolicy::default() };
    assert!(check_fee_policy(&tx(100_000_000_000, 10), &policy, true).is_ok(), "at the minimum, under the cap");
    assert_eq!(check_fee_policy(&tx(100_000_000_000, 9), &policy, true), Err(Refusal::PriorityFeeBelowMinimum { have: U256::from(9), minimum: 10 }));
    assert_eq!(check_fee_policy(&tx(200_000_000_001, 10), &policy, true), Err(Refusal::ExceedsFeeCap { max_fee: U256::from(200_000_000_001u64), cap: 200_000_000_000 }));
    // As reth applies it to the stock types, the cap is on what is sent to this node; the minimum is on every transaction.
    assert!(check_fee_policy(&tx(200_000_000_001, 10), &policy, false).is_ok());
    assert_eq!(check_fee_policy(&tx(100_000_000_000, 9), &policy, false), Err(Refusal::PriorityFeeBelowMinimum { have: U256::from(9), minimum: 10 }));
    // No setting, and a cap of zero, are no limit.
    assert!(check_fee_policy(&tx(u64::MAX, 0), &FeePolicy::default(), true).is_ok());
    assert!(check_fee_policy(&tx(u64::MAX, 0), &FeePolicy { minimum_priority_fee: None, fee_cap: Some(0), ..FeePolicy::default() }, true).is_ok());
}

#[test]
fn admit_applies_the_fee_policy_before_it_reads_any_state() {
    let w = World { fail: true, ..world() };
    let sim = Sim::approves();
    let policy = FeePolicy { minimum_priority_fee: Some(1_000), ..FeePolicy::default() };
    let tx = plain(vec![self_verify(), call(APP, 100_000)]);
    let e = Env { policy, ..env(&w, &sim, &[]) };
    assert!(matches!(refused(admit(&tx, &e)), Refusal::PriorityFeeBelowMinimum { .. }));
    assert_eq!(w.reads.get(), 0);
}

// ---- revalidation at a new head (AR37, AR30) ----

fn revalidated(txs: &[FrameTransaction], w: &World) -> Vec<(usize, Refusal)> {
    revalidate(txs, &mut Tracking::default(), Sweep::default(), &env(w, &Sim::approves(), &[])).removed
}

#[test]
fn ar37_a_transaction_that_was_included_is_removed() {
    let tx = plain(vec![self_verify(), call(APP, 100_000)]);
    let mut w = world();
    assert!(revalidated(std::slice::from_ref(&tx), &w).is_empty());
    // The sender's nonce moved on: the transaction is in a block.
    w.accounts.insert(SENDER, contract(nz(2), 10u128.pow(18)));
    assert_eq!(revalidated(&[tx], &w), vec![(0, Refusal::Nonce { have: 1, want: 2 })]);
}

#[test]
fn ar37_revalidate_on_payer_balance_change() {
    let tx = sponsored_tx();
    let mut w = world();
    w.accounts.insert(SPONSOR, contract(nz(1), 10u128.pow(18)));
    assert!(revalidated(std::slice::from_ref(&tx), &w).is_empty());
    // The payer's balance fell below max_fee.
    w.accounts.insert(SPONSOR, contract(nz(1), 1_000));
    assert!(matches!(revalidated(std::slice::from_ref(&tx), &w).as_slice(), [(0, Refusal::PayerBalance { .. })]));
    // The payer's code is gone.
    w.accounts.insert(SPONSOR, AccountView { nonce: 1, balance: U256::from(10u128.pow(18)), has_code: false, code_hash: None });
    assert_eq!(revalidated(&[tx], &w), vec![(0, Refusal::PayerNoCode(SPONSOR))]);
}

#[test]
fn ar37_when_a_payer_can_no_longer_cover_all_the_oldest_stay() {
    let a = Address::new([0x99; 20]);
    let b = Address::new([0x98; 20]);
    let fee = 100_000_000_000u64;
    // The oldest is B's, paid by A; then A's own. A's balance covers one of them.
    let b_tx = parse(encode_from(b, &[only_verify(), pay(Some(a)), call(APP, 100_000)], nz(1), fee));
    let a_tx = parse(encode_from(a, &[self_verify(), call(APP, 100_000)], nz(1), fee));
    let mut w = World::default();
    w.accounts.insert(a, contract(nz(1), u128::from(fee) * 3 / 2));
    w.accounts.insert(b, contract(nz(1), 0));
    let removed = revalidated(&[b_tx, a_tx], &w);
    assert!(matches!(removed.as_slice(), [(1, Refusal::Exposure { .. })]), "{removed:?}");
}

#[test]
fn ar30_a_transaction_whose_deadline_has_passed_is_dropped() {
    let tx = plain(vec![expiry(NOW + 5), self_verify(), call(APP, 100_000)]);
    let mut w = world();
    w.accounts.insert(Address::new(ostia_frames::EXPIRY_VERIFIER), contract(nz(1), 0));
    let sim = Sim::approves();
    assert!(revalidate(std::slice::from_ref(&tx), &mut Tracking::default(), Sweep::default(), &env(&w, &sim, &[])).removed.is_empty());
    let later = Env { head: Head { timestamp: NOW + 6, ..head() }, ..env(&w, &sim, &[]) };
    assert_eq!(revalidate(&[tx], &mut Tracking::default(), Sweep::default(), &later).removed, vec![(0, Refusal::Expired { deadline: NOW + 5, now: NOW + 6 })]);
}

#[test]
fn a_check_that_could_not_run_keeps_the_transaction() {
    let tx = plain(vec![self_verify(), call(APP, 100_000)]);
    let w = World { fail: true, ..world() };
    assert!(revalidated(&[tx], &w).is_empty());
}

// ---- the cheap checks come before the claims (B6, R23) ----

/// A transaction whose proof frame holds a forged claim: if the pool verified it, the refusal would be `ClaimFails`.
fn forged(frames: Vec<F>) -> FrameTransaction {
    parse(signed_with(&key65(1), frames, nz(1), |_, mut sig| {
        sig[3] ^= 1;
        sig
    }))
}

#[test]
fn a_transaction_refused_on_a_cheap_check_runs_no_claim_check() {
    let w = world();
    let sim = Sim::approves();
    let rest = || vec![self_verify(), call(APP, 100_000)];
    // Nothing cheap refuses this one, so its claim is checked and fails: the control.
    assert_eq!(refused(admit(&forged(rest()), &env(&w, &sim, &[]))), Refusal::ClaimFails { index: 0 });
    // The reservation over the block's gas limit.
    let small = Env { head: Head { gas_limit: 100_000, ..head() }, ..env(&w, &sim, &[]) };
    assert!(matches!(refused(admit(&forged(rest()), &small)), Refusal::GasLimit { .. }));
    // The reservation over the node's limit for one transaction.
    let capped = Env { policy: FeePolicy { max_tx_gas_limit: Some(1), ..FeePolicy::default() }, ..env(&w, &sim, &[]) };
    assert!(matches!(refused(admit(&forged(rest()), &capped)), Refusal::ExceedsTxGasLimit { .. }));
    // The deadline passed.
    assert_eq!(refused(admit(&forged(vec![expiry(NOW - 1), self_verify(), call(APP, 100_000)]), &env(&w, &sim, &[]))), Refusal::Expired { deadline: NOW - 1, now: NOW });
    // `max_fee` under what the base fee needs.
    let poor = parse(signed_with_fee(&key65(1), rest(), nz(1), 1_000, |_, mut sig| {
        sig[3] ^= 1;
        sig
    }));
    assert!(matches!(refused(admit(&poor, &env(&w, &sim, &[]))), Refusal::MaxFee { .. }));
    // The node's fee settings.
    let policy = Env { policy: FeePolicy { minimum_priority_fee: Some(u128::MAX), ..FeePolicy::default() }, ..env(&w, &sim, &[]) };
    assert!(matches!(refused(admit(&forged(rest()), &policy)), Refusal::PriorityFeeBelowMinimum { .. }));
    // A replacement that does not raise the price.
    let old = [old_pending()];
    assert_eq!(refused(admit(&forged(rest()), &env(&w, &sim, &old))), Refusal::ReplacementUnderpriced { bump: 10 });
    assert_eq!(sim.runs.get(), 0);
}

#[test]
fn the_nodes_limit_on_a_transactions_gas_applies_to_the_reservation() {
    let w = world();
    let tx = plain(vec![self_verify(), call(APP, 100_000)]);
    let sim = Sim::approves();
    let reservation = admit(&tx, &env(&w, &sim, &[])).unwrap().anchors.execution_reservation;
    let with = |limit: u64| Env { policy: FeePolicy { max_tx_gas_limit: Some(limit), ..FeePolicy::default() }, ..env(&w, &sim, &[]) };
    assert!(admit(&tx, &with(reservation)).is_ok(), "at the limit");
    assert_eq!(refused(admit(&tx, &with(reservation - 1))), Refusal::ExceedsTxGasLimit { gas: reservation, limit: reservation - 1 });
    // It is a check that reads no state.
    let broken = World { fail: true, ..world() };
    let e = Env { policy: FeePolicy { max_tx_gas_limit: Some(1), ..FeePolicy::default() }, ..env(&broken, &sim, &[]) };
    assert!(matches!(refused(admit(&tx, &e)), Refusal::ExceedsTxGasLimit { .. }));
    assert_eq!(broken.reads.get(), 0);
}

// ---- a deploy frame for a sender that has code ----

#[test]
fn a_deploy_frame_for_a_sender_that_already_has_code_is_refused_before_the_simulation() {
    let w = world();
    let sim = Sim::approves();
    let tx = plain(vec![deploy(), self_verify(), call(APP, 100_000)]);
    assert_eq!(refused(admit(&tx, &env(&w, &sim, &[]))), Refusal::SenderHasCode);
    assert_eq!(sim.runs.get(), 0, "no simulation ran");
}

// ---- claims verified once, and a head that touched nothing simulates nothing (A6, A11) ----

fn signed_tx(frames: Vec<F>) -> FrameTransaction {
    parse(signed(&key65(1), frames, nz(1)))
}

fn tracked_of(tx: &FrameTransaction, admission: &ostia_node::node::frame_pool::Admission) -> Tracking {
    let mut tracking = Tracking::default();
    tracking.insert(tx.tx_hash(), Tracked::of(admission, NUMBER));
    tracking
}

fn next_head<'a>(w: &'a World, sim: &'a Sim) -> Env<'a, World, Sim> {
    Env { head: Head { number: NUMBER + 1, ..head() }, ..env(w, sim, &[]) }
}

const AFTER_LAST_SWEEP: Sweep = Sweep { full: false, previous: Some(NUMBER) };

#[test]
fn the_claims_of_a_transaction_are_verified_once_and_an_untouched_head_simulates_nothing() {
    let tx = signed_tx(vec![self_verify(), call(APP, 100_000)]);
    let w = world();
    let sim = Sim::approves();
    let admission = admit(&tx, &env(&w, &sim, &[])).expect("admitted");
    assert_eq!((admission.claim_checks, sim.runs.get()), (1, 1), "at admission: one claim, one simulation");
    let mut tracking = tracked_of(&tx, &admission);
    let report = revalidate(std::slice::from_ref(&tx), &mut tracking, AFTER_LAST_SWEEP, &next_head(&w, &sim));
    assert_eq!(report, Revalidation { removed: vec![], rechecked: 0, claim_checks: 0 });
    assert_eq!(sim.runs.get(), 1, "the new head touched nothing the transaction read: no simulation");
    assert_eq!(tracking.get(&tx.tx_hash()).unwrap().checked, NUMBER + 1, "it was seen by the sweep");
}

/// A sponsored transaction that read slot 3 of its sender's storage (value 5), admitted at `NUMBER`; then `change` is applied to the world and a sweep runs at the next head.
/// Returns what the sweep found and how many simulations it ran.
fn sweep_after(change: impl FnOnce(&mut World)) -> (Revalidation, usize) {
    let tx = signed_tx(vec![only_verify(), pay(Some(SPONSOR)), call(APP, 100_000)]);
    let mut w = world();
    w.accounts.insert(SPONSOR, contract(nz(1), 10u128.pow(18)));
    w.slots.insert((SENDER, U256::from(3)), U256::from(5));
    let sim = Sim::reading(&[3]);
    let admission = admit(&tx, &env(&w, &sim, &[])).expect("admitted");
    assert_eq!(admission.deps.storage, vec![(U256::from(3), U256::from(5))]);
    let mut tracking = tracked_of(&tx, &admission);
    change(&mut w);
    let report = revalidate(&[tx], &mut tracking, AFTER_LAST_SWEEP, &next_head(&w, &sim));
    (report, sim.runs.get() - 1)
}

#[test]
fn a_head_that_changes_what_the_transaction_read_simulates_it_again_without_its_claims() {
    let other_hash = alloy_primitives::B256::repeat_byte(7);
    let changes: Vec<(&str, Box<dyn FnOnce(&mut World)>)> = vec![
        ("the sender's balance", Box::new(|w| {
            w.accounts.insert(SENDER, contract(nz(1), 10u128.pow(18) - 1));
        })),
        ("the sender's code", Box::new(move |w| {
            w.accounts.insert(SENDER, AccountView { code_hash: Some(other_hash), ..contract(nz(1), 10u128.pow(18)) });
        })),
        ("the payer's balance", Box::new(|w| {
            w.accounts.insert(SPONSOR, contract(nz(1), 10u128.pow(18) - 1));
        })),
        ("the payer's code", Box::new(move |w| {
            w.accounts.insert(SPONSOR, AccountView { code_hash: Some(other_hash), ..contract(nz(1), 10u128.pow(18)) });
        })),
        ("a slot of the sender's storage that the prefix read", Box::new(|w| {
            w.slots.insert((SENDER, U256::from(3)), U256::from(6));
        })),
    ];
    for (what, change) in changes {
        let (report, simulations) = sweep_after(change);
        assert_eq!((report.removed.len(), report.rechecked, report.claim_checks, simulations), (0, 1, 0, 1), "{what}");
    }
}

#[test]
fn a_head_that_changes_something_the_transaction_did_not_read_does_not_simulate_it() {
    let unrelated: Vec<(&str, Box<dyn FnOnce(&mut World)>)> = vec![
        ("a slot it did not read", Box::new(|w| {
            w.slots.insert((SENDER, U256::from(4)), U256::from(9));
        })),
        ("the payer's nonce", Box::new(|w| {
            w.accounts.insert(SPONSOR, contract(nz(5), 10u128.pow(18)));
        })),
        ("another account", Box::new(|w| {
            w.accounts.insert(Address::new([0x77; 20]), contract(nz(1), 5));
        })),
    ];
    for (what, change) in unrelated {
        let (report, simulations) = sweep_after(change);
        assert_eq!((report.removed.len(), report.rechecked, report.claim_checks, simulations), (0, 0, 0, 0), "{what}");
    }
}

#[test]
fn a_nonce_that_moved_removes_the_transaction() {
    let (report, simulations) = sweep_after(|w| {
        w.accounts.insert(SENDER, contract(nz(2), 10u128.pow(18)));
    });
    assert_eq!(report.removed, vec![(0, Refusal::Nonce { have: 1, want: 2 })]);
    assert_eq!(simulations, 0, "the nonce refuses it before the simulation");
}

#[test]
fn a_rule_set_change_and_a_missed_pass_check_the_transaction_again() {
    let tx = signed_tx(vec![self_verify(), call(APP, 100_000)]);
    let w = world();
    let sim = Sim::approves();
    let admission = admit(&tx, &env(&w, &sim, &[])).expect("admitted");
    // A different rule set in force: checked again, and its claims verified again.
    let mut tracking = Tracking::default();
    tracking.insert(tx.tx_hash(), Tracked { rule_rev: 99, ..Tracked::of(&admission, NUMBER) });
    let report = revalidate(std::slice::from_ref(&tx), &mut tracking, AFTER_LAST_SWEEP, &next_head(&w, &sim));
    assert_eq!((report.rechecked, report.claim_checks), (1, 1));
    assert_eq!(tracking.get(&tx.tx_hash()).unwrap().rule_rev, admission.rule_rev, "and it is tracked under the rule set in force");
    // A transaction admitted against an older head than the last sweep's, which entered the pool after that sweep ran: the sweep did not see it.
    let mut tracking = Tracking::default();
    tracking.insert(tx.tx_hash(), Tracked::of(&admission, NUMBER - 1));
    let report = revalidate(std::slice::from_ref(&tx), &mut tracking, AFTER_LAST_SWEEP, &next_head(&w, &sim));
    assert_eq!((report.rechecked, report.claim_checks), (1, 0));
    // One that no sweep has seen at all (it is not tracked): checked in full, claims included.
    let report = revalidate(std::slice::from_ref(&tx), &mut Tracking::default(), AFTER_LAST_SWEEP, &next_head(&w, &sim));
    assert_eq!((report.rechecked, report.claim_checks), (1, 1));
}

#[test]
fn a_passed_deadline_is_dropped_without_reading_the_state() {
    let tx = plain(vec![expiry(NOW + 5), self_verify(), call(APP, 100_000)]);
    let mut w = world();
    w.accounts.insert(Address::new(ostia_frames::EXPIRY_VERIFIER), contract(nz(1), 0));
    let sim = Sim::approves();
    let admission = admit(&tx, &env(&w, &sim, &[])).expect("admitted");
    let mut tracking = tracked_of(&tx, &admission);
    let boundary = Env { head: Head { timestamp: NOW + 5, number: NUMBER + 1, ..head() }, ..env(&w, &sim, &[]) };
    let report = revalidate(std::slice::from_ref(&tx), &mut tracking, AFTER_LAST_SWEEP, &boundary);
    assert!(report.removed.is_empty(), "a deadline at the time has not passed");
    let broken = World { fail: true, ..world() };
    let later = Env { head: Head { timestamp: NOW + 6, number: NUMBER + 1, ..head() }, ..env(&broken, &sim, &[]) };
    let report = revalidate(std::slice::from_ref(&tx), &mut tracking, AFTER_LAST_SWEEP, &later);
    assert_eq!(report.removed, vec![(0, Refusal::Expired { deadline: NOW + 5, now: NOW + 6 })]);
    assert_eq!(broken.reads.get(), 0, "no state was read");
    assert!(tracking.get(&tx.tx_hash()).is_none(), "and the pool forgot it");
}

#[test]
fn a_lower_gas_limit_removes_a_transaction_whose_reservation_no_longer_fits() {
    let tx = plain(vec![self_verify(), call(APP, 100_000)]);
    let w = world();
    let sim = Sim::approves();
    let admission = admit(&tx, &env(&w, &sim, &[])).expect("admitted");
    let reservation = admission.anchors.execution_reservation;
    let small = Env { head: Head { number: NUMBER + 1, gas_limit: reservation - 1, ..head() }, ..env(&w, &sim, &[]) };
    let report = revalidate(std::slice::from_ref(&tx), &mut tracked_of(&tx, &admission), AFTER_LAST_SWEEP, &small);
    assert_eq!(report.removed, vec![(0, Refusal::GasLimit { gas: reservation, limit: reservation - 1 })]);
}

// ---- a rise of the base fee (A6) ----

#[test]
fn a_rise_of_the_base_fee_keeps_the_transaction() {
    let tx = plain(vec![self_verify(), call(APP, 100_000)]);
    let w = world();
    let sim = Sim::approves();
    let admission = admit(&tx, &env(&w, &sim, &[])).expect("admitted at the base fee of the time");
    let high = |number: u64| Env { head: Head { number, base_fee: BASE_FEE * 1_000_000, ..head() }, ..env(&w, &sim, &[]) };
    // A new transaction at that fee is refused, as before: the fee budget is a condition of taking it in.
    assert!(matches!(refused(admit(&tx, &high(NUMBER))), Refusal::MaxFee { .. }));
    // The held one is kept, whether the sweep reads it (a transaction the sweep has no record of) or not (one that is tracked).
    let report = revalidate(std::slice::from_ref(&tx), &mut Tracking::default(), Sweep::default(), &high(NUMBER + 1));
    assert!(report.removed.is_empty() && report.rechecked == 1, "{report:?}");
    let report = revalidate(std::slice::from_ref(&tx), &mut tracked_of(&tx, &admission), AFTER_LAST_SWEEP, &high(NUMBER + 1));
    assert!(report.removed.is_empty(), "{report:?}");
}

// ---- what the validator counts as pending (A4) ----

fn sponsored_send(sender: Address, nonce: u64) -> FrameTransaction {
    parse(encode_from(sender, &[only_verify(), pay(Some(SPONSOR)), call(APP, 100_000)], nonce, 100_000_000_000))
}

#[test]
fn two_sponsored_sends_in_a_row_for_one_paymaster_are_both_admitted_once_the_first_is_included() {
    let book = FrameBook::default();
    let mut w = world();
    w.accounts.insert(SPONSOR, contract(nz(1), 10u128.pow(18)));
    let sim = Sim::approves();
    // The first send is admitted and recorded.
    let first = sponsored_send(SENDER, nz(1));
    let mut guard = book.lock();
    let pending = guard.held();
    let admission = admit(&first, &env(&w, &sim, &pending)).expect("the first send");
    guard.record(Pending::of(&first, admission.prefix.payer), Tracked::of(&admission, NUMBER));
    // While it is waiting, another send for the same paymaster is refused: one pending transaction for a paymaster.
    let other = Address::new([0x88; 20]);
    w.accounts.insert(other, contract(nz(1), 10u128.pow(18)));
    let pending = guard.held();
    assert_eq!(refused(admit(&sponsored_send(other, nz(1)), &env(&w, &sim, &pending))), Refusal::PayerBusy(SPONSOR));
    drop(guard);
    // The first one is included: the validator hears of the block, and no validation runs in between. The sender's nonce moved on.
    book.release(&first.tx_hash());
    w.accounts.insert(SENDER, contract(nz(2), 10u128.pow(18)));
    let mut guard = book.lock();
    let pending = guard.held();
    assert!(pending.is_empty(), "nothing is counted any more: {pending:?}");
    let second = sponsored_send(SENDER, nz(2));
    assert!(admit(&second, &env(&w, &sim, &pending)).is_ok(), "the second send is admitted, and nothing is counted twice");
}

#[test]
fn a_transaction_the_pool_holds_is_counted_once_whether_or_not_the_validator_still_remembers_it() {
    let book = FrameBook::default();
    let mut w = world();
    w.accounts.insert(SPONSOR, contract(nz(1), 10u128.pow(18)));
    let sim = Sim::approves();
    let first = sponsored_send(SENDER, nz(1));
    let admission = admit(&first, &env(&w, &sim, &[])).unwrap();
    let held = Pending::of(&first, admission.prefix.payer);
    book.lock().record(held, Tracked::of(&admission, NUMBER));
    book.set_pool(move || vec![held]);
    assert_eq!(book.lock().held(), vec![held], "the pool's view and the record are one transaction");
    book.release(&first.tx_hash());
    assert_eq!(book.lock().held(), vec![held], "the pool's view still counts it");
}

// ---- one head for an admission and for a sweep (A3) ----

fn sealed(number: u64, hash: u8, parent: u8) -> reth_primitives_traits::SealedHeader {
    let header = alloy_consensus::Header { number, parent_hash: alloy_primitives::B256::repeat_byte(parent), ..Default::default() };
    reth_primitives_traits::SealedHeader::new(header, alloy_primitives::B256::repeat_byte(hash))
}

#[test]
fn a_sweep_is_full_unless_its_head_is_the_child_of_the_head_of_the_last_sweep() {
    let book = FrameBook::default();
    let mut guard = book.lock();
    assert_eq!(guard.sweep_at(&sealed(10, 0x10, 0x09)), Sweep { full: true, previous: None }, "no sweep before");
    guard.finish_sweep(&sealed(10, 0x10, 0x09), &Default::default());
    assert_eq!(guard.sweep_at(&sealed(11, 0x11, 0x10)), Sweep { full: false, previous: Some(10) }, "the child");
    assert_eq!(guard.sweep_at(&sealed(10, 0x10, 0x09)), Sweep { full: false, previous: Some(10) }, "the same head again");
    assert_eq!(guard.sweep_at(&sealed(11, 0x21, 0x20)), Sweep { full: true, previous: Some(10) }, "a reorganization: another parent");
    assert_eq!(guard.sweep_at(&sealed(13, 0x13, 0x12)), Sweep { full: true, previous: Some(10) }, "a gap");
}

#[test]
fn an_admission_against_an_older_head_than_the_last_sweep_must_read_the_head_again() {
    let book = FrameBook::default();
    let mut guard = book.lock();
    assert!(!guard.newer_sweep_than(5), "no sweep yet");
    guard.finish_sweep(&sealed(10, 0x10, 0x09), &Default::default());
    assert!(guard.newer_sweep_than(9));
    assert!(!guard.newer_sweep_than(10));
    assert!(!guard.newer_sweep_than(11));
}

#[test]
fn a_sweep_forgets_the_transactions_the_pool_no_longer_holds() {
    let book = FrameBook::default();
    let mut w = world();
    w.accounts.insert(SPONSOR, contract(nz(1), 10u128.pow(18)));
    let sim = Sim::approves();
    let (a, b) = (sponsored_send(SENDER, nz(1)), plain(vec![self_verify(), call(APP, 100_000)]));
    let mut guard = book.lock();
    for tx in [&a, &b] {
        let admission = admit(tx, &env(&w, &sim, &[])).unwrap();
        guard.record(Pending::of(tx, admission.prefix.payer), Tracked::of(&admission, NUMBER));
    }
    assert!(guard.tracking().get(&a.tx_hash()).is_some() && guard.tracking().get(&b.tx_hash()).is_some());
    // The pool holds only `a`; `b` was refused at insert, and its record has expired.
    drop(guard);
    book.release(&b.tx_hash());
    let mut guard = book.lock();
    guard.finish_sweep(&sealed(11, 0x11, 0x10), &[a.tx_hash()].into_iter().collect());
    assert!(guard.tracking().get(&b.tx_hash()).is_none());
    assert!(guard.tracking().get(&a.tx_hash()).is_some());
}

// ---- a gap or a reorganization compares what each transaction read (rule 1) ----

#[test]
fn a_gap_compares_dependencies_and_drops_only_the_changed() {
    let (moved, still) = (signed_tx(vec![self_verify(), call(APP, 100_000)]), parse(encode_from(OTHER, &[self_verify(), call(APP, 100_000)], nz(1), 100_000_000_000)));
    let mut w = world();
    w.accounts.insert(OTHER, contract(nz(1), 10u128.pow(18)));
    let sim = Sim::approves();
    let mut tracking = Tracking::default();
    for tx in [&moved, &still] {
        let admission = admit(tx, &env(&w, &sim, &[])).expect("admitted");
        tracking.insert(tx.tx_hash(), Tracked::of(&admission, NUMBER));
    }
    assert_eq!(sim.runs.get(), 2);
    // The sender of `moved` sent a transaction in a block the sweep did not see.
    w.accounts.insert(SENDER, contract(nz(2), 10u128.pow(18)));
    let gap = Env { head: Head { number: NUMBER + 3, ..head() }, ..env(&w, &sim, &[]) };
    let report = revalidate(&[moved.clone(), still.clone()], &mut tracking, Sweep { full: true, previous: Some(NUMBER) }, &gap);
    assert_eq!(report.removed, vec![(0, Refusal::Nonce { have: 1, want: 2 })]);
    assert_eq!((report.rechecked, report.claim_checks, sim.runs.get()), (0, 0, 2), "the other one was compared, not simulated");
    assert_eq!(tracking.get(&still.tx_hash()).unwrap().checked, NUMBER + 3);
}

#[test]
fn a_block_diff_selects_which_transactions_are_compared() {
    let tx = signed_tx(vec![self_verify(), call(APP, 100_000)]);
    let mut w = world();
    let sim = Sim::approves();
    let admission = admit(&tx, &env(&w, &sim, &[])).expect("admitted");
    // The sender's nonce moved, which a compare finds.
    w.accounts.insert(SENDER, contract(nz(2), 10u128.pow(18)));
    let run = |changed: &[Address], sweep: Sweep, checked: u64| {
        let changed: std::collections::HashSet<Address> = changed.iter().copied().collect();
        let mut tracking = Tracking::default();
        tracking.insert(tx.tx_hash(), Tracked { checked, swept: true, ..Tracked::of(&admission, NUMBER) });
        w.reads.set(0);
        let report = revalidate(std::slice::from_ref(&tx), &mut tracking, sweep, &Env { changed: Some(&changed), ..next_head(&w, &sim) });
        (report.removed.len(), w.reads.get())
    };
    assert_eq!(run(&[OTHER], AFTER_LAST_SWEEP, NUMBER), (0, 0), "the block left the sender and the payer alone: kept, nothing read");
    assert_eq!(run(&[SENDER], AFTER_LAST_SWEEP, NUMBER), (1, 2), "the sender is in the diff: compared, and removed");
    assert_eq!(run(&[OTHER], Sweep { full: true, previous: Some(NUMBER) }, NUMBER), (1, 2), "a gap: the diff does not cover it");
    assert_eq!(run(&[OTHER], AFTER_LAST_SWEEP, NUMBER + 1), (1, 2), "checked at another head than the last sweep's: compared");
}

#[test]
fn a_record_an_admission_made_is_compared_at_the_next_sweep_whatever_the_block_diff_says() {
    let tx = signed_tx(vec![self_verify(), call(APP, 100_000)]);
    let mut w = world();
    let sim = Sim::approves();
    let admission = admit(&tx, &env(&w, &sim, &[])).expect("admitted");
    assert!(!Tracked::of(&admission, NUMBER).swept, "an admission's record was not read by a sweep");
    // The head the admission read is not the parent of the head the sweep runs at: the sender's nonce moved.
    w.accounts.insert(SENDER, contract(nz(2), 10u128.pow(18)));
    let changed: std::collections::HashSet<Address> = [OTHER].into_iter().collect();
    let mut tracking = Tracking::default();
    tracking.insert(tx.tx_hash(), Tracked::of(&admission, NUMBER));
    w.reads.set(0);
    let report = revalidate(std::slice::from_ref(&tx), &mut tracking, AFTER_LAST_SWEEP, &Env { changed: Some(&changed), ..next_head(&w, &sim) });
    assert_eq!((report.removed.len(), w.reads.get()), (1, 2), "compared, not kept unread, though its sender and payer are outside the diff");
    // A record a sweep read is the head's parent's: the next sweep may keep it unread.
    w.accounts.insert(SENDER, contract(nz(1), 10u128.pow(18)));
    tracking.insert(tx.tx_hash(), Tracked::of(&admission, NUMBER));
    let report = revalidate(std::slice::from_ref(&tx), &mut tracking, AFTER_LAST_SWEEP, &Env { changed: Some(&changed), ..next_head(&w, &sim) });
    assert_eq!(report.removed.len(), 0);
    assert!(tracking.get(&tx.tx_hash()).unwrap().swept, "the sweep read it");
    w.reads.set(0);
    let report = revalidate(std::slice::from_ref(&tx), &mut tracking, Sweep { full: false, previous: Some(NUMBER + 1) }, &Env { changed: Some(&changed), head: Head { number: NUMBER + 2, ..head() }, ..next_head(&w, &sim) });
    assert_eq!((report.removed.len(), w.reads.get()), (0, 0), "read by the last sweep, outside the diff: kept unread");
}

#[test]
fn a_compare_that_could_not_read_the_state_leaves_the_record_to_be_compared_at_the_next_sweep() {
    let tx = signed_tx(vec![self_verify(), call(APP, 100_000)]);
    let mut w = world();
    let sim = Sim::approves();
    let admission = admit(&tx, &env(&w, &sim, &[])).expect("admitted");
    let mut tracking = Tracking::default();
    tracking.insert(tx.tx_hash(), Tracked { swept: true, ..Tracked::of(&admission, NUMBER) });
    // The block at NUMBER + 1 changed the sender, so the sweep compares, and the state cannot be read: the transaction stays.
    let sender_changed: std::collections::HashSet<Address> = [SENDER].into_iter().collect();
    let broken = World { fail: true, ..world() };
    let report = revalidate(std::slice::from_ref(&tx), &mut tracking, AFTER_LAST_SWEEP, &Env { changed: Some(&sender_changed), ..next_head(&broken, &sim) });
    assert_eq!((report.removed.len(), report.rechecked), (0, 0));
    assert!(!tracking.get(&tx.tx_hash()).unwrap().swept, "the compare did not run, so nothing was read at that head");
    // The sender's nonce moved. The block at NUMBER + 2 left the sender and the payer alone, but the record was not confirmed at NUMBER + 1: it is compared.
    w.accounts.insert(SENDER, contract(nz(2), 10u128.pow(18)));
    let other: std::collections::HashSet<Address> = [OTHER].into_iter().collect();
    let later = Env { head: Head { number: NUMBER + 2, ..head() }, changed: Some(&other), ..next_head(&w, &sim) };
    let report = revalidate(std::slice::from_ref(&tx), &mut tracking, Sweep { full: false, previous: Some(NUMBER + 1) }, &later);
    assert_eq!(report.removed, vec![(0, Refusal::Nonce { have: 1, want: 2 })]);
}

#[test]
fn a_transaction_a_sweep_admitted_again_is_kept_unread_by_the_next_sweep_when_the_block_diff_leaves_it_alone() {
    let tx = signed_tx(vec![self_verify(), call(APP, 100_000)]);
    let mut w = world();
    let sim = Sim::approves();
    let admission = admit(&tx, &env(&w, &sim, &[])).expect("admitted");
    let mut tracking = tracked_of(&tx, &admission);
    // The sender's balance fell: the sweep at NUMBER + 1 admits the transaction again.
    w.accounts.insert(SENDER, contract(nz(1), 10u128.pow(18) - 1));
    let report = revalidate(std::slice::from_ref(&tx), &mut tracking, AFTER_LAST_SWEEP, &next_head(&w, &sim));
    assert_eq!((report.removed.len(), report.rechecked), (0, 1));
    assert!(tracking.get(&tx.tx_hash()).unwrap().swept, "the sweep read it");
    // The block at NUMBER + 2 left the sender and the payer alone: the transaction is kept with no state read, though its nonce has moved since.
    w.accounts.insert(SENDER, contract(nz(2), 10u128.pow(18) - 1));
    let other: std::collections::HashSet<Address> = [OTHER].into_iter().collect();
    w.reads.set(0);
    let later = Env { head: Head { number: NUMBER + 2, ..head() }, changed: Some(&other), ..next_head(&w, &sim) };
    let report = revalidate(std::slice::from_ref(&tx), &mut tracking, Sweep { full: false, previous: Some(NUMBER + 1) }, &later);
    assert_eq!((report.removed.len(), w.reads.get()), (0, 0));
}

#[test]
fn a_block_diff_with_only_the_sponsor_in_it_compares_a_sponsored_transaction() {
    let mut w = world();
    w.accounts.insert(SPONSOR, contract(nz(1), 10u128.pow(18)));
    let sim = Sim::approves();
    let tx = sponsored_send(SENDER, nz(1));
    let admission = admit(&tx, &env(&w, &sim, &[])).expect("admitted");
    assert_eq!(admission.prefix.payer, SPONSOR);
    // The sponsor lost its code, which a compare finds.
    w.accounts.insert(SPONSOR, AccountView { nonce: 1, balance: U256::from(10u128.pow(18)), has_code: false, code_hash: None });
    let run = |changed: &[Address]| {
        let changed: std::collections::HashSet<Address> = changed.iter().copied().collect();
        let mut tracking = Tracking::default();
        tracking.insert(tx.tx_hash(), Tracked { swept: true, ..Tracked::of(&admission, NUMBER) });
        w.reads.set(0);
        let report = revalidate(std::slice::from_ref(&tx), &mut tracking, AFTER_LAST_SWEEP, &Env { changed: Some(&changed), ..next_head(&w, &sim) });
        (report.removed.len(), w.reads.get() > 0)
    };
    assert_eq!(run(&[OTHER]), (0, false), "the block left the sender and the sponsor alone: kept, nothing read");
    assert_eq!(run(&[SPONSOR]), (1, true), "only the sponsor is in the diff: compared, and removed");
}

// ---- a sweep applies at the head it ran at (rule 3) ----

/// A transaction admitted and recorded in `book`, and a tracking that holds it with its `checked` moved on.
fn recorded(book: &FrameBook, w: &World) -> (FrameTransaction, Tracking) {
    let tx = signed_tx(vec![self_verify(), call(APP, 100_000)]);
    let admission = admit(&tx, &env(w, &Sim::approves(), &[])).expect("admitted");
    book.lock().record(Pending::of(&tx, admission.prefix.payer), Tracked::of(&admission, NUMBER));
    let mut swept = Tracking::default();
    swept.insert(tx.tx_hash(), Tracked { checked: NUMBER + 1, ..Tracked::of(&admission, NUMBER) });
    (tx, swept)
}

#[test]
fn a_sweep_result_at_another_head_is_dropped() {
    let book = FrameBook::default();
    let (tx, swept) = recorded(&book, &world());
    let hash = tx.tx_hash();
    let head = sealed(NUMBER + 1, 0x11, 0x10);
    let mut guard = book.lock();
    // The chain moved on: another head is the latest one.
    assert!(!guard.apply_sweep(&head, alloy_primitives::B256::repeat_byte(0x12), swept.clone(), &[hash]));
    assert_eq!(guard.tracking().get(&hash).unwrap().checked, NUMBER, "the tracking is as it was");
    assert!(!guard.newer_sweep_than(NUMBER), "and no sweep is recorded");
    // The same call at the head it ran at is applied.
    assert!(guard.apply_sweep(&head, head.hash(), swept, &[hash]));
    assert_eq!(guard.tracking().get(&hash).unwrap().checked, NUMBER + 1);
    assert!(guard.newer_sweep_than(NUMBER));
}

#[test]
fn a_sweep_that_removed_a_transaction_it_looked_at_leaves_no_record_of_it() {
    let book = FrameBook::default();
    let (tx, _) = recorded(&book, &world());
    let hash = tx.tx_hash();
    let head = sealed(NUMBER + 1, 0x11, 0x10);
    let mut guard = book.lock();
    assert!(guard.tracking().get(&hash).is_some());
    // The sweep looked at it and removed it from its copy.
    assert!(guard.apply_sweep(&head, head.hash(), Tracking::default(), &[hash]));
    assert!(guard.tracking().get(&hash).is_none());
}

#[test]
fn a_transaction_admitted_while_a_sweep_ran_keeps_its_record() {
    let book = FrameBook::default();
    let w = world();
    let (swept_tx, swept) = recorded(&book, &w);
    // The sweep took its copy and ran; meanwhile another transaction was admitted and recorded (the pool does not hold it yet).
    let late = parse(encode_from(OTHER, &[self_verify(), call(APP, 100_000)], nz(1), 100_000_000_000));
    let mut other = world();
    other.accounts.insert(OTHER, contract(nz(1), 10u128.pow(18)));
    let admission = admit(&late, &env(&other, &Sim::approves(), &[])).expect("admitted");
    book.lock().record(Pending::of(&late, admission.prefix.payer), Tracked::of(&admission, NUMBER));
    let head = sealed(NUMBER + 1, 0x11, 0x10);
    let mut guard = book.lock();
    assert!(guard.apply_sweep(&head, head.hash(), swept, &[swept_tx.tx_hash()]));
    assert!(guard.tracking().get(&late.tx_hash()).is_some(), "the sweep did not look at it, and it is admitted and on its way in");
    assert_eq!(guard.tracking().get(&swept_tx.tx_hash()).unwrap().checked, NUMBER + 1);
}

#[test]
fn book_operations_from_many_threads_finish() {
    let book = std::sync::Arc::new(FrameBook::default());
    let (tx, swept) = recorded(&book, &world());
    let hash = tx.tx_hash();
    let admission = admit(&tx, &env(&world(), &Sim::approves(), &[])).expect("admitted");
    let (pending, tracked) = (Pending::of(&tx, admission.prefix.payer), Tracked::of(&admission, NUMBER));
    let head = sealed(NUMBER + 1, 0x11, 0x10);
    let (done, finished) = std::sync::mpsc::channel();
    for _ in 0..8 {
        let (book, swept, tracked, done, head) = (book.clone(), swept.clone(), tracked.clone(), done.clone(), head.clone());
        std::thread::spawn(move || {
            for _ in 0..1_000 {
                let mut guard = book.lock();
                let _ = guard.held();
                guard.record(pending, tracked.clone());
                drop(guard);
                book.release(&hash);
                book.lock().apply_sweep(&head, head.hash(), swept.clone(), &[hash]);
            }
            done.send(()).unwrap();
        });
    }
    for _ in 0..8 {
        finished.recv_timeout(std::time::Duration::from_secs(60)).expect("every thread finishes: the book has one lock order");
    }
}

// ---- the checks before the lock give admit's answer (rules 5 and 7) ----

#[test]
fn precheck_then_admit_gives_admits_answer() {
    let w = world();
    let sim = Sim::approves();
    let rest = || vec![self_verify(), call(APP, 100_000)];
    let base = || env(&w, &sim, &[]);
    let old = [old_pending()];
    let policy = |policy: FeePolicy| Env { policy, ..base() };
    let no_code = {
        let mut w = world();
        w.accounts.insert(SENDER, AccountView { nonce: 1, balance: U256::from(10u128.pow(18)), has_code: false, code_hash: None });
        w
    };
    let mut data = vec![7u8; 32];
    data.extend_from_slice(&[0u8; 32]);
    let contract_verifier = plain(vec![f(Mode::Proof, 0, Some(Address::new([0x77; 20])), 66_300, &data), self_verify(), call(APP, 100_000)]);
    let late_proof = plain(vec![self_verify(), f(Mode::Proof, 0, Some(Address::new(ostia_frames::MLDSA65_VERIFIER)), 66_300, &[1; 64]), call(APP, 100_000)]);
    // The transaction, what admit runs on, and whether precheck must refuse it as admit does (it has no view of the pool).
    let cases: Vec<(&str, FrameTransaction, Env<'_, World, Sim>, bool)> = vec![
        ("admitted", plain(rest()), base(), false),
        ("oversize", plain(rest()), Env { max_size: 10, ..base() }, true),
        ("not active", plain(rest()), Env { head: Head { timestamp: T - 1, ..head() }, ..base() }, true),
        ("chain id", plain(rest()), Env { chain_id: CHAIN_ID + 1, ..base() }, true),
        ("static rule", late_proof, base(), true),
        ("prefix", plain(vec![call(APP, 100_000)]), base(), true),
        ("verify gas", plain(vec![f(Mode::Verify, 3, None, 300_001, &[]), call(APP, 100_000)]), base(), true),
        ("block gas limit", plain(rest()), Env { head: Head { gas_limit: 100_000, ..head() }, ..base() }, true),
        ("node gas limit", plain(rest()), policy(FeePolicy { max_tx_gas_limit: Some(1), ..FeePolicy::default() }), true),
        ("expired", plain(vec![expiry(NOW - 1), self_verify(), call(APP, 100_000)]), base(), true),
        ("max fee", parse(encode_with_fee(&rest(), nz(1), 1_000)), base(), true),
        ("minimum priority fee", plain(rest()), policy(FeePolicy { minimum_priority_fee: Some(u128::MAX), ..FeePolicy::default() }), true),
        ("fee cap", plain(rest()), policy(FeePolicy { fee_cap: Some(1), ..FeePolicy::default() }), true),
        ("replacement", plain(rest()), Env { pending: &old, ..base() }, false),
        ("claim", forged(rest()), base(), true),
        ("contract verifier", contract_verifier, base(), true),
        ("nonce", parse(encode(&rest(), nz(2))), base(), true),
        ("no code", plain(rest()), Env { state: &no_code, ..base() }, false),
    ];
    for (what, tx, e, early) in cases {
        let admitted = admit(&tx, &e);
        let checked = precheck(&tx, &Env { pending: &[], ..e });
        match (admitted, checked) {
            (Ok(_), Ok(())) => {}
            (Err(AdmitError::Refused(admit)), Err(AdmitError::Refused(precheck))) if early => assert_eq!(admit, precheck, "{what}"),
            (Err(AdmitError::Refused(_)), Ok(())) if !early => {}
            (admitted, checked) => panic!("{what}: admit gave {admitted:?}, precheck {checked:?}"),
        }
    }
}

// ---- the verdicts on claims (rule 6) ----

#[test]
fn a_repeat_is_answered_from_the_verdicts_and_a_rule_set_change_empties_them() {
    let w = world();
    let sim = Sim::approves();
    let rules_of = |settings: &ChainSettings| ostia_frames::rules_at(settings.frames.as_ref(), settings.mldsa.map(|m| m.at(NOW)).as_ref(), None, NOW).unwrap();
    let rules = rules_of(&settings());
    let verdicts = Verdicts::new(10);
    let with = |verdicts: &Verdicts, tx: &FrameTransaction| admit(tx, &Env { verdicts: Some(verdicts), ..env(&w, &sim, &[]) });
    let forged_tx = forged(vec![self_verify(), call(APP, 100_000)]);
    let valid = signed_tx(vec![self_verify(), call(APP, 100_001)]);
    // What the table holds is what answers: a forged transaction kept as holding is admitted with no verification, and a valid one kept as failing is refused with that.
    verdicts.put(forged_tx.tx_hash(), rules.entry.rev, Ok(()));
    assert_eq!(with(&verdicts, &forged_tx).expect("the kept verdict answers").claim_checks, 0);
    verdicts.put(valid.tx_hash(), rules.entry.rev, Err(Refusal::ClaimFails { index: 0 }));
    assert_eq!(refused(with(&verdicts, &valid)), Refusal::ClaimFails { index: 0 });
    // A call under another rule set empties it: the forged transaction is verified again, and refused.
    let mut other = frame_settings();
    other.entries[0].rev = 2;
    let other_rules = rules_of(&ChainSettings { frames: Some(other), ..settings() });
    assert_eq!(verdicts.check(&valid, &other_rules), Ok(1));
    assert_eq!(refused(with(&verdicts, &forged_tx)), Refusal::ClaimFails { index: 0 });
    // A verdict that was computed is kept: the second answer is the table's.
    assert_eq!(verdicts.check(&valid, &rules), Ok(1));
    assert_eq!(verdicts.check(&valid, &rules), Ok(0));
    // It is bounded: with room for one, the oldest goes.
    let small = Verdicts::new(1);
    let (first, second) = (forged_tx, forged(vec![self_verify(), call(APP, 100_002)]));
    small.put(first.tx_hash(), rules.entry.rev, Ok(()));
    small.put(second.tx_hash(), rules.entry.rev, Ok(()));
    assert_eq!(small.check(&second, &rules), Ok(0));
    assert_eq!(small.check(&first, &rules), Err(Refusal::ClaimFails { index: 0 }));
}

#[test]
fn a_transaction_that_breaks_a_replacement_rule_and_a_claim_is_refused_either_way() {
    let w = world();
    let sim = Sim::approves();
    let old = [old_pending()];
    let tx = forged(vec![self_verify(), call(APP, 100_000)]);
    assert_eq!(refused(admit(&tx, &env(&w, &sim, &old))), Refusal::ReplacementUnderpriced { bump: 10 });
    assert!(matches!(precheck(&tx, &env(&w, &sim, &[])), Err(AdmitError::Refused(Refusal::ClaimFails { index: 0 }))), "precheck has no view of the pool");
}

// ---- a lock whose holder panicked (rule 8) ----

#[test]
fn a_poisoned_book_lock_recovers() {
    let book = std::sync::Arc::new(FrameBook::default());
    let holder = book.clone();
    let panicked = std::thread::spawn(move || {
        let _guard = holder.lock();
        panic!("a thread panics with the book locked");
    })
    .join();
    assert!(panicked.is_err());
    let tx = signed_tx(vec![self_verify(), call(APP, 100_000)]);
    let admission = admit(&tx, &env(&world(), &Sim::approves(), &[])).expect("admitted");
    let pending = Pending::of(&tx, admission.prefix.payer);
    let mut guard = book.lock();
    assert!(guard.held().is_empty());
    guard.record(pending, Tracked::of(&admission, NUMBER));
    assert_eq!(guard.held(), vec![pending]);
    drop(guard);
    book.release(&tx.tx_hash());
    assert!(book.lock().held().is_empty());
}

// ---- SLH-DSA-SHA2-128s at 0x7715 (a rule set 2 that holds the row) ----

/// Rule set 2 from `T2`, which holds `0x7715` at G, and the SLH-DSA precompiles from the same time.
const T2: u64 = T + 5;

fn settings_2() -> ChainSettings {
    ChainSettings {
        mldsa: Some(ostia_frames::MlDsaSchedule::single(mldsa_settings())),
        slhdsa: Some(ostia_slhdsa::Settings { time: T2, ..slhdsa_settings() }),
        frames: Some(frame_settings_2(T2)),
    }
}

/// The full admission under `settings_2` (at `NOW`, after `T2`).
fn admit_2(tx: &FrameTransaction, w: &World) -> Result<ostia_node::node::frame_pool::Admission, AdmitError<&'static str>> {
    let settings: &'static ChainSettings = Box::leak(Box::new(settings_2()));
    let sim = Sim::approves();
    admit(tx, &Env { settings, ..env(w, &sim, &[]) })
}

/// A transaction with two proof frames, each holding its key's claim over the signature hash, then `rest`.
fn signed_twice(a: &dyn Signer, b: &dyn Signer, rest: Vec<F>, nonce: u64) -> Vec<u8> {
    let (key_len, sig_len) = ostia_slhdsa::sizes(0x15).unwrap();
    let build = |pa: &[u8], pb: &[u8]| {
        let data = |k: &dyn Signer, proof: &[u8]| {
            let mut d = k.key_hash().to_vec();
            d.extend_from_slice(&[0; 32]);
            d.extend_from_slice(proof);
            d
        };
        let (da, db) = (data(a, pa), data(b, pb));
        let mut frames = vec![f(Mode::Proof, 0, Some(a.verifier()), a.limit(), &da), f(Mode::Proof, 0, Some(b.verifier()), b.limit(), &db)];
        for r in &rest {
            frames.push(F { mode: r.mode, flags: r.flags, target: r.target, limit: r.limit, value: r.value, data: r.data.clone() });
        }
        encode(&frames, nonce)
    };
    let placeholder = vec![0u8; key_len + sig_len];
    let hash = parse(build(&placeholder, &placeholder)).sig_hash();
    let proof = |k: &dyn Signer| {
        let mut p = k.pk();
        p.extend_from_slice(&k.sign(hash.as_slice()));
        p
    };
    build(&proof(a), &proof(b))
}

// S5: under a rule set without `0x7715` a claim to it is a contract verifier's, which the pool refuses; from the rule set that holds it, the claim holds.
#[test]
fn a_claim_to_0x7715_is_not_a_protocol_verifier_before_the_rule_set_that_holds_it() {
    let tx = parse(signed(&key128s(1), vec![self_verify(), call(APP, 100_000)], nz(1)));
    assert_eq!(pure(&tx).unwrap_err(), Refusal::ProofVerifierNotProtocol { index: 0 }, "rule set 1 of the default settings");
    assert_eq!(check_stateless(&tx, &settings_2(), CHAIN_ID, T2 - 1).unwrap_err(), Refusal::ProofVerifierNotProtocol { index: 0 }, "one second before the rule set that holds it");
    assert_eq!(check_stateless(&tx, &settings_2(), CHAIN_ID, T2).unwrap().verify_gas, slh128s_gas() + 100 + 40_000);
}

// S11: at G the pool admits the three shapes of 8141's 2.3 with `0x7715` claims: a self-paid send (a VERIFY frame of 40,000), a first send (with a deploy frame of 100,000) and a
// sponsored first send with an SLH-DSA claim on both sides.
#[test]
fn the_pool_admits_the_slh_dsa_shapes_at_g() {
    let g = slh128s_gas();
    let key = key128s(1);
    // A self-paid send.
    let tx = parse(signed(&key, vec![self_verify(), call(APP, 100_000)], nz(1)));
    let admission = admit_2(&tx, &world()).expect("a self-paid send");
    assert_eq!((admission.prefix.payer, admission.prefix.verify_gas, admission.claim_checks), (SENDER, g + 40_100, 1));
    // A first send: the account is deployed by the deploy frame.
    let mut fresh = world();
    fresh.accounts.insert(SENDER, AccountView { nonce: 1, balance: U256::from(10u128.pow(18)), has_code: false, code_hash: None });
    let tx = parse(signed(&key, vec![deploy(), self_verify(), call(APP, 100_000)], nz(1)));
    let admission = admit_2(&tx, &fresh).expect("a first send");
    assert_eq!((admission.prefix.deploy_frame, admission.prefix.verify_gas), (Some(1), g + 140_100));
    // A sponsored first send: the sender's claim and the sponsor's, a deploy frame, the approval and the payment.
    let sponsor = key128s(2);
    let tx = parse(signed_twice(&key, &sponsor, vec![deploy(), f(Mode::Verify, 2, None, 40_000, &[]), f(Mode::Verify, 1, Some(SPONSOR), 40_000, &[]), call(APP, 100_000)], nz(1)));
    let mut sponsored = fresh;
    sponsored.accounts.insert(SPONSOR, contract(nz(1), 10u128.pow(18)));
    let admission = admit_2(&tx, &sponsored).expect("a sponsored first send");
    assert_eq!((admission.prefix.payer, admission.prefix.verify_gas, admission.claim_checks), (SPONSOR, 2 * g + 180_200, 2));
}

// S16: `MAX_VERIFY_GAS` stays 300,000. A sponsored first send with SLH-DSA on both sides declares 2G + 180,200, which fits at G (31,200); a G above 59,900 would not fit, and goes back to
// the operator.
#[test]
fn the_sponsored_first_send_at_g_fits_max_verify_gas() {
    assert_eq!(MAX_VERIFY_GAS, 300_000);
    let g = slh128s_gas();
    assert!(2 * g + 180_200 <= MAX_VERIFY_GAS, "{}", 2 * g + 180_200);
    assert!(2 * 59_900 + 180_200 <= MAX_VERIFY_GAS && 2 * 59_901 + 180_200 > MAX_VERIFY_GAS);
    // The same prefix with one more gas on the pay frame, up to the limit and one over.
    let (a, b) = (key128s(1), key128s(2));
    let room = MAX_VERIFY_GAS - (2 * g + 180_200);
    for (extra, fits) in [(room, true), (room + 1, false)] {
        let tx = parse(signed_twice(&a, &b, vec![deploy(), f(Mode::Verify, 2, None, 40_000, &[]), f(Mode::Verify, 1, Some(SPONSOR), 40_000 + extra, &[]), call(APP, 100_000)], nz(1)));
        let got = check_stateless(&tx, &settings_2(), CHAIN_ID, NOW);
        assert_eq!(got.is_ok(), fits, "{extra}: {got:?}");
        if !fits {
            assert_eq!(got.unwrap_err(), Refusal::VerifyGas { sum: MAX_VERIFY_GAS + 1 });
        }
    }
}
