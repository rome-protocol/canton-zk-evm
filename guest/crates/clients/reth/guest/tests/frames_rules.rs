// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Each rule that makes a frame transaction invalid, refused by name: the invalid-transaction text is the name of the rule (the variant's
//! name in the core crate, or the guest's own `AdapterRule`), which is what the guest's panic then carries. A valid twin runs beside each
//! refusal, so that it is the rule under test that refuses and not something else.

mod common;
use common::*;
use ostia_frames::Mode;

const SENDER: u8 = 0x51;
const APP: u8 = 0x61;

/// A chain with the no-claim account and an app, and the transaction `[VERIFY, SENDER call]` that is valid on it.
fn chain() -> Chain {
    let mut c = plain_chain();
    c.account(addr(APP), 1, 0, &sstore(0, 5));
    c
}

fn valid() -> Tx {
    Tx::new(addr(SENDER), 1, vec![F::verify(), F::call(addr(APP), 30_000)])
}

#[test]
fn the_valid_twin_runs() {
    let mut c = chain();
    let out = c.run(&valid()).expect("valid");
    assert_eq!(out.receipt.frames.len(), 2);
    assert_eq!(c.storage(addr(APP), 0), alloy_primitives::U256::from(5));
}

#[test]
fn before_the_first_rule_set_the_transaction_is_not_active() {
    // The rule set starts at T; a block one second before it has no type 0x06.
    let mut c = chain();
    assert_eq!(c.run_at(T - 1, &valid(), 0).unwrap_err(), "NotActive");
    assert!(c.run_at(T, &valid(), 0).is_ok());
}

#[test]
fn the_chain_id_must_be_the_chains() {
    let mut tx = valid();
    tx.chain_id = 1;
    assert_eq!(chain().run(&tx).unwrap_err(), "WrongChainId");
}

#[test]
fn the_nonce_must_be_the_senders_nonce_at_the_start() {
    for nonce in [0, 2] {
        let mut tx = valid();
        tx.nonce = nonce;
        assert_eq!(chain().run(&tx).unwrap_err(), "WrongNonce", "nonce {nonce}");
    }
}

#[test]
fn max_fee_must_cover_the_gas_at_the_base_fee() {
    let mut tx = valid();
    tx.max_fee = 1;
    assert_eq!(chain().run(&tx).unwrap_err(), "InsufficientMaxFee");
}

#[test]
fn a_transaction_that_does_not_fit_what_is_left_of_the_block_is_refused() {
    let tx = valid();
    let mut c = chain();
    // The block's gas limit is 30,000,000: with nothing left, nothing fits; with everything left, it does.
    assert_eq!(c.run_at(T, &tx, 30_000_000).unwrap_err(), "BlockGasReservation");
    assert!(c.run_at(T, &tx, 0).is_ok());
}

#[test]
fn state_limits_blobs_and_the_frame_count_are_the_profiles() {
    let mut tx = valid();
    tx.state_limit = 1;
    assert_eq!(chain().run(&tx).unwrap_err(), "StateLimitNotZero");
    let mut tx = valid();
    // One blob hash as the list holds it: the string header `0xa0` and a 32-byte hash starting with the version byte 1.
    let mut blob = vec![0xa0, 1];
    blob.extend_from_slice(&[7u8; 31]);
    tx.blob_raw = blob;
    assert_eq!(chain().run(&tx).unwrap_err(), "BlobsNotEmpty");
    let mut tx = valid();
    tx.frames.clear();
    assert_eq!(chain().run(&tx).unwrap_err(), "FrameCount");
}

#[test]
fn a_proof_frame_must_lead() {
    let mut tx = valid();
    tx.frames.push(F::new(Mode::Proof, 0, Some(addr(0x99)), 10_000, &[1u8; 64]));
    assert_eq!(chain().run(&tx).unwrap_err(), "ProofNotLeading");
}

#[test]
fn no_payer_is_invalid() {
    // A VERIFY frame that approves execution only leaves nobody to pay.
    let tx = Tx::new(addr(SENDER), 1, vec![F::new(Mode::Verify, 2, None, 20_000, &[]), F::call(addr(APP), 30_000)]);
    assert_eq!(chain().run(&tx).unwrap_err(), "NoPayer");
}

#[test]
fn a_sender_frame_before_approval_is_invalid() {
    let tx = Tx::new(addr(SENDER), 1, vec![F::call(addr(APP), 30_000), F::verify()]);
    assert_eq!(chain().run(&tx).unwrap_err(), "SenderBeforeApproval");
}

#[test]
fn a_verify_frame_that_reverts_is_invalid() {
    // An account with no code: its VERIFY frame runs the default code, which reverts here (no claim of the EIP's own verifier can hold).
    let mut c = chain();
    c.account(addr(0x52), 1, 10u128.pow(18), &[]);
    let tx = Tx::new(addr(0x52), 1, vec![F::verify(), F::call(addr(APP), 30_000)]);
    assert_eq!(c.run(&tx).unwrap_err(), "VerifyFailed");
    // The same transaction from the account with code is valid.
    assert!(c.run(&valid()).is_ok());
}

#[test]
fn a_verify_frame_that_runs_out_of_gas_is_invalid() {
    // Below the entry access charge of the sender: 100.
    let tx = Tx::new(addr(SENDER), 1, vec![F::new(Mode::Verify, 3, None, 99, &[]), F::call(addr(APP), 30_000)]);
    assert_eq!(chain().run(&tx).unwrap_err(), "VerifyFailed");
}

#[test]
fn a_claim_to_an_address_the_eip_names_but_this_chain_does_not_serve_fails() {
    // 0x81a1 to 0x81a3 are ordinary accounts with no code: a proof frame to one reverts, whatever it carries.
    for last in [0xa1u8, 0xa2, 0xa3] {
        let mut a = [0u8; 20];
        a[18] = 0x81;
        a[19] = last;
        let mut data = vec![1u8; 32];
        data.extend_from_slice(&[0u8; 32]);
        data.extend_from_slice(&[7u8; 200]);
        let tx = Tx::new(
            addr(SENDER),
            1,
            vec![F::new(Mode::Proof, 0, Some(alloy_primitives::Address::new(a)), 10_000, &data), F::verify(), F::call(addr(APP), 30_000)],
        );
        assert_eq!(chain().run(&tx).unwrap_err(), "ClaimFailed", "0x81a{:x}", last & 0xf);
    }
}

#[test]
fn the_default_code_of_a_dead_account_does_not_approve() {
    // The sender has nothing at all: not even default code can approve (and the transaction names its rule, not a crash).
    let tx = Tx::new(addr(0x77), 0, vec![F::verify(), F::call(addr(APP), 30_000)]);
    assert_eq!(chain().run(&tx).unwrap_err(), "VerifyFailed");
}
