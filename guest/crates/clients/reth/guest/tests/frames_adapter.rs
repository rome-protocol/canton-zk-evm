// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The rules that live in the EVM (the design's AR rows), each by the state and the gas it leaves. The expected gas of every frame is
//! written out from Osaka's schedule (a warm account access 100, a cold one 2,600, a cold SSTORE of a fresh slot 22,100, and so on),
//! not read from the code under test. The account that sends is the test one that approves without a claim, so that the figures are
//! those of the frames and not of an ML-DSA proof.

mod common;
use alloy_primitives::{Address, U256};
use common::*;
use ostia_frames::Mode;
use revm::{context::TxEnv, context_interface::result::ExecutionResult, primitives::TxKind};

const SENDER: u8 = 0x51;
const VERIFY_USED: u64 = ENTRY + 16; // the sender's warm access, then PUSH1 PUSH1 TXPARAM FRAMEPARAM PUSH1 PUSH1 APPROVE

fn verify() -> F {
    F::new(Mode::Verify, 3, None, 20_000, &[])
}

fn call(a: u8, limit: u64) -> F {
    F::call(addr(a), limit)
}

fn tx(frames: Vec<F>) -> Tx {
    let mut all = vec![verify()];
    all.extend(frames);
    Tx::new(addr(SENDER), 1, all)
}

fn used(out: &guest_reth::frame::run::FrameOutcome) -> Vec<(u8, u64)> {
    out.receipt.frames.iter().map(|f| (f.status, f.gas_used)).collect()
}

fn word(a: Address) -> U256 {
    U256::from_be_slice(a.as_slice())
}

#[test]
fn the_verify_frame_of_the_test_account_costs_what_its_instructions_cost() {
    let mut c = plain_chain();
    let out = c.run(&tx(vec![])).unwrap();
    assert_eq!(used(&out), vec![(1, VERIFY_USED)]);
}

// ---- AR4: ORIGIN ----

#[test]
fn origin_is_the_frames_caller_the_sender_in_a_sender_frame_and_the_entry_point_in_a_default_frame() {
    let mut c = plain_chain();
    let code = Asm::new().op(ORIGIN).store(0).op(STOP).code();
    c.account(addr(0x61), 1, 0, &code);
    c.account(addr(0x62), 1, 0, &code);
    let t = tx(vec![call(0x61, 50_000), F::new(Mode::Default, 0, Some(addr(0x62)), 50_000, &[])]);
    c.run(&t).unwrap();
    assert_eq!(c.storage(addr(0x61), 0), word(addr(SENDER)));
    assert_eq!(c.storage(addr(0x62), 0), U256::from(0xaa));
}

// ---- AR5: transient storage ----

#[test]
fn transient_storage_does_not_cross_frames() {
    let mut c = plain_chain();
    c.account(addr(0x61), 1, 0, &Asm::new().p1(9).p1(7).op(TSTORE).op(STOP).code());
    c.account(addr(0x62), 1, 0, &Asm::new().p1(7).op(TLOAD).store(0).op(STOP).code());
    // Within one frame the value is there.
    c.account(addr(0x63), 1, 0, &Asm::new().p1(9).p1(7).op(TSTORE).p1(7).op(TLOAD).store(1).op(STOP).code());
    // The frame that wrote it, called again, finds nothing either.
    c.run(&tx(vec![call(0x61, 50_000), call(0x62, 50_000), call(0x63, 50_000)])).unwrap();
    assert_eq!(c.storage(addr(0x62), 0), U256::ZERO);
    assert_eq!(c.storage(addr(0x63), 1), U256::from(9));
}

// ---- AR9 and AR17: value, and the new-account charge ----

#[test]
fn value_to_a_dead_account_is_charged_as_a_new_account_and_to_a_live_one_it_is_not() {
    let mut c = plain_chain();
    c.account(addr(0x61), 1, 0, &[]); // alive: nonce 1
    let t = tx(vec![
        F::call(addr(0x70), 100_000).with_value(1), // dead: does not exist
        F::call(addr(0x61), 100_000).with_value(1), // alive
        F::call(addr(0x71), 100_000),              // dead, but no value: nothing to charge
    ]);
    let out = c.run(&t).unwrap();
    assert_eq!(used(&out), vec![(1, VERIFY_USED), (1, COLD + 25_000), (1, COLD), (1, COLD)]);
    assert_eq!(c.balance(addr(0x70)), U256::from(1));
    assert_eq!(c.balance(addr(0x61)), U256::from(1));
}

#[test]
fn a_frame_that_cannot_pay_the_new_account_charge_halts_and_moves_no_value() {
    let mut c = plain_chain();
    let out = c.run(&tx(vec![F::call(addr(0x70), 27_000).with_value(1)])).unwrap();
    assert_eq!(used(&out)[1], (0, 27_000));
    assert_eq!(c.balance(addr(0x70)), U256::ZERO);
}

#[test]
fn a_frame_whose_value_the_sender_cannot_cover_reverts_having_paid_only_the_access_and_the_transaction_goes_on() {
    let mut c = plain_chain();
    c.account(addr(0x61), 1, 0, &sstore(0, 5));
    let out = c.run(&tx(vec![F::call(addr(0x70), 100_000).with_value(u64::MAX), call(0x61, 50_000)])).unwrap();
    assert_eq!(used(&out)[1], (0, COLD));
    assert_eq!(c.balance(addr(0x70)), U256::ZERO);
    assert_eq!(c.storage(addr(0x61), 0), U256::from(5), "the next frame ran");
}

