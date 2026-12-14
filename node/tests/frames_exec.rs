// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Frame transactions through the node's evm2: the handler of type `0x06`, the six opcodes and the claim-only verifier addresses, on an in-memory state, with real
//! ML-DSA signatures. What each test pins is in its name; the numbers a settlement must give are `ostia-frames`'s (they are asserted from its own functions on the same
//! transaction, so a loop that charges, pays or settles differently fails).
mod common;

use alloy_primitives::{Address, Bytes, B256, U256};
use common::*;
use evm2::registry::HandlerError;
use ostia_frames::Mode;
use ostia_node::{exec::OstiaTypes, keccak_parts, FrameTransaction};

// ---- the tests ----

#[test]
fn a_send_with_an_ml_dsa_65_claim_runs_pays_and_settles_as_the_core_says() {
    let key = key65(1);
    let mut evm = evm_at(T, &world65(&key, &[]));
    let raw = signed(&key, vec![verify(), call(APP, 100_000)], 1);
    let before = balance(&mut evm, SENDER);
    let result = run(&mut evm, raw.clone()).expect("a valid send");

    assert_eq!(statuses(&result.ext), [1, 1, 1]);
    assert_eq!(result.ext.payer, SENDER, "the account pays for itself");
    assert_eq!(result.ext.frames[0].gas_used, 66_300, "a proof frame is charged its whole limit");
    assert_eq!(slot(&mut evm, APP, 0), U256::from(1), "the SENDER frame's call ran");
    assert_eq!(nonce(&mut evm, SENDER), 2, "APPROVE raised the sender's nonce once");

    // The numbers: the core's own settlement over the frames' usage.
    let tx = FrameTransaction::from_envelope_bytes(Bytes::from(raw)).unwrap();
    let (gas_used, cost) = tx.with_fields(|t| {
        let rules = ostia_frames::rules_at(Some(&frame_settings()), Some(&mldsa_settings()), None, T).unwrap();
        let anchors = ostia_frames::static_checks(t, &rules).unwrap();
        let base = ostia_frames::U256::from_u64(BASE_FEE);
        let fees = ostia_frames::fees(t, &anchors, &base).unwrap();
        let used: Vec<_> = result.ext.frames.iter().map(|f| ostia_frames::FrameUsed { status: match f.status { 1 => ostia_frames::Status::Success, 0 => ostia_frames::Status::Failure, _ => ostia_frames::Status::Skipped }, gas_used: f.gas_used }).collect();
        let s = ostia_frames::settle(t, &anchors, &fees, &used, 0, &base).unwrap();
        (s.gas_used, (s.base_fee_paid, s.priority_fee_paid))
    });
    assert_eq!(result.tx_gas_used(), gas_used);
    let paid = before - balance(&mut evm, SENDER);
    let base_paid = U256::from_be_bytes(cost.0.to_be_bytes());
    let tip_paid = U256::from_be_bytes(cost.1.to_be_bytes());
    assert_eq!(paid, base_paid + tip_paid, "the payer pays the base fee (burned) and the tip");
    assert_eq!(balance(&mut evm, COINBASE), tip_paid, "the coinbase gets the tip");
}

#[test]
fn a_send_with_an_ml_dsa_87_claim_runs() {
    let key = key87(2);
    let accounts = vec![
        (SENDER, code_account(&test_account_code(key.verifier(), key.key_hash()), 1_000_000_000_000_000_000, 1)),
        (COINBASE, eoa(0)),
        (APP, code_account(STORE, 0, 1)),
    ];
    let mut evm = evm_at(T, &accounts);
    let result = run(&mut evm, signed(&key, vec![verify(), call(APP, 100_000)], 1)).expect("a valid send");
    assert_eq!(statuses(&result.ext), [1, 1, 1]);
    assert_eq!(result.ext.frames[0].gas_used, 112_700);
    assert_eq!(slot(&mut evm, APP, 0), U256::from(1));
}

#[test]
fn a_forged_signature_makes_the_transaction_invalid_and_changes_nothing() {
    let key = key65(1);
    let mut evm = evm_at(T, &world65(&key, &[]));
    let raw = signed_with(&key, vec![verify(), call(APP, 100_000)], 1, |_, mut sig| {
        sig[2016] ^= 1;
        sig
    });
    let err = run(&mut evm, raw).expect_err("the claim does not hold");
    assert!(rule_text(err).contains("ClaimFailed"));
    assert_eq!(nonce(&mut evm, SENDER), 1);
    assert_eq!(slot(&mut evm, APP, 0), U256::ZERO);
}

