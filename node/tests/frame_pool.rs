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
        admit, check_fee_policy, check_stateless, recognize_prefix, replacement_underpriced, revalidate, AccountView, AdmitError, Env, FeePolicy, Head, Pending, PrefixRule, Refusal, Shape,
        SimFailure, Simulator, StateView, MAX_VERIFY_GAS,
    },
    ChainSettings, FrameTransaction,
};
use std::{cell::Cell, collections::HashMap};

const DEPLOYER: Address = Address::new([0x55; 20]);
const SPONSOR: Address = Address::new([0x66; 20]);
const NOW: u64 = T + 10;
const MAX_SIZE: usize = 128 * 1024;

fn settings() -> ChainSettings {
    ChainSettings { mldsa: Some(mldsa_settings()), frames: Some(frame_settings()) }
}

fn head() -> Head {
    Head { timestamp: NOW, base_fee: BASE_FEE, gas_limit: 30_000_000 }
}

fn parse(raw: Vec<u8>) -> FrameTransaction {
    FrameTransaction::from_envelope_bytes(Bytes::from(raw)).unwrap()
}

/// A transaction of these frames (no proof frame unless given) at nonce 1.
fn plain(frames: Vec<F>) -> FrameTransaction {
    parse(encode(&frames, nz(1)))
}

fn pure(tx: &FrameTransaction) -> Result<ostia_node::node::frame_pool::Prefix, Refusal> {
    check_stateless(tx, &settings(), CHAIN_ID, NOW).map(|(_, prefix)| prefix)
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
    assert_eq!(prefix.shape, Shape::SelfVerify);
    assert_eq!(prefix.payer, SENDER);
    assert_eq!(prefix.len, 1);
    assert_eq!(prefix.verify_gas, 40_000);
    assert_eq!(prefix.expiry, None);
}

#[test]
fn a_deploy_then_self_verify_prefix_is_recognized() {
    let tx = plain(vec![deploy(), self_verify(), call(APP, 100_000)]);
    let prefix = pure(&tx).unwrap();
    assert_eq!(prefix.shape, Shape::DeploySelfVerify);
    assert_eq!((prefix.payer, prefix.len, prefix.verify_gas), (SENDER, 2, 140_000));
}

#[test]
fn an_only_verify_then_pay_prefix_is_paid_by_the_pay_frames_target() {
    let tx = plain(vec![only_verify(), pay(Some(SPONSOR)), call(APP, 100_000)]);
    let prefix = pure(&tx).unwrap();
    assert_eq!(prefix.shape, Shape::OnlyVerifyPay);
    assert_eq!((prefix.payer, prefix.len, prefix.verify_gas), (SPONSOR, 2, 70_000));
    // A pay frame with no target is the sender.
    let tx = plain(vec![only_verify(), pay(None), call(APP, 100_000)]);
    assert_eq!(pure(&tx).unwrap().payer, SENDER);
}

#[test]
fn a_deploy_then_only_verify_then_pay_prefix_is_recognized() {
    let tx = plain(vec![deploy(), only_verify(), pay(Some(SPONSOR)), call(APP, 100_000)]);
    let prefix = pure(&tx).unwrap();
    assert_eq!(prefix.shape, Shape::DeployOnlyVerifyPay);
    assert_eq!((prefix.payer, prefix.len), (SPONSOR, 3));
}

#[test]
fn proof_frames_and_the_expiry_frame_are_skipped_when_the_prefix_is_matched_and_counted_in_its_gas() {
    let key = key65(1);
    let tx = parse(signed(&key, vec![expiry(NOW + 100), self_verify(), call(APP, 100_000)], nz(1)));
    let prefix = pure(&tx).unwrap();
    assert_eq!(prefix.shape, Shape::SelfVerify);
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
    assert!(check_stateless(&tx, &ChainSettings { mldsa: Some(mldsa_settings()), frames: None }, CHAIN_ID, NOW).is_err(), "no ostiaFrames: not a transaction type");
    assert_eq!(check_stateless(&tx, &ChainSettings { mldsa: Some(mldsa_settings()), frames: None }, CHAIN_ID, NOW).unwrap_err(), Refusal::NotActive);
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
    answer: Result<(), SimFailure>,
    runs: Cell<usize>,
}

impl Sim {
    fn approves() -> Self {
        Self { answer: Ok(()), runs: Cell::new(0) }
    }
}

impl Simulator for Sim {
    fn simulate(&self, _tx: &FrameTransaction, _prefix: &ostia_node::node::frame_pool::Prefix) -> Result<(), SimFailure> {
        self.runs.set(self.runs.get() + 1);
        self.answer.clone()
    }
}