// ---- AR11: access sets ----

#[test]
fn a_frame_targets_cost_is_charged_cold_then_warm_and_the_coinbase_is_warm_from_the_start() {
    let mut c = plain_chain();
    c.account(addr(0x61), 1, 0, &[STOP]);
    let coinbase = COINBASE.0 .0[0];
    let _ = coinbase;
    let t = tx(vec![call(0x61, 10_000), call(0x61, 10_000), F::call(COINBASE, 10_000)]);
    let out = c.run(&t).unwrap();
    assert_eq!(used(&out), vec![(1, VERIFY_USED), (1, COLD), (1, ENTRY), (1, ENTRY)]);
}

#[test]
fn a_reverted_frame_takes_its_warm_accesses_with_it() {
    let mut c = plain_chain();
    let revert = Asm::new().p1(0).p1(0).op(REVERT).code();
    c.account(addr(0x61), 1, 0, &revert);
    let out = c.run(&tx(vec![call(0x61, 10_000), call(0x61, 10_000)])).unwrap();
    // A revert keeps the unused gas: the access and the two pushes. The second frame finds the account cold again.
    assert_eq!(used(&out), vec![(1, VERIFY_USED), (0, COLD + 6), (0, COLD + 6)]);
}

// ---- AR19: gas pools ----

#[test]
fn a_halt_consumes_the_frames_whole_limit_and_a_revert_does_not() {
    let mut c = plain_chain();
    c.account(addr(0x61), 1, 0, &[INVALID]);
    c.account(addr(0x62), 1, 0, &Asm::new().p1(0).p1(0).op(REVERT).code());
    let out = c.run(&tx(vec![call(0x61, 7_000), call(0x62, 7_000)])).unwrap();
    assert_eq!(used(&out)[1..], [(0, 7_000), (0, COLD + 6)]);
}

#[test]
fn a_frame_that_cannot_pay_its_entry_access_halts() {
    let mut c = plain_chain();
    c.account(addr(0x61), 1, 0, &[STOP]);
    let out = c.run(&tx(vec![call(0x61, COLD - 1)])).unwrap();
    assert_eq!(used(&out)[1], (0, COLD - 1));
}

// ---- AR12: GASPRICE ----

fn gas_price_of(max_fee: Option<u128>) -> U256 {
    let mut c = plain_chain();
    c.account(addr(0x61), 1, 0, &Asm::new().op(GASPRICE).store(0).op(STOP).code());
    let mut t = tx(vec![call(0x61, 50_000)]);
    if let Some(m) = max_fee {
        t.max_fee = m;
    }
    c.run(&t).unwrap();
    c.storage(addr(0x61), 0)
}

#[test]
fn gasprice_is_the_base_fee_and_the_tip_the_fees_allow() {
    // Fees that cover the whole tip: base fee 7 and tip 2.
    assert_eq!(gas_price_of(None), U256::from(9));
}

#[test]
fn gasprice_with_a_max_fee_that_covers_part_of_the_tip_rounds_down() {
    // max_gas is the transaction's reservation; the tip the fee leaves room for is max_fee - max_gas * base_fee, spread over max_gas.
    let t = tx(vec![call(0x61, 50_000)]);
    let max_gas = core_max_gas(&t);
    // Room for 1 wei over the gas at the base fee and three more: the tip is (max_gas + 3) / max_gas = 1.
    let g = gas_price_of(Some(max_gas as u128 * 7 + max_gas as u128 + 3));
    assert_eq!(g, U256::from(8));
    // Room for 5 wei: below max_gas, so the price is the base fee.
    assert_eq!(gas_price_of(Some(max_gas as u128 * 7 + 5)), U256::from(7));
}

fn core_max_gas(t: &Tx) -> u64 {
    let raw = t.encode();
    let d = ostia_frames::decode(&raw).unwrap();
    ostia_frames::anchors(&d, &ostia_frames::Rules { entry: frame_settings().entries[0], mldsa: mldsa_settings(), slhdsa: None }).unwrap().max_gas
}

// ---- AR10: atomic batches ----

fn writer(slot: u8) -> Vec<u8> {
    // SSTORE(slot, 5), then a LOG0 with no data
    Asm::new().p1(5).store(slot).p1(0).p1(0).op(LOG0).op(STOP).code()
}

fn reverter() -> Vec<u8> {
    Asm::new().p1(0).p1(0).op(REVERT).code()
}

fn batch_chain() -> Chain {
    let mut c = plain_chain();
    c.account(addr(0x61), 1, 0, &writer(0));
    c.account(addr(0x62), 1, 0, &writer(0));
    c.account(addr(0x63), 1, 0, &reverter());
    c
}