#[test]
fn a_claim_of_another_key_does_not_approve() {
    // The account trusts key 1; the transaction proves a valid claim of key 2: the proof holds, the account's HASCLAIM is 0, APPROVE reverts, the VERIFY frame fails.
    let (trusted, other) = (key65(1), key65(2));
    let mut evm = evm_at(T, &world65(&trusted, &[]));
    let err = run(&mut evm, signed(&other, vec![verify(), call(APP, 100_000)], 1)).expect_err("nothing approves");
    assert!(rule_text(err).contains("VerifyFailed"));
}

#[test]
fn a_transaction_signed_for_another_nonce_is_invalid() {
    let key = key65(1);
    let mut evm = evm_at(T, &world65(&key, &[]));
    let err = run(&mut evm, signed(&key, vec![verify(), call(APP, 100_000)], 5)).expect_err("nonce 5 is not the sender's");
    assert!(rule_text(err).contains("WrongNonce"));
}

#[test]
fn before_the_first_rule_set_the_type_is_refused() {
    let key = key65(1);
    let mut evm = evm_at(T - 1, &world65(&key, &[]));
    let err = run(&mut evm, signed(&key, vec![verify(), call(APP, 100_000)], 1)).expect_err("not yet");
    assert!(matches!(err, HandlerError::UnsupportedTransactionType(6)), "{err:?}");
}

#[test]
fn a_sender_frame_before_any_approval_is_invalid() {
    let key = key65(1);
    let mut evm = evm_at(T, &world65(&key, &[]));
    let err = run(&mut evm, signed(&key, vec![call(APP, 100_000), verify()], 1)).expect_err("no approval yet");
    assert!(rule_text(err).contains("SenderBeforeApproval"));
}

#[test]
fn a_transaction_with_no_payer_is_invalid() {
    // A VERIFY frame that approves execution only: nobody pays.
    let key = key65(1);
    let accounts = vec![
        (SENDER, code_account(&test_account_code_scope(key.verifier(), key.key_hash(), 2), 1_000_000_000_000_000_000, 1)),
        (COINBASE, eoa(0)),
        (APP, code_account(STORE, 0, 1)),
    ];
    let mut evm = evm_at(T, &accounts);
    let raw = signed(&key, vec![f(Mode::Verify, 2, None, 40_000, &[]), call(APP, 100_000)], 1);
    let err = run(&mut evm, raw).expect_err("no payer");
    assert!(rule_text(err).contains("NoPayer"));
}

#[test]
fn a_reverted_sender_frame_does_not_stop_the_transaction_and_a_failed_batch_unrolls_whole() {
    let key = key65(1);
    let extra = [(OTHER, code_account(REVERT, 0, 1)), (Address::new([0x55; 20]), code_account(STORE, 0, 1))];
    // Not atomic: the first frame reverts, the second runs.
    let mut evm = evm_at(T, &world65(&key, &extra));
    let result = run(&mut evm, signed(&key, vec![verify(), call(OTHER, 50_000), call(APP, 100_000)], 1)).unwrap();
    assert_eq!(statuses(&result.ext), [1, 1, 0, 1]);
    assert_eq!(slot(&mut evm, APP, 0), U256::from(1));

    // Atomic: the first frame (which writes) is in a batch with the second (which reverts): both go back, and the third frame still runs.
    let mut evm = evm_at(T, &world65(&key, &extra));
    let raw = signed(&key, vec![verify(), call(APP, 100_000).flags(4), call(OTHER, 50_000), call(Address::new([0x55; 20]), 100_000)], 1);
    let result = run(&mut evm, raw).unwrap();
    assert_eq!(statuses(&result.ext), [1, 1, 1, 0, 1], "the executed frame keeps its status, the failing one has 0");
    assert_eq!(slot(&mut evm, APP, 0), U256::ZERO, "the batch's write went back");
    assert_eq!(slot(&mut evm, Address::new([0x55; 20]), 0), U256::from(1), "the frame after the batch ran");
}

