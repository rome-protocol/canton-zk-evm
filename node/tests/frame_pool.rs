// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The pool's rules for a type `0x06` transaction: the validation prefix (the four recognized shapes and the structural rules), the gas it may declare, the expiry frame,
//! the proof frames' claims (checked before any state is read), and the state (the sender's next nonce, the payer's balance, the code the prefix needs).

mod common;

use alloy_primitives::{Address, Bytes, U256};
use common::*;
use ostia_frames::Mode;
use ostia_node::{
    node::frame_pool::{admit, check_stateless, recognize_prefix, AccountView, AdmitError, Head, PrefixRule, Refusal, Shape, StateView, MAX_VERIFY_GAS},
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

fn admit_in(tx: &FrameTransaction, w: &World) -> Result<ostia_node::node::frame_pool::Admission, AdmitError<&'static str>> {
    admit(tx, head(), &settings(), CHAIN_ID, MAX_SIZE, w)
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
    assert!(matches!(refused(admit(&tx, small, &settings(), CHAIN_ID, MAX_SIZE, &w)), Refusal::GasLimit { limit: 100_000, .. }));
    assert!(matches!(refused(admit(&tx, head(), &settings(), CHAIN_ID, 10, &w)), Refusal::Oversize { limit: 10, .. }));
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