#[test]
fn when_the_frame_that_ends_a_batch_fails_the_whole_batch_is_unrolled_with_its_logs() {
    let mut c = batch_chain();
    let t = tx(vec![call(0x61, 50_000).with_flags(0x4), call(0x62, 50_000).with_flags(0x4), call(0x63, 50_000)]);
    let out = c.run(&t).unwrap();
    assert_eq!(c.storage(addr(0x61), 0), U256::ZERO);
    assert_eq!(c.storage(addr(0x62), 0), U256::ZERO);
    let statuses: Vec<u8> = out.receipt.frames.iter().map(|f| f.status).collect();
    assert_eq!(statuses, vec![1, 1, 1, 0]);
    // The executed frames keep their gas, with empty logs.
    assert!(out.receipt.frames[1].gas_used > COLD && out.receipt.frames[2].gas_used > COLD);
    assert!(out.receipt.frames.iter().all(|f| f.log_count == 0));
    assert!(out.receipt.logs.is_empty());
}

#[test]
fn when_a_frame_of_a_batch_fails_the_rest_of_the_batch_is_skipped_with_status_2_and_no_gas() {
    let mut c = batch_chain();
    let t = tx(vec![call(0x63, 50_000).with_flags(0x4), call(0x61, 50_000).with_flags(0x4), call(0x62, 50_000)]);
    let out = c.run(&t).unwrap();
    let statuses: Vec<(u8, bool)> = out.receipt.frames.iter().map(|f| (f.status, f.gas_used == 0)).collect();
    assert_eq!(statuses, vec![(1, false), (0, false), (2, true), (2, true)]);
    assert_eq!(c.storage(addr(0x61), 0), U256::ZERO);
}

#[test]
fn a_failure_outside_a_batch_reverts_that_frame_only() {
    let mut c = batch_chain();
    let out = c.run(&tx(vec![call(0x61, 50_000), call(0x63, 50_000)])).unwrap();
    assert_eq!(c.storage(addr(0x61), 0), U256::from(5));
    assert_eq!(out.receipt.frames.iter().map(|f| f.status).collect::<Vec<_>>(), vec![1, 1, 0]);
    assert_eq!(out.receipt.logs.len(), 1, "the frame that held keeps its log");
    assert_eq!(out.receipt.frames[1].log_count, 1);
}

#[test]
fn a_batch_that_holds_keeps_its_state_and_logs_in_frame_order() {
    let mut c = batch_chain();
    c.account(addr(0x64), 1, 0, &sstore(0, 9));
    let out = c.run(&tx(vec![call(0x61, 50_000).with_flags(0x4), call(0x64, 50_000)])).unwrap();
    assert_eq!(c.storage(addr(0x61), 0), U256::from(5));
    assert_eq!(c.storage(addr(0x64), 0), U256::from(9));
    assert_eq!(out.receipt.logs.len(), 1);
    assert_eq!(out.receipt.logs[0].address, addr(0x61));
}

#[test]
fn the_refund_of_an_unrolled_batch_is_not_applied_but_that_of_a_frame_that_held_is() {
    // A frame that clears a slot earns the EIP-3529 refund of 4,800 (capped at a fifth of the gas used). In a batch that unrolls it is
    // as if it had not run: the refund counter goes back to its value at the batch's entry.
    let run = |batched: bool| {
        let mut c = batch_chain();
        c.account(addr(0x65), 1, 0, &Asm::new().p1(0).store(0).op(STOP).code());
        c.set_storage(addr(0x65), 0, 7);
        let clear = if batched { call(0x65, 50_000).with_flags(0x4) } else { call(0x65, 50_000) };
        c.run(&tx(vec![clear, call(0x63, 50_000)])).unwrap().gas_used
    };
    let (with_unroll, plain) = (run(true), run(false));
    let applied = 4_800.min(with_unroll / 5);
    assert_eq!(with_unroll - plain, applied);
}

// ---- AR39: the transaction's original values ----

#[test]
fn an_sstores_original_value_is_the_transactions_not_the_frames() {
    let mut c = plain_chain();
    // slot0 = slot0 + 1
    c.account(addr(0x61), 1, 0, &Asm::new().p1(0).op(SLOAD).p1(1).op(0x01).store(0).op(STOP).code());
    let out = c.run(&tx(vec![call(0x61, 60_000), call(0x61, 60_000)])).unwrap();
    // Second frame: warm access 100; PUSH1 3; SLOAD of a warm slot 100; PUSH1 3; ADD 3; PUSH1 3; and SSTORE of 1 -> 2 where the slot's
    // original value, at the start of the transaction, is 0: a dirty slot, 100. (With the frame's own original value, 1, it would be 2,900.)
    assert_eq!(used(&out)[2], (1, ENTRY + 3 + 100 + 3 + 3 + 3 + 100));
    assert_eq!(c.storage(addr(0x61), 0), U256::from(2));
}

// ---- AR18: delegated code ----

#[test]
fn a_delegated_target_is_charged_the_delegates_access_too_and_runs_the_delegates_code_on_its_own_storage() {
    let mut c = plain_chain();
    c.account(addr(0x61), 1, 0, &sstore(0, 5));
    c.delegated(addr(0x66), addr(0x61), 0);
    let out = c.run(&tx(vec![call(0x66, 60_000), call(0x66, 60_000)])).unwrap();
    // First: the account cold (2,600), the delegate cold (2,600), PUSH1 PUSH1 and a cold SSTORE of a fresh slot (22,100).
    // Second: both warm, and the same value written again (100).
    assert_eq!(used(&out)[1..], [(1, COLD + COLD + 6 + 22_100), (1, ENTRY + ENTRY + 6 + 100)]);
    assert_eq!(c.storage(addr(0x66), 0), U256::from(5));
    assert_eq!(c.storage(addr(0x61), 0), U256::ZERO);
}