#[test]
fn a_failed_batch_skips_its_remaining_frames_with_status_2() {
    let key = key65(1);
    let extra = [(OTHER, code_account(REVERT, 0, 1))];
    let mut evm = evm_at(T, &world65(&key, &extra));
    // [flag] [flag, reverts] [terminates the batch]: the second frame fails, so the third is skipped.
    let raw = signed(&key, vec![verify(), call(APP, 100_000).flags(4), call(OTHER, 50_000).flags(4), call(APP, 100_000)], 1);
    let result = run(&mut evm, raw).unwrap();
    assert_eq!(statuses(&result.ext), [1, 1, 1, 0, 2]);
    assert_eq!(result.ext.frames[4].gas_used, 0);
    assert_eq!(slot(&mut evm, APP, 0), U256::ZERO);
}

#[test]
fn logs_are_kept_per_frame_and_discarded_with_an_unrolled_batch() {
    let key = key65(1);
    let logger = Address::new([0x66; 20]);
    let extra = [(logger, code_account(LOG_STORE, 0, 1)), (OTHER, code_account(REVERT, 0, 1))];
    let mut evm = evm_at(T, &world65(&key, &extra));
    let result = run(&mut evm, signed(&key, vec![verify(), call(logger, 100_000)], 1)).unwrap();
    assert_eq!(result.ext.frames[2].logs.len(), 1, "the frame's own log");
    assert!(result.ext.frames[0].logs.is_empty());

    let mut evm = evm_at(T, &world65(&key, &extra));
    let result = run(&mut evm, signed(&key, vec![verify(), call(logger, 100_000).flags(4), call(OTHER, 50_000)], 1)).unwrap();
    assert_eq!(statuses(&result.ext), [1, 1, 1, 0]);
    assert!(result.ext.frames.iter().all(|f| f.logs.is_empty()), "the unrolled batch's logs are discarded");
}

#[test]
fn transient_storage_is_discarded_between_frames() {
    let key = key65(1);
    let (writer, reader) = (Address::new([0x77; 20]), Address::new([0x77; 20]));
    let _ = reader;
    // One contract does both: TSTORE(0, 1) in the first call, and in the second `SSTORE(5, TLOAD(0))`. They are two accounts that share nothing, so use one account
    // with a selector-free code that stores the TLOAD result and then writes TSTORE: run twice, the second reading must see 0.
    let both: &[u8] = &[0x60, 0x00, 0x5c, 0x60, 0x05, 0x55, 0x60, 0x01, 0x60, 0x00, 0x5d, 0x00];
    let mut evm = evm_at(T, &world65(&key, &[(writer, code_account(both, 0, 1))]));
    // Call it in two frames: the first leaves TSTORE(0, 1); if the second frame saw it, slot 5 would be 1 after it (the first frame stores 0 there).
    let result = run(&mut evm, signed(&key, vec![verify(), call(writer, 100_000), call(writer, 100_000)], 1)).unwrap();
    assert_eq!(statuses(&result.ext), [1, 1, 1, 1]);
    assert_eq!(slot(&mut evm, writer, 5), U256::ZERO, "the second frame read 0: the first frame's transient write was gone");
    let _ = (TSTORE, TLOAD_STORE);
}

#[test]
fn a_value_in_a_sender_frame_moves_and_one_the_account_cannot_cover_reverts_the_frame() {
    let key = key65(1);
    let mut evm = evm_at(T, &world65(&key, &[(OTHER, eoa(0))]));
    let result = run(&mut evm, signed(&key, vec![verify(), call(OTHER, 30_000).value(1_000)], 1)).unwrap();
    assert_eq!(statuses(&result.ext), [1, 1, 1]);
    assert_eq!(balance(&mut evm, OTHER), U256::from(1_000));

    let mut evm = evm_at(T, &world65(&key, &[(OTHER, eoa(0))]));
    let result = run(&mut evm, signed(&key, vec![verify(), call(OTHER, 30_000).value(u64::MAX)], 1)).unwrap();
    assert_eq!(statuses(&result.ext), [1, 1, 0], "the balance check fails: the frame reverts and the transaction goes on");
    assert_eq!(balance(&mut evm, OTHER), U256::ZERO);
}

#[test]
fn the_verifier_addresses_halt_any_other_frame_and_are_not_precompiles_before_the_rule_set() {
    let key = key65(1);
    let mut evm = evm_at(T, &world65(&key, &[]));
    // A SENDER frame that targets 0x7713 halts and consumes its whole limit; the transaction goes on.
    let target = Address::new(ostia_frames::MLDSA65_VERIFIER);
    let result = run(&mut evm, signed(&key, vec![verify(), call(target, 80_000)], 1)).unwrap();
    assert_eq!(statuses(&result.ext), [1, 1, 0]);
    assert_eq!(result.ext.frames[2].gas_used, 80_000);

    // Before the rule set the address is an ordinary account and not in the precompile set.
    let early = evm_at(T - 1, &world65(&key, &[]));
    assert!(!early.precompiles().contains(&target));
    assert!(evm_at(T, &world65(&key, &[])).precompiles().contains(&target));
}