fn env<'a>(w: &'a World, sim: &'a Sim, pending: &'a [Pending]) -> Env<'a, World, Sim> {
    // The settings live as long as the program: a leaked copy keeps the helper's signature small.
    let settings: &'static ChainSettings = Box::leak(Box::new(settings()));
    Env { head: head(), settings, chain_id: CHAIN_ID, max_size: MAX_SIZE, price_bump: 10, policy: FeePolicy::default(), local: true, state: w, sim, pending }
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
    assert_eq!(admission.sender_nonce, 1);
    assert_eq!(admission.sender_code_hash, Some(alloy_primitives::B256::repeat_byte(9)));
    assert_eq!(admission.payer_balance, U256::from(10u128.pow(18)));
    assert_eq!(admission.sender_balance, U256::from(10u128.pow(18)));
    assert_eq!(admission.anchors.execution_reservation, tx.anchors(&ostia_frames::rules_at(settings().frames.as_ref(), settings().mldsa.as_ref(), NOW).unwrap()).unwrap().execution_reservation);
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
    assert_eq!(admission.payer_balance, U256::from(10u128.pow(18)));
    assert_eq!(admission.sender_balance, U256::from(10u128.pow(18)), "the sender's own balance is kept too: the pool compares a sender's balance with the sender's cost");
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
    assert_eq!(prefix.shape, Shape::SelfVerify);
}

// ---- the simulation of the validation prefix (AR32, AR35) ----

#[test]
fn the_prefix_is_simulated_after_the_state_checks_and_a_refusal_of_it_is_the_pools() {
    let tx = plain(vec![self_verify(), call(APP, 100_000)]);
    let w = world();
    let sim = Sim { answer: Err(SimFailure::Refused(Refusal::PrefixFails("VerifyFailed".into()))), runs: Cell::new(0) };
    assert_eq!(refused(admit(&tx, &env(&w, &sim, &[]))), Refusal::PrefixFails("VerifyFailed".into()));
    assert_eq!(sim.runs.get(), 1);
    // A transaction the cheaper checks refuse never reaches the simulation.
    let mut poor = world();
    poor.accounts.insert(SENDER, contract(nz(1), 1_000));
    let sim = Sim::approves();
    assert!(matches!(refused(admit(&tx, &env(&poor, &sim, &[]))), Refusal::PayerBalance { .. }));
    assert_eq!(sim.runs.get(), 0);
    // A simulation that could not run is an error of the pool, not a refusal of the transaction.
    let sim = Sim { answer: Err(SimFailure::Internal("no state".into())), runs: Cell::new(0) };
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
    let policy = FeePolicy { minimum_priority_fee: Some(10), fee_cap: Some(200_000_000_000) };
    assert!(check_fee_policy(&tx(100_000_000_000, 10), &policy, true).is_ok(), "at the minimum, under the cap");
    assert_eq!(check_fee_policy(&tx(100_000_000_000, 9), &policy, true), Err(Refusal::PriorityFeeBelowMinimum { have: U256::from(9), minimum: 10 }));
    assert_eq!(check_fee_policy(&tx(200_000_000_001, 10), &policy, true), Err(Refusal::ExceedsFeeCap { max_fee: U256::from(200_000_000_001u64), cap: 200_000_000_000 }));
    // As reth applies it to the stock types, the cap is on what is sent to this node; the minimum is on every transaction.
    assert!(check_fee_policy(&tx(200_000_000_001, 10), &policy, false).is_ok());
    assert_eq!(check_fee_policy(&tx(100_000_000_000, 9), &policy, false), Err(Refusal::PriorityFeeBelowMinimum { have: U256::from(9), minimum: 10 }));
    // No setting, and a cap of zero, are no limit.
    assert!(check_fee_policy(&tx(u64::MAX, 0), &FeePolicy::default(), true).is_ok());
    assert!(check_fee_policy(&tx(u64::MAX, 0), &FeePolicy { minimum_priority_fee: None, fee_cap: Some(0) }, true).is_ok());
}

#[test]
fn admit_applies_the_fee_policy_before_it_reads_any_state() {
    let w = World { fail: true, ..world() };
    let sim = Sim::approves();
    let policy = FeePolicy { minimum_priority_fee: Some(1_000), fee_cap: None };
    let tx = plain(vec![self_verify(), call(APP, 100_000)]);
    let e = Env { policy, ..env(&w, &sim, &[]) };
    assert!(matches!(refused(admit(&tx, &e)), Refusal::PriorityFeeBelowMinimum { .. }));
    assert_eq!(w.reads.get(), 0);
}

// ---- revalidation at a new head (AR37, AR30) ----

fn revalidated(txs: &[FrameTransaction], w: &World) -> Vec<(usize, Refusal)> {
    revalidate(txs, &env(w, &Sim::approves(), &[]))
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
    assert!(revalidate(std::slice::from_ref(&tx), &env(&w, &sim, &[])).is_empty());
    let later = Env { head: Head { timestamp: NOW + 6, ..head() }, ..env(&w, &sim, &[]) };
    assert_eq!(revalidate(&[tx], &later), vec![(0, Refusal::Expired { deadline: NOW + 5, now: NOW + 6 })]);
}

#[test]
fn a_check_that_could_not_run_keeps_the_transaction() {
    let tx = plain(vec![self_verify(), call(APP, 100_000)]);
    let w = World { fail: true, ..world() };
    assert!(revalidated(&[tx], &w).is_empty());
}