// ---- AR1: the protocol verifiers' addresses ----

fn verifier65() -> Address {
    Level::L65.verifier()
}

#[test]
fn a_call_to_a_verifier_address_halts_in_the_callee_and_the_caller_goes_on() {
    let mut c = plain_chain();
    // CALL(gas 10,000, 0x7713, value 0, no data, no return) and store whether it failed.
    let code = Asm::new()
        .p1(0).p1(0).p1(0).p1(0).p1(0)
        .addr(verifier65())
        .p2(10_000)
        .op(CALL)
        .op(ISZERO)
        .store(0)
        .op(STOP)
        .code();
    c.account(addr(0x61), 1, 0, &code);
    let out = c.run(&tx(vec![call(0x61, 100_000)])).unwrap();
    assert_eq!(out.receipt.frames[1].status, 1);
    assert_eq!(c.storage(addr(0x61), 0), U256::from(1), "the call failed: 0 was pushed");
}

#[test]
fn a_verifier_address_is_not_warm_outside_a_proof_frame_and_a_precompile_is() {
    let mut c = plain_chain();
    // BALANCE of the verifier: cold, 2,600. BALANCE of a precompile (0x14, from time87): warm, 100.
    c.account(addr(0x61), 1, 0, &Asm::new().addr(verifier65()).op(BALANCE).op(POP).op(STOP).code());
    c.account(addr(0x62), 1, 0, &Asm::new().p1(0x14).op(BALANCE).op(POP).op(STOP).code());
    let out = c.run(&tx(vec![call(0x61, 50_000), call(0x62, 50_000)])).unwrap();
    // The app's cold access, PUSH20 (3), BALANCE (2,600 cold or 100 warm), POP (2).
    assert_eq!(used(&out)[1..], [(1, COLD + 3 + 2_600 + 2), (1, COLD + 3 + 100 + 2)]);
}

#[test]
fn a_frame_that_targets_a_verifier_address_halts() {
    let mut c = plain_chain();
    let out = c.run(&tx(vec![F::new(Mode::Sender, 0, Some(verifier65()), 30_000, &[1, 2, 3])])).unwrap();
    assert_eq!(used(&out)[1], (0, 30_000));
}

#[test]
fn a_delegation_to_a_verifier_address_resolves_to_empty_code() {
    let mut c = plain_chain();
    c.delegated(addr(0x66), verifier65(), 0);
    let out = c.run(&tx(vec![call(0x66, 30_000)])).unwrap();
    // The account cold, and the delegate (not warm: it is not a precompile) cold: 2,600 + 2,600, and nothing runs.
    assert_eq!(used(&out)[1], (1, COLD + COLD));
}

// ---- rule set 2: a row that the rule set does not hold is an ordinary account ----

fn verifier87() -> Address {
    Level::L87.verifier()
}

#[test]
fn a_call_to_a_row_halts_in_the_callee_and_is_an_ordinary_call_once_the_rule_set_drops_it() {
    // CALL(gas 50,000, 0x7714, value 0, no data, no return), then SSTORE(0, success | 2): 2 when the call failed, 3 when it succeeded.
    let code = Asm::new().p1(0).p1(0).p1(0).p1(0).p1(0).addr(verifier87()).p2(50_000).op(CALL).p1(2).op(0x17).store(0).op(STOP).code();
    let world = || {
        let mut c = plain_chain();
        c.account(addr(0x61), 1, 0, &code);
        // 0x7714 holds a delegation to code that writes slot 0 of the account it runs in.
        c.account(addr(0x62), 1, 0, &sstore(0, 5));
        c.delegated(verifier87(), addr(0x62), 0);
        c
    };
    // Rule set 1: the call halts in the callee, the caller goes on, and the delegation is not followed.
    let mut c = world();
    c.run(&tx(vec![call(0x61, 300_000)])).unwrap();
    assert_eq!((c.storage(addr(0x61), 0), c.storage(verifier87(), 0)), (U256::from(2), U256::ZERO));
    // The rule set that holds `0x7713` only: an ordinary call, which follows the delegation.
    let mut c = world();
    c.run_with(&factory_without_87(), T, &tx(vec![call(0x61, 300_000)]), 0).unwrap();
    assert_eq!((c.storage(addr(0x61), 0), c.storage(verifier87(), 0)), (U256::from(3), U256::from(5)));
}

#[test]
fn a_frame_to_a_dropped_row_follows_its_delegation() {
    let world = || {
        let mut c = plain_chain();
        c.account(addr(0x62), 1, 0, &sstore(0, 5));
        c.delegated(verifier87(), addr(0x62), 0);
        c
    };
    let frame = || F::new(Mode::Sender, 0, Some(verifier87()), 60_000, &[]);
    let mut c = world();
    let out = c.run(&tx(vec![frame()])).unwrap();
    assert_eq!((used(&out)[1], c.storage(verifier87(), 0)), ((0, 60_000), U256::ZERO), "claim-only under rule set 1");
    let mut c = world();
    let out = c.run_with(&factory_without_87(), T, &tx(vec![frame()]), 0).unwrap();
    assert_eq!((used(&out)[1], c.storage(verifier87(), 0)), ((1, COLD + COLD + 6 + 22_100), U256::from(5)));
}