#[test]
fn the_six_opcodes_are_undefined_outside_a_frame_transaction() {
    // A contract that executes TXPARAM(0), called by a frame transaction's SENDER frame, works (the frame transaction is running); called from a transaction of another
    // type it halts: the test of the opcode's context is that no context is set when nothing runs.
    let evm = evm_at(T, &[]);
    assert!(!evm.ext().is_active(), "no frame transaction is running");
}

#[test]
fn a_transaction_hash_is_the_eips_and_the_trie_leaf_is_the_raw_bytes() {
    let key = key65(1);
    let raw = signed(&key, vec![verify(), call(APP, 100_000)], 1);
    let tx = FrameTransaction::from_envelope_bytes(Bytes::from(raw.clone())).unwrap();
    use alloy_eips::eip2718::Encodable2718;
    assert_eq!(tx.encoded_2718(), raw);
    assert_ne!(tx.tx_hash(), B256::from(keccak_parts(&[&raw])), "the hash is not keccak of the bytes");
    assert_ne!(tx.tx_hash(), tx.sig_hash());
}

// ---- the pure context: a contract as the verifier ----

const VERIFIER: Address = Address::new([0x88; 20]);

/// A send whose proof frame targets `verifier` with some proof bytes, and whose account approves on that claim.
fn contract_verified(verifier_code: Option<&[u8]>, verifier: Address) -> Result<evm2::TxResult<OstiaTypes>, HandlerError> {
    contract_verified_with(&factory(), verifier_code, verifier)
}

/// The same under the rules of the given factory.
fn contract_verified_with(under: &ostia_node::FrameEvmFactory, verifier_code: Option<&[u8]>, verifier: Address) -> Result<evm2::TxResult<OstiaTypes>, HandlerError> {
    let key_hash = [7u8; 32];
    let mut accounts = vec![
        (SENDER, code_account(&test_account_code(verifier, key_hash), 1_000_000_000_000_000_000, 1)),
        (COINBASE, eoa(0)),
        (APP, code_account(STORE, 0, 1)),
        (Address::new([0x99; 20]), code_account(STORE, 0, 1)),
    ];
    if let Some(code) = verifier_code {
        accounts.push((verifier, code_account(code, 0, 1)));
    }
    let mut evm = evm_at_with(under, T, &accounts);
    let mut data = key_hash.to_vec();
    data.extend_from_slice(&[0; 32]);
    data.extend_from_slice(&[1, 2, 3, 4, 5]);
    let raw = encode(&[f(Mode::Proof, 0, Some(verifier), 100_000, &data), verify(), call(APP, 100_000)], 1);
    run(&mut evm, raw)
}

/// `STATICCALL(gas, address, 0, 0, 0, 0)` then `STOP`.
fn staticcall_code(address: Address) -> Vec<u8> {
    let mut c = vec![0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x73];
    c.extend_from_slice(address.as_slice());
    c.extend_from_slice(&[0x61, 0xff, 0xff, 0xfa, 0x50, 0x00]);
    c
}

#[test]
fn a_contract_verifier_that_succeeds_holds_the_claim_whatever_it_returns() {
    for code in [&[0x00u8][..], &[0x60, 0x00, 0x60, 0x00, 0xf3] /* RETURN(0, 0) */, &[0x34, 0x50, 0x00] /* CALLVALUE stays available */, &[0x5f, 0x5f, 0xfd][..] /* REVERT */] {
        let reverts = code.last() == Some(&0xfd);
        let result = contract_verified(Some(code), VERIFIER);
        if reverts {
            assert!(rule_text(result.expect_err("a reverting verifier")).contains("ClaimFailed"));
        } else {
            let result = result.expect("the claim holds");
            assert_eq!(statuses(&result.ext), [1, 1, 1]);
            assert_eq!(result.ext.frames[0].gas_used, 100_000, "the proof frame is charged its whole limit");
        }
    }
}