fn call_env(to: Address, gas: u64) -> TxEnv {
    TxEnv {
        caller: addr(0x88),
        kind: TxKind::Call(to),
        gas_limit: gas,
        gas_price: 100,
        nonce: 0,
        chain_id: Some(CHAIN_ID),
        ..Default::default()
    }
}

#[test]
fn a_transaction_of_another_type_sent_to_a_verifier_address_fails_execution_and_uses_all_its_gas() {
    let mut c = Chain::new();
    c.account(addr(0x88), 0, 10u128.pow(18), &[]);
    let r = c.stock(T, call_env(verifier65(), 100_000));
    match r.result {
        ExecutionResult::Halt { ref gas, .. } => assert_eq!(gas.total_gas_spent(), 100_000),
        other => panic!("a halt, not {other:?}"),
    }
    // Before the rule set's time the address is an ordinary account: the call succeeds.
    let r = c.stock(T - 1, call_env(verifier65(), 100_000));
    assert!(r.result.is_success());
}

// ---- AR13: the six instructions ----

#[test]
fn the_six_instructions_halt_in_a_transaction_of_any_other_type() {
    for op in [APPROVE, TXPARAM, FRAMEDATALOAD, FRAMEDATACOPY, FRAMEPARAM, HASCLAIM] {
        let mut c = Chain::new();
        c.account(addr(0x88), 0, 10u128.pow(18), &[]);
        // Enough zeros on the stack for any of them.
        let code = Asm::new().p1(0).p1(0).p1(0).p1(0).op(op).op(STOP).code();
        c.account(addr(0x61), 1, 0, &code);
        for time in [T - 1, T] {
            let r = c.stock(time, call_env(addr(0x61), 100_000));
            assert!(matches!(r.result, ExecutionResult::Halt { .. }), "{op:#x} at {time}: {:?}", r.result);
        }
    }
}

#[test]
fn txparam_returns_each_defined_value_and_halts_on_the_others() {
    let mut c = plain_chain();
    let mut code = Asm::new();
    for p in [0u8, 1, 2, 3, 4, 7, 8, 9, 10, 11] {
        code = code.p1(p).op(TXPARAM).store(p);
    }
    c.account(addr(0x61), 1, 0, &code.op(STOP).code());
    for p in [5u8, 6, 12] {
        c.account(addr(0x70 + p), 1, 0, &Asm::new().p1(p).op(TXPARAM).op(STOP).code());
    }
    let t = tx(vec![call(0x61, 400_000), call(0x75, 30_000), call(0x76, 30_000), call(0x7c, 30_000)]);
    let sig = t.sig_hash();
    let out = c.run(&t).unwrap();
    let at = |c: &mut Chain, s| c.storage(addr(0x61), s);
    assert_eq!(at(&mut c, 0), U256::from(6));
    assert_eq!(at(&mut c, 1), U256::from(1));
    assert_eq!(at(&mut c, 2), word(addr(SENDER)));
    assert_eq!(at(&mut c, 3), U256::from(2));
    assert_eq!(at(&mut c, 4), U256::from(1_000_000_000_000u64));
    assert_eq!(at(&mut c, 7), U256::ZERO);
    assert_eq!(at(&mut c, 8), U256::from_be_bytes(sig));
    assert_eq!(at(&mut c, 9), U256::from(5));
    assert_eq!(at(&mut c, 10), U256::from(1), "the index of the frame that executes");
    assert_eq!(at(&mut c, 11), U256::ZERO);
    assert_eq!(out.receipt.frames.iter().map(|f| f.status).collect::<Vec<_>>(), vec![1, 1, 0, 0, 0]);
}

#[test]
fn frameparam_reads_each_frame_and_halts_for_the_current_or_a_later_frames_status_and_for_an_index_out_of_range() {
    let mut c = plain_chain();
    // From frame 1, read frame 0 (the VERIFY frame): target, limit, mode, flags, data length, status, allowed scope, atomic, value, state limit, gas used, state gas used.
    let mut code = Asm::new();
    for p in 0u8..=11 {
        code = code.p1(p).p1(0).op(FRAMEPARAM).store(p);
    }
    c.account(addr(0x61), 1, 0, &code.op(STOP).code());
    // Halts: the status of the frame that executes; and an index past the end.
    c.account(addr(0x62), 1, 0, &Asm::new().p1(5).p1(2).op(FRAMEPARAM).op(STOP).code());
    c.account(addr(0x63), 1, 0, &Asm::new().p1(0).p1(9).op(FRAMEPARAM).op(STOP).code());
    let out = c.run(&tx(vec![call(0x61, 400_000), call(0x62, 30_000), call(0x63, 30_000)])).unwrap();
    let at = |c: &mut Chain, s| c.storage(addr(0x61), s);
    assert_eq!(at(&mut c, 0), word(addr(SENDER)));
    assert_eq!(at(&mut c, 1), U256::from(20_000));
    assert_eq!(at(&mut c, 2), U256::from(1)); // VERIFY
    assert_eq!(at(&mut c, 3), U256::from(3));
    assert_eq!(at(&mut c, 4), U256::ZERO);
    assert_eq!(at(&mut c, 5), U256::from(1), "frame 0 succeeded");
    assert_eq!(at(&mut c, 6), U256::from(3));
    assert_eq!(at(&mut c, 7), U256::ZERO);
    assert_eq!(at(&mut c, 8), U256::ZERO);
    assert_eq!(at(&mut c, 9), U256::ZERO);
    assert_eq!(at(&mut c, 10), U256::from(VERIFY_USED));
    assert_eq!(at(&mut c, 11), U256::ZERO);
    assert_eq!(out.receipt.frames.iter().map(|f| f.status).collect::<Vec<_>>(), vec![1, 1, 0, 0]);
}