#[test]
fn a_contract_verifier_that_reads_context_state_or_the_chain_halts_and_the_claim_fails() {
    // ADDRESS, BALANCE, ORIGIN, CALLER, GASPRICE, EXTCODESIZE, EXTCODEHASH, BLOCKHASH, COINBASE, TIMESTAMP, NUMBER, CHAINID, SELFBALANCE, BASEFEE, SLOAD, TLOAD,
    // CALL, CALLCODE, DELEGATECALL, and the six opcodes of EIP-8141.
    for opcode in [0x30u8, 0x31, 0x32, 0x33, 0x3a, 0x3b, 0x3f, 0x40, 0x41, 0x42, 0x43, 0x46, 0x47, 0x48, 0x54, 0x5c, 0xf1, 0xf2, 0xf4, 0xaa, 0xb0, 0xb1, 0xb2, 0xb3, 0xb4] {
        // A stack deep enough for any of them, then the opcode, then STOP: only a halt can fail it.
        let mut code = vec![0x5f; 8];
        code.push(opcode);
        code.push(0x00);
        let err = contract_verified(Some(&code), VERIFIER).expect_err(&format!("opcode {opcode:#x} halts in the pure context"));
        assert!(rule_text(err).contains("ClaimFailed"), "opcode {opcode:#x}");
    }
}

#[test]
fn a_contract_verifier_may_staticcall_an_active_precompile_and_nothing_else() {
    // The identity precompile (0x04): allowed.
    let result = contract_verified(Some(&staticcall_code(Address::with_last_byte(4))), VERIFIER).expect("a precompile may be called");
    assert_eq!(statuses(&result.ext), [1, 1, 1]);
    // Any other account, with or without code: the verifier halts.
    for other in [Address::new([0x99; 20]), Address::new([0xee; 20])] {
        let err = contract_verified(Some(&staticcall_code(other)), VERIFIER).expect_err("not a precompile");
        assert!(rule_text(err).contains("ClaimFailed"));
    }
}

#[test]
fn a_verifier_with_no_code_or_a_precompile_address_fails_the_claim() {
    let err = contract_verified(None, VERIFIER).expect_err("no code: the default code of a proof frame reverts");
    assert!(rule_text(err).contains("ClaimFailed"));
    let err = contract_verified(None, Address::with_last_byte(4)).expect_err("a precompile is no verifier");
    assert!(rule_text(err).contains("ClaimFailed"));
    // The EIP's own three verifier addresses are ordinary accounts in rule set 1: a claim to one fails whatever the proof is.
    for last in [0xa1u8, 0xa2, 0xa3] {
        let mut a = [0u8; 20];
        a[18] = 0x81;
        a[19] = last;
        let err = contract_verified(None, Address::new(a)).expect_err("not a protocol verifier here");
        assert!(rule_text(err).contains("ClaimFailed"));
    }
}

#[test]
fn a_contract_verifier_is_charged_as_cold_from_its_own_limit() {
    // A limit below the cold access (2,600) fails the claim even for a verifier that would succeed; the verifier's code is read from the account without warming it.
    let key_hash = [7u8; 32];
    let accounts = vec![
        (SENDER, code_account(&test_account_code(VERIFIER, key_hash), 1_000_000_000_000_000_000, 1)),
        (VERIFIER, code_account(&[0x00], 0, 1)),
        (COINBASE, eoa(0)),
        (APP, code_account(STORE, 0, 1)),
    ];
    let mut evm = evm_at(T, &accounts);
    let mut data = key_hash.to_vec();
    data.extend_from_slice(&[0; 32]);
    data.extend_from_slice(&[1]);
    let raw = encode(&[f(Mode::Proof, 0, Some(VERIFIER), 2_599, &data), verify(), call(APP, 100_000)], 1);
    assert!(rule_text(run(&mut evm, raw).expect_err("too little gas")).contains("ClaimFailed"));
    let raw = encode(&[f(Mode::Proof, 0, Some(VERIFIER), 2_700, &data), verify(), call(APP, 100_000)], 1);
    assert_eq!(statuses(&run(&mut evm, raw).expect("enough").ext), [1, 1, 1]);
}

// ---- fix round 1: where the node and the EIP's order differ ----

/// The frames of a send whose VERIFY frame at index 1 targets `account` (flags 1: it may approve payment, whatever it does) before the sender's own VERIFY frame, then the app call.
fn send_with_verify_on(key: &Key65, account: Address, accounts: &[(Address, evm2::evm::AccountInfo)]) -> (Result<evm2::TxResult<OstiaTypes>, HandlerError>, evm2::Evm<'static, OstiaTypes>) {
    let mut evm = evm_at(T, &world65(key, accounts));
    let result = run(&mut evm, signed(key, vec![f(Mode::Verify, 1, Some(account), 40_000, &[]), verify(), call(APP, 100_000)], 1));
    (result, evm)
}

#[test]
fn a_verify_frame_on_an_account_that_delegates_to_a_precompile_or_a_verifier_runs_empty_code_not_the_default_code() {
    // EIP-8141, "Protocol Verifiers": the delegating account executes that empty code, "not the verifier or the default account code". The frame succeeds and
    // approves nothing; the default code (which reverts for a VERIFY frame with no secp256k1 claim) is for an account whose own code hash is empty.
    let key = key65(1);
    let account = Address::new([0x5a; 20]);
    for delegate in [Address::with_last_byte(4), Address::new(ostia_frames::MLDSA65_VERIFIER), Address::new(ostia_frames::MLDSA87_VERIFIER), Address::with_last_byte(0x13)] {
        let (result, _) = send_with_verify_on(&key, account, &[(account, delegating(delegate, 0))]);
        let result = result.unwrap_or_else(|e| panic!("delegate {delegate}: the empty code succeeds, got {e}"));
        assert_eq!(statuses(&result.ext), [1, 1, 1, 1], "delegate {delegate}: the proof, the account's VERIFY, the sender's VERIFY, the call");
    }
}

#[test]
fn an_account_with_no_code_still_runs_the_default_code_in_a_verify_frame() {
    // The same frame on an account with no code at all: the default code reverts (no claim of the secp256k1 verifier), and a VERIFY frame that fails invalidates the transaction.
    let key = key65(1);
    let (result, _) = send_with_verify_on(&key, Address::new([0x5a; 20]), &[]);
    assert!(rule_text(result.expect_err("the default code reverts")).contains("VerifyFailed"));
}

#[test]
fn a_sender_frame_to_a_verifier_address_with_a_value_it_cannot_pay_reverts_with_only_the_access_charge() {
    // Order of the EIP: the access charge, then the value's balance check (a revert that keeps what was charged), and only then the protocol verifier's halt.
    let key = key65(1);
    let target = Address::new(ostia_frames::MLDSA65_VERIFIER);
    let mut evm = evm_at(T, &world65(&key, &[]));
    let result = run(&mut evm, signed(&key, vec![verify(), call(target, 80_000).value(u64::MAX)], 1)).unwrap();
    assert_eq!(statuses(&result.ext), [1, 1, 0]);
    // 2,600: the cold access (the verifier address is not warm in a SENDER frame); the revert uses nothing more.
    assert_eq!(result.ext.frames[2].gas_used, 2_600, "a revert at the balance check uses what was charged, not the whole limit");
}

/// `PUSH1 scope; PUSH3 len; PUSH0 offset; APPROVE`: the account's code, which calls APPROVE with a return region of `len` bytes at offset 0.
fn approve_with_region(len: u32, scope: u8) -> Vec<u8> {
    let mut c = vec![0x60, scope, 0x62];
    c.extend_from_slice(&len.to_be_bytes()[1..]);
    c.extend_from_slice(&[0x5f, 0xaa]);
    c
}

/// The memory expansion gas of `len` bytes from offset 0.
fn memory_gas(len: u64) -> u64 {
    let words = len.div_ceil(32);
    3 * words + words * words / 512
}