#[test]
fn framedata_reads_a_frames_data_as_calldata_does_and_not_a_proof_frames() {
    let mut c = plain_chain();
    let data: Vec<u8> = (1..=40).collect();
    // Frame 1 is a SENDER frame carrying 40 bytes; frame 2 reads it with FRAMEDATALOAD (past the end zero-fills) and FRAMEDATACOPY.
    let reader = Asm::new()
        .p1(1).p1(8).op(FRAMEDATALOAD).store(0) // bytes 8..40
        .p1(1).p1(32).op(FRAMEDATALOAD).store(1) // bytes 32..40, then zeros
        .p1(1).p1(40).p1(0).p1(0).op(FRAMEDATACOPY) // 40 bytes to memory 0
        .p1(0).op(MLOAD).store(2)
        .op(STOP)
        .code();
    c.account(addr(0x61), 1, 0, &[STOP]);
    c.account(addr(0x62), 1, 0, &reader);
    c.account(addr(0x63), 1, 0, &Asm::new().p1(0).p1(0).op(FRAMEDATALOAD).op(STOP).code());
    let t = tx(vec![F::new(Mode::Sender, 0, Some(addr(0x61)), 30_000, &data), call(0x62, 200_000), call(0x63, 30_000)]);
    let out = c.run(&t).unwrap();
    let mut w = [0u8; 32];
    w.copy_from_slice(&data[8..40]);
    assert_eq!(c.storage(addr(0x62), 0), U256::from_be_bytes(w));
    let mut w = [0u8; 32];
    w[..8].copy_from_slice(&data[32..40]);
    assert_eq!(c.storage(addr(0x62), 1), U256::from_be_bytes(w));
    let mut w = [0u8; 32];
    w.copy_from_slice(&data[..32]);
    assert_eq!(c.storage(addr(0x62), 2), U256::from_be_bytes(w));
    // Reading the VERIFY frame's data (frame 0, empty) is allowed: zeros.
    assert_eq!(out.receipt.frames.iter().map(|f| f.status).collect::<Vec<_>>(), vec![1, 1, 1, 1]);
}

#[test]
fn no_frame_reads_a_proof_frames_data() {
    let mut c = plain_chain();
    // A contract verifier that accepts anything, as the proof frame; the reader asks for that frame's data.
    c.account(addr(0x60), 1, 0, &[STOP]);
    c.account(addr(0x62), 1, 0, &Asm::new().p1(0).p1(0).op(FRAMEDATALOAD).op(STOP).code());
    let proof = F::new(Mode::Proof, 0, Some(addr(0x60)), 10_000, &[1u8; 64]);
    let t = Tx::new(addr(SENDER), 1, vec![proof, verify(), call(0x62, 30_000)]);
    let out = c.run(&t).unwrap();
    assert_eq!(out.receipt.frames.iter().map(|f| f.status).collect::<Vec<_>>(), vec![1, 1, 0]);
}

#[test]
fn hasclaim_is_whole_word_and_depends_only_on_the_claims() {
    let level = Level::L65;
    let pq = Pq::new(level, 1);
    let mut c = Chain::new();
    c.account(addr(SENDER), 1, 10u128.pow(18), &account_code(level, pq.key_hash()));
    // msg = the signature hash (TXPARAM 8), key = the key hash, verifier: the claim holds; a wrong key does not; a verifier with a high byte set does not.
    let key = pq.key_hash().0;
    let mut bad_key = key;
    bad_key[0] ^= 1;
    let mut high_verifier = [0u8; 32];
    high_verifier[0] = 1;
    high_verifier[30] = 0x77;
    high_verifier[31] = 0x13;
    let probe = |key: &[u8; 32], verifier: &[u8; 32], slot: u8| {
        Asm::new().p1(8).op(TXPARAM).p32(key).p32(verifier).op(HASCLAIM).store(slot)
    };
    let mut v65 = [0u8; 32];
    v65[30] = 0x77;
    v65[31] = 0x13;
    let code = probe(&key, &v65, 0)
        .0
        .into_iter()
        .chain(probe(&bad_key, &v65, 1).0)
        .chain(probe(&key, &high_verifier, 2).0)
        .chain([STOP])
        .collect::<Vec<u8>>();
    c.account(addr(0x61), 1, 0, &code);
    let mut t = Tx::new(addr(SENDER), 1, vec![proof_frame(level), F::verify(), F::call(addr(0x61), 200_000)]);
    sign(&mut t, &pq, 0);
    c.run(&t).unwrap();
    assert_eq!(c.storage(addr(0x61), 0), U256::from(1));
    assert_eq!(c.storage(addr(0x61), 1), U256::ZERO);
    assert_eq!(c.storage(addr(0x61), 2), U256::ZERO);
}