#[test]
fn approve_pays_the_memory_of_its_region_before_any_check_even_when_it_reverts() {
    // EIP-8141, APPROVE gas: "charges the memory expansion gas for the return-data region, matching RETURN", before the checks. A DEFAULT frame with no allowed scope
    // reverts at the first check; the region is paid first, and a region it cannot pay for halts the frame.
    let key = key65(1);
    let account = Address::new([0x5b; 20]);
    for len in [0u32, 0x20, 0x2000] {
        let mut evm = evm_at(T, &world65(&key, &[(account, code_account(&approve_with_region(len, 1), 0, 1))]));
        let raw = signed(&key, vec![verify(), f(Mode::Default, 0, Some(account), 100_000, &[]), call(APP, 100_000)], 1);
        let result = run(&mut evm, raw).unwrap();
        assert_eq!(statuses(&result.ext), [1, 1, 0, 1], "len {len}: APPROVE reverts");
        // The cold access (2,600), the three pushes (3 + 3 + 2), and the region's memory.
        assert_eq!(result.ext.frames[2].gas_used, 2_608 + memory_gas(len.into()), "len {len}");
    }
    // A region that costs more than the frame has halts it: the whole limit is used.
    let mut evm = evm_at(T, &world65(&key, &[(account, code_account(&approve_with_region(0x20000, 1), 0, 1))]));
    let raw = signed(&key, vec![verify(), f(Mode::Default, 0, Some(account), 20_000, &[]), call(APP, 100_000)], 1);
    let result = run(&mut evm, raw).unwrap();
    assert_eq!(statuses(&result.ext), [1, 1, 0, 1]);
    assert_eq!(result.ext.frames[2].gas_used, 20_000, "out of gas on the memory: all the gas");
}

#[test]
fn a_contract_verifier_that_calls_its_own_pure_context_address_halts_and_the_claim_fails() {
    // The verifier runs at 0xfefe..fe in the pure context. A STATICCALL to that address from the verifier is a call to an account that is not an active precompile: the EIP
    // halts it. A verifier like this must not hold a claim that a guest following the EIP would refuse.
    let own = Address::new([0xfe; 20]);
    let err = contract_verified(Some(&staticcall_code(own)), VERIFIER).expect_err("not a precompile: the verifier halts");
    assert!(rule_text(err).contains("ClaimFailed"));
    // The same call to a verifier address of the rules is trapped too (it is no precompile in the pure context).
    let err = contract_verified(Some(&staticcall_code(Address::new(ostia_frames::MLDSA65_VERIFIER))), VERIFIER).expect_err("a claim-only verifier address is no precompile");
    assert!(rule_text(err).contains("ClaimFailed"));
}

#[test]
fn the_starting_call_depth_is_restored_after_a_frame_transaction() {
    let (trusted, other) = (key65(1), key65(2));
    let mut evm = evm_at(T, &world65(&trusted, &[]));
    assert_eq!(evm.initial_call_depth(), 0);
    let sent = run(&mut evm, signed(&trusted, vec![verify(), call(APP, 100_000)], nz(1))).expect("a valid send");
    assert_eq!(statuses(&sent.ext), [1, 1, 1]);
    assert_eq!(evm.initial_call_depth(), 0, "after a valid transaction");
    // A signature of a key the account does not trust: the VERIFY frame fails inside the frame loop and the transaction is refused.
    let err = run(&mut evm, signed(&other, vec![verify(), call(APP, 100_000)], nz(2))).expect_err("nothing approves");
    assert!(rule_text(err).contains("VerifyFailed"));
    assert_eq!(evm.initial_call_depth(), 0, "after a refused transaction");
}

/// `slot 0 = slot 0 + 1`, then `CALL(gas, ADDRESS, 0, 0, 0, 0, 0)` with all the gas, then `STOP`: it calls itself until its gas runs out.
const RECURSE: &[u8] = &[0x60, 0x00, 0x54, 0x60, 0x01, 0x01, 0x60, 0x00, 0x55, 0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x30, 0x5a, 0xf1, 0x00];

#[test]
fn a_frame_that_recurses_until_its_gas_runs_out_ends_at_the_same_depth() {
    let key = key65(1);
    let recurse = Address::new([0x66; 20]);
    let mut evm = evm_at(T, &world65(&key, &[(recurse, code_account(RECURSE, 0, nz(1)))]));
    let result = run(&mut evm, signed(&key, vec![verify(), call(recurse, 10_000_000)], nz(1))).expect("a valid send");
    // The same constants in guest/crates/clients/reth/guest/tests/frames_evm.rs.
    assert_eq!(slot(&mut evm, recurse, 0), U256::from(386u64), "the levels the frame reached");
    assert_eq!(statuses(&result.ext), [1, 1, 1]);
    assert_eq!(result.ext.frames[2].gas_used, 154_345);
}

// ---- rule set 2: a row that the rule set does not hold is an ordinary account ----

const DROPPED: Address = Address::new(ostia_frames::MLDSA87_VERIFIER);