// ---- AR6: the approval context is journaled with the call frames ----

#[test]
fn approve_reached_through_a_nested_delegatecall_takes_effect_and_an_enclosing_revert_discards_it() {
    let delegate = |to: Address| Asm::new().p1(0).p1(0).p1(0).p1(0).addr(to).op(GAS).op(DELEGATECALL).op(POP);
    let mut c = Chain::new();
    c.account(addr(0x71), 1, 0, &approve_all());
    // 0x53 delegatecalls the helper that approves, and stops.
    c.account(addr(0x53), 1, 10u128.pow(18), &delegate(addr(0x71)).op(STOP).code());
    // 0x54 delegatecalls a helper that delegatecalls the approving one and then reverts: the approval is discarded with it.
    c.account(addr(0x72), 1, 0, &delegate(addr(0x71)).p1(0).p1(0).op(REVERT).code());
    c.account(addr(0x54), 1, 10u128.pow(18), &delegate(addr(0x72)).op(STOP).code());
    let ok = Tx::new(addr(0x53), 1, vec![F::verify()]);
    let out = c.run(&ok).unwrap();
    assert_eq!(out.receipt.payer, addr(0x53));
    let discarded = Tx::new(addr(0x54), 1, vec![F::verify()]);
    assert_eq!(c.run(&discarded).unwrap_err(), "NoPayer");
}

#[test]
fn a_state_write_in_a_verify_frame_halts_it() {
    let mut c = Chain::new();
    c.account(addr(0x53), 1, 10u128.pow(18), &Asm::new().p1(1).store(0).op(STOP).code());
    assert_eq!(c.run(&Tx::new(addr(0x53), 1, vec![F::verify()])).unwrap_err(), "VerifyFailed");
}

#[test]
fn a_sponsor_can_pay_for_a_sender_that_approves_execution() {
    let mut c = plain_chain();
    c.account(addr(0x55), 1, 10u128.pow(18), &approve_all());
    c.account(addr(0x61), 1, 0, &sstore(0, 5));
    let t = Tx::new(
        addr(SENDER),
        1,
        vec![F::new(Mode::Verify, 2, None, 20_000, &[]), F::new(Mode::Verify, 1, Some(addr(0x55)), 20_000, &[]), call(0x61, 50_000)],
    );
    let (sender_before, sponsor_before) = (c.balance(addr(SENDER)), c.balance(addr(0x55)));
    let out = c.run(&t).unwrap();
    assert_eq!(out.receipt.payer, addr(0x55));
    assert_eq!(c.balance(addr(SENDER)), sender_before, "the sender pays nothing");
    assert_eq!(sponsor_before - c.balance(addr(0x55)), U256::from(out.gas_used) * U256::from(BASE_FEE + 2));
    assert_eq!(c.nonce(addr(SENDER)), 2, "the sender's nonce is the one APPROVE with payment raises");
    assert_eq!(c.storage(addr(0x61), 0), U256::from(5));
}

// ---- AR22, AR23, AR24 ----

#[test]
fn an_account_with_no_code_returns_in_a_sender_or_default_frame_and_blobhash_is_zero() {
    let mut c = plain_chain();
    c.account(addr(0x61), 1, 0, &Asm::new().p1(0).op(BLOBHASH).store(0).op(STOP).code());
    let out = c.run(&tx(vec![call(0x62, 10_000), F::new(Mode::Default, 0, Some(addr(0x63)), 10_000, &[]), call(0x61, 50_000)])).unwrap();
    assert_eq!(used(&out)[1..3], [(1, COLD), (1, COLD)]);
    assert_eq!(c.storage(addr(0x61), 0), U256::ZERO);
}

#[test]
fn a_frame_transaction_after_a_transaction_with_blob_hashes_on_the_same_evm_sees_none() {
    use alloy_evm::{Evm, EvmFactory};
    use alloy_primitives::{Bytes, B256};
    use guest_reth::frame::FrameTransaction;
    use revm::{Database, DatabaseCommit};

    let mut c = plain_chain();
    let reader = Asm::new().p1(0).op(BLOBHASH).store(0).op(STOP).code();
    c.account(addr(0x61), 1, 0, &reader); // called by the blob transaction
    c.account(addr(0x62), 1, 0, &reader); // called by the frame transaction
    c.account(addr(0x52), 0, 10u128.pow(18), &[]);

    // One EVM for both, as the block executor has: nothing of the first transaction may reach the second.
    let mut evm = factory().create_evm(c.db.clone(), env_at(T));
    let mut hash = B256::repeat_byte(0xab);
    hash.0[0] = 1; // a versioned hash: version 1
    let blob_tx = TxEnv {
        tx_type: 3,
        caller: addr(0x52),
        kind: TxKind::Call(addr(0x61)),
        gas_limit: 100_000,
        gas_price: 100,
        gas_priority_fee: Some(1),
        nonce: 0,
        chain_id: Some(CHAIN_ID),
        blob_hashes: vec![hash],
        max_fee_per_blob_gas: 1,
        ..Default::default()
    };
    let r = evm.transact_raw(blob_tx).expect("the blob transaction runs");
    evm.db_mut().commit(r.state);
    assert_eq!(evm.db_mut().storage(addr(0x61), U256::ZERO).unwrap(), U256::from_be_slice(hash.as_slice()), "the blob transaction saw its own hash");

    let t = tx(vec![call(0x62, 50_000)]);
    let ftx = FrameTransaction::new(Bytes::from(t.encode()));
    let out = evm.transact_frame_tx(&ftx, t.sender, 0).expect("the frame transaction runs");
    evm.db_mut().commit(out.result.state.clone());
    assert_eq!(used(&out)[1].0, 1, "the reader ran");
    assert_eq!(evm.db_mut().storage(addr(0x62), U256::ZERO).unwrap(), U256::ZERO, "BLOBHASH(0) is 0 in a frame transaction (AR23)");
}

#[test]
fn the_transactions_hash_is_the_eips_and_not_the_hash_of_its_bytes() {
    use alloy_eips::Encodable2718;
    use guest_reth::frame::OstiaTx;
    let t = tx(vec![call(0x61, 10_000)]);
    let raw = t.encode();
    let ftx = guest_reth::frame::FrameTransaction::new(raw.clone().into());
    let ostia = OstiaTx::Frame(ftx);
    let eip = ostia.trie_hash();
    assert_ne!(eip, alloy_primitives::keccak256(&raw));
    let core = ostia_frames::tx_hash(&ostia_frames::decode(&raw).unwrap(), guest_reth::frame::tx::keccak_parts).unwrap();
    assert_eq!(eip.0, core);
}

// ---- the dispatch of a frame's target: precompiles, and the deploy frame ----

#[test]
fn a_frame_to_an_active_precompile_runs_it_as_a_call_would() {
    let mut c = plain_chain();
    // The identity precompile (0x04): warm from the start (100), and 15 + 3 per word for a 3-byte input.
    let out = c.run(&tx(vec![F::new(Mode::Sender, 0, Some(Address::with_last_byte(4)), 10_000, &[1, 2, 3])])).unwrap();
    assert_eq!(used(&out)[1], (1, ENTRY + 15 + 3));
}

/// Initcode that returns `runtime` as the account's code.
fn initcode(runtime: &[u8]) -> Vec<u8> {
    let len = runtime.len() as u8;
    let mut c = vec![0x60, len, 0x60, 0x0c, 0x60, 0x00, 0x39, 0x60, len, 0x60, 0x00, 0xf3];
    c.extend_from_slice(runtime);
    c
}

#[test]
fn a_deploy_frame_creates_the_sender_and_the_transaction_runs_with_nonce_0() {
    let mut c = Chain::new();
    // A factory that CREATE2s its calldata as initcode.
    let factory = Asm::new().op(0x36).p1(0).p1(0).op(0x37).p1(0).op(0x36).p1(0).p1(0).op(0xf5).op(POP).op(STOP).code();
    c.account(addr(0x80), 1, 0, &factory);
    let init = initcode(&approve_all());
    let sender = addr(0x80).create2(alloy_primitives::B256::ZERO, alloy_primitives::keccak256(&init));
    // The account to be has a balance and nothing else: it does not exist as a contract yet.
    c.account(sender, 0, 10u128.pow(18), &[]);
    let t = Tx::new(
        sender,
        0,
        vec![F::new(Mode::Default, 0, Some(addr(0x80)), 200_000, &init), F::new(Mode::Verify, 3, None, 20_000, &[])],
    );
    let out = c.run(&t).unwrap();
    assert_eq!(out.receipt.payer, sender);
    // The deploy gave the account nonce 1; APPROVE raised it to 2: the next transaction's nonce.
    assert_eq!(c.nonce(sender), 2);
}

// ---- AR39: the accounts created in the transaction span all its frames ----

fn exists(c: &mut Chain, a: Address) -> bool {
    use revm::Database;
    c.db.basic(a).unwrap().is_some_and(|i| i.nonce != 0 || !i.balance.is_zero() || i.code_hash != revm::primitives::KECCAK_EMPTY)
}

#[test]
fn a_contract_created_in_one_frame_and_destroyed_in_a_later_one_is_deleted_but_an_older_one_is_not() {
    let mut c = plain_chain();
    let factory = Asm::new().op(0x36).p1(0).p1(0).op(0x37).p1(0).op(0x36).p1(0).p1(0).op(0xf5).op(POP).op(STOP).code();
    c.account(addr(0x80), 1, 0, &factory);
    // The contract: SELFDESTRUCT to 0xee.
    let runtime = Asm::new().p1(0xee).op(SELFDESTRUCT).code();
    let init = initcode(&runtime);
    let young = addr(0x80).create2(alloy_primitives::B256::ZERO, alloy_primitives::keccak256(&init));
    // An older one: in the state before the transaction.
    c.account(addr(0x81), 1, 5, &runtime);
    let t = tx(vec![
        F::new(Mode::Default, 0, Some(addr(0x80)), 200_000, &init), // creates `young`
        F::call_to(young, 50_000),
        F::call(addr(0x81), 50_000),
    ]);
    c.run(&t).unwrap();
    assert!(!exists(&mut c, young), "created in this transaction, in an earlier frame: EIP-6780 lets it go");
    assert!(exists(&mut c, addr(0x81)), "created before: it stays, and its balance has moved");
    assert_eq!(c.balance(addr(0x81)), U256::ZERO);
    assert_eq!(c.balance(Address::with_last_byte(0xee)), U256::from(5));
}