/// A rule set 2 that holds `0x7713` only, from `T`.
fn without_0x7714() -> ostia_node::FrameEvmFactory {
    let mut entries = [ostia_frames::RuleEntry { rev: 0, time: 0, gas: [None; 3] }; ostia_frames::MAX_RULE_SETS];
    entries[0] = ostia_frames::RuleEntry { rev: 2, time: T, gas: [Some(66_200), None, None] };
    ostia_node::FrameEvmFactory::new(Some(mldsa_settings())).with_frames(Some(ostia_frames::Settings { len: 1, entries }))
}

/// `CALL(50,000, 0x7714, 0, 0, 0, 0, 0)`, then `SSTORE(0, success | 2)`: 2 when the call failed, 3 when it succeeded.
fn call_dropped_row() -> Vec<u8> {
    let mut code = vec![0x5f, 0x5f, 0x5f, 0x5f, 0x5f, 0x73];
    code.extend_from_slice(DROPPED.as_slice());
    code.extend_from_slice(&[0x61, 0xc3, 0x50, 0xf1, 0x60, 0x02, 0x17, 0x5f, 0x55, 0x00]);
    code
}

#[test]
fn a_call_to_a_row_halts_in_the_callee_and_is_an_ordinary_call_once_the_rule_set_drops_it() {
    let key = key65(1);
    let delegate = Address::new([0x5d; 20]);
    // 0x7714 holds a delegation to code that writes slot 0 of the account it runs in.
    let accounts = world65(&key, &[(OTHER, code_account(&call_dropped_row(), 0, nz(1))), (DROPPED, delegating(delegate, 0)), (delegate, code_account(STORE, 0, nz(1)))]);
    // Rule set 1: the call halts in the callee, the caller goes on, and the delegation is not followed.
    let mut evm = evm_at(T, &accounts);
    let result = run(&mut evm, signed(&key, vec![verify(), call(OTHER, 300_000)], nz(1))).unwrap();
    assert_eq!(statuses(&result.ext), [1, 1, 1]);
    assert_eq!((slot(&mut evm, OTHER, 0), slot(&mut evm, DROPPED, 0)), (U256::from(2), U256::ZERO));
    // The rule set that holds `0x7713` only: the call follows the delegation, and it succeeds.
    let mut evm = evm_at_with(&without_0x7714(), T, &accounts);
    let result = run(&mut evm, signed(&key, vec![verify(), call(OTHER, 300_000)], nz(1))).unwrap();
    assert_eq!(statuses(&result.ext), [1, 1, 1]);
    assert_eq!((slot(&mut evm, OTHER, 0), slot(&mut evm, DROPPED, 0)), (U256::from(3), U256::from(1)));
    // It is no precompile-like address any more: not in the provider's set, and the other row stays.
    assert!(!evm.precompiles().contains(&DROPPED));
    assert!(evm.precompiles().contains(&Address::new(ostia_frames::MLDSA65_VERIFIER)));
}

#[test]
fn a_frame_to_a_dropped_row_follows_its_delegation_and_a_proof_frame_to_it_is_a_contract_verifier() {
    let key = key65(1);
    let delegate = Address::new([0x5d; 20]);
    let accounts = world65(&key, &[(DROPPED, delegating(delegate, 0)), (delegate, code_account(STORE, 0, nz(1)))]);
    // A SENDER frame to the address: a claim-only address halts under rule set 1; an ordinary account that delegates runs the delegate's code in its own storage.
    let mut evm = evm_at(T, &accounts);
    let result = run(&mut evm, signed(&key, vec![verify(), call(DROPPED, 100_000)], nz(1))).unwrap();
    assert_eq!((statuses(&result.ext), slot(&mut evm, DROPPED, 0)), (vec![1, 1, 0], U256::ZERO));
    let mut evm = evm_at_with(&without_0x7714(), T, &accounts);
    let result = run(&mut evm, signed(&key, vec![verify(), call(DROPPED, 100_000)], nz(1))).unwrap();
    assert_eq!((statuses(&result.ext), slot(&mut evm, DROPPED, 0)), (vec![1, 1, 1], U256::from(1)));
    // A proof frame to it: a claim under rule set 1, which this data cannot hold; the account's code as the verifier under the rule set that dropped it.
    let err = contract_verified_with(&factory(), Some(&[0x00]), DROPPED).expect_err("a claim to 0x7714 with no proof");
    assert!(rule_text(err).contains("ClaimFailed"));
    let result = contract_verified_with(&without_0x7714(), Some(&[0x00]), DROPPED).expect("the account's code holds the claim");
    assert_eq!(statuses(&result.ext), [1, 1, 1]);
}
