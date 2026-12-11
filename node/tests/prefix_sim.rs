// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The simulation of a validation prefix (EIP-8141, "Validation Trace Rules" and "Banned Opcodes") on an in-memory state: what each rule accepts and refuses, through the
//! node's own frame loop. The execution body is never simulated, and the simulation changes nothing.

mod common;

use alloy_consensus::transaction::Recovered;
use alloy_primitives::{Address, Bytes, B256, U256};
use common::*;
use evm2::{
    bytecode::Bytecode,
    evm::{AccountInfo, DbResult, DynDatabase, InMemoryDB},
    DatabaseError,
};
use ostia_frames::Mode;
use ostia_node::{
    exec::{
        validate::{simulate_prefix, PrefixPlan, SimError, TraceRules, TraceViolation, ValidationRule},
        OstiaEnvelope,
    },
    node::frame_pool::recognize_prefix,
    FrameTransaction,
};

const OTHER_CONTRACT: Address = Address::new([0x44; 20]);
/// A contract that does nothing.
const NOOP: Address = Address::new([0x45; 20]);
const FACTORY: Address = Address::new([0x5a; 20]);
const BALANCE: u64 = 1_000_000_000_000_000_000;

/// `APPROVE(0, 0, 3)`: approves execution and payment, unconditionally.
const APPROVE_ALL: &[u8] = &[0x60, 0x03, 0x60, 0x00, 0x60, 0x00, 0xaa];

/// An account whose code is `prefix` followed by `APPROVE(0, 0, 3)`.
fn approver(prefix: &[u8]) -> AccountInfo {
    let mut code = prefix.to_vec();
    code.extend_from_slice(APPROVE_ALL);
    code_account(&code, BALANCE, nz(1))
}

fn world(sender_code: AccountInfo, extra: &[(Address, AccountInfo)]) -> Vec<(Address, AccountInfo)> {
    let mut v = vec![(SENDER, sender_code), (COINBASE, eoa(0)), (APP, code_account(STORE, 0, nz(1))), (OTHER_CONTRACT, code_account(&[0x60, 0x00, 0x54, 0x50, 0x00], 0, nz(1))), (NOOP, code_account(&[0x00], 0, nz(1)))];
    v.extend_from_slice(extra);
    v
}

fn parse(raw: Vec<u8>) -> FrameTransaction {
    FrameTransaction::from_envelope_bytes(Bytes::from(raw)).unwrap()
}

/// The simulation of the transaction `raw` (from `sender`) over `accounts`, at block time `time`.
fn simulate_at(time: u64, accounts: &[(Address, AccountInfo)], raw: Vec<u8>) -> Result<(), SimError> {
    let tx = parse(raw);
    let prefix = tx.with_fields(recognize_prefix).expect("a recognized prefix");
    let plan = PrefixPlan { sender: tx.sender(), payer: prefix.payer, deploy: prefix.deploy_frame, expiry: prefix.expiry_frame, len: prefix.len, claims_verified: false };
    let mut evm = evm_at(time, accounts);
    simulate_prefix(&mut evm, &tx, plan).map(|_| ())
}

fn simulate(accounts: &[(Address, AccountInfo)], raw: Vec<u8>) -> Result<(), SimError> {
    simulate_at(T, accounts, raw)
}

/// A self-verify transaction from SENDER whose sender frame calls APP.
fn send() -> Vec<u8> {
    encode(&[verify(), call(APP, 100_000)], nz(1))
}

/// The refusal when the VERIFY frame fails: the text is the name of the core crate's rule.
fn verify_failed() -> Result<(), SimError> {
    Err(SimError::Prefix(format!("{:?}", ostia_frames::Error::VerifyFailed)))
}

/// The refusal when the prefix ends without approving the payer.
fn does_not_approve() -> Result<(), SimError> {
    Err(SimError::Prefix(ValidationRule::PrefixDoesNotApprove.to_string()))
}

fn violation(result: Result<(), SimError>) -> TraceViolation {
    match result {
        Err(SimError::Trace(v)) => v,
        other => panic!("expected a trace violation, got {other:?}"),
    }
}

/// `PUSH20 address`.
fn push20(address: Address) -> Vec<u8> {
    let mut v = vec![0x73];
    v.extend_from_slice(address.as_slice());
    v
}

// ---- what the prefix must do ----

#[test]
fn a_prefix_that_approves_is_accepted() {
    assert_eq!(simulate(&world(approver(&[]), &[]), send()), Ok(()));
}

#[test]
fn a_prefix_whose_verify_frame_reverts_or_never_approves_is_refused() {
    // REVERT(0, 0).
    let reverts = code_account(REVERT, BALANCE, nz(1));
    assert!(matches!(simulate(&world(reverts, &[]), send()), Err(SimError::Prefix(text)) if text.contains("VerifyFailed")));
    // STOP: succeeds without APPROVE.
    let stops = code_account(&[0x00], BALANCE, nz(1));
    assert_eq!(simulate(&world(stops, &[]), send()), does_not_approve());
}

#[test]
fn a_sender_with_no_code_and_no_deploy_frame_cannot_approve() {
    // A fresh sender, a deploy frame to any contract, a VERIFY frame for the sender with no code, a sponsor with a balance.
    let sponsor = Address::new([0x66; 20]);
    let fresh = Address::new([0x99; 20]);
    let raw = encode_from(
        fresh,
        &[f(Mode::Default, 0, Some(APP), 100_000, &[]), f(Mode::Verify, 2, None, 40_000, &[]), f(Mode::Verify, 1, Some(sponsor), 40_000, &[]), call(APP, 100_000)],
        nz(0),
        100_000_000_000,
    );
    let accounts = world(approver(&[]), &[(sponsor, approver(&[])), (fresh, eoa(0))]);
    // The deploy frame (to APP, which writes its own storage) breaks the trace rules, and the sender, with no code, could not approve in any case.
    assert!(matches!(simulate(&accounts, raw.clone()), Err(SimError::Trace(TraceViolation::WriteOutsideDeploy(0x55)))));
    // With a deploy frame that writes nothing, the sender's VERIFY frame still has no code to approve.
    let accounts = world(approver(&[]), &[(sponsor, approver(&[])), (fresh, eoa(0)), (APP, code_account(&[0x00], 0, nz(1)))]);
    assert_eq!(simulate(&accounts, raw), verify_failed(), "the sender has no code, so its VERIFY frame cannot approve");
}

#[test]
fn the_execution_body_is_not_simulated() {
    // The SENDER frame calls a contract that breaks every trace rule (SSTORE, TIMESTAMP, SELFDESTRUCT): it is outside the prefix.
    let evil = code_account(&[0x42, 0x50, 0x60, 0x01, 0x60, 0x00, 0x55, 0x60, 0x00, 0xff], 0, nz(1));
    let accounts = world(approver(&[]), &[(APP, evil)]);
    assert_eq!(simulate(&accounts, send()), Ok(()));
}

#[test]
fn a_simulation_changes_nothing() {
    let accounts = world(approver(&[]), &[]);
    let tx = parse(send());
    let prefix = tx.with_fields(recognize_prefix).unwrap();
    let plan = PrefixPlan { sender: SENDER, payer: prefix.payer, deploy: None, expiry: None, len: prefix.len, claims_verified: false };
    let mut evm = evm_at(T, &accounts);
    simulate_prefix(&mut evm, &tx, plan).unwrap();
    assert_eq!(nonce(&mut evm, SENDER), 1, "the sender's nonce is not raised");
    assert_eq!(balance(&mut evm, SENDER), U256::from(BALANCE), "nothing is collected");
    // The same EVM simulates it again.
    simulate_prefix(&mut evm, &tx, plan).unwrap();
}

// ---- banned opcodes (AR32) ----

#[test]
fn ar32_banned_opcode_each() {
    // Each opcode of the list with what it pops pushed first, then POP: (name, the opcode, the code).
    let cases: &[(&str, u8, &[u8])] = &[
        ("GASPRICE", 0x3a, &[0x3a, 0x50]),
        ("BLOCKHASH", 0x40, &[0x60, 0x00, 0x40, 0x50]),
        ("COINBASE", 0x41, &[0x41, 0x50]),
        ("TIMESTAMP", 0x42, &[0x42, 0x50]),
        ("NUMBER", 0x43, &[0x43, 0x50]),
        ("PREVRANDAO", 0x44, &[0x44, 0x50]),
        ("GASLIMIT", 0x45, &[0x45, 0x50]),
        ("BASEFEE", 0x48, &[0x48, 0x50]),
        ("BLOBBASEFEE", 0x4a, &[0x4a, 0x50]),
        ("SLOTNUM", 0x4b, &[0x4b, 0x50]),
        ("BALANCE", 0x31, &[0x60, 0x00, 0x31, 0x50]),
        ("SELFBALANCE", 0x47, &[0x47, 0x50]),
        ("GAS not before a call", 0x5a, &[0x5a, 0x50]),
        ("CREATE", 0xf0, &[0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0xf0, 0x50]),
        ("CREATE2", 0xf5, &[0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0xf5, 0x50]),
        ("INVALID", 0xfe, &[0xfe]),
        ("SELFDESTRUCT", 0xff, &[0x60, 0x00, 0xff]),
    ];
    for (name, opcode, code) in cases {
        assert_eq!(violation(simulate(&world(approver(code), &[]), send())), TraceViolation::BannedOpcode(*opcode), "{name}");
    }
}

#[test]
fn ar32_gas_before_a_call_and_timestamp_in_the_expiry_frame_are_the_exceptions() {
    // GAS immediately followed by STATICCALL (to a contract that does nothing, with empty arguments): the standard way to pass gas to a child call.
    let mut code = vec![0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x60, 0x00];
    code.extend(push20(NOOP));
    code.extend_from_slice(&[0x5a, 0xfa, 0x50]);
    assert_eq!(simulate(&world(approver(&code), &[]), send()), Ok(()));
    // TIMESTAMP in the expiry frame: the canonical runtime code at EXPIRY_VERIFIER reads it.
    let expiry_code: &[u8] = &[0x60, 0x08, 0x36, 0x14, 0x60, 0x0a, 0x57, 0x5f, 0x5f, 0xfd, 0x5b, 0x5f, 0x35, 0x60, 0xc0, 0x1c, 0x42, 0x11, 0x60, 0x16, 0x57, 0x00, 0x5b, 0x5f, 0x5f, 0xfd];
    let expiry_account = (Address::new(ostia_frames::EXPIRY_VERIFIER), code_account(expiry_code, 0, nz(1)));
    let with_expiry = |deadline: u64| {
        encode(&[f(Mode::Verify, 0, Some(Address::new(ostia_frames::EXPIRY_VERIFIER)), 20_000, &deadline.to_be_bytes()), verify(), call(APP, 100_000)], nz(1))
    };
    let accounts = world(approver(&[]), &[expiry_account]);
    assert_eq!(simulate(&accounts, with_expiry(T + 100)), Ok(()));
    assert_eq!(simulate(&accounts, with_expiry(T)), Ok(()), "a deadline at the block time has not passed");
    assert_eq!(simulate(&accounts, with_expiry(T - 1)), verify_failed(), "the expiry frame reverts after its deadline");
}

// ---- storage and state (AR32) ----

#[test]
fn ar32_the_senders_own_storage_may_be_read_and_nothing_else() {
    // SLOAD(0) in the sender's own code.
    assert_eq!(simulate(&world(approver(&[0x60, 0x00, 0x54, 0x50]), &[]), send()), Ok(()));
    // The sender calls a contract that reads storage: the storage read is the contract's own, outside the sender.
    let mut call_other = vec![0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x60, 0x00];
    call_other.extend(push20(OTHER_CONTRACT));
    call_other.extend_from_slice(&[0x61, 0xff, 0xff, 0xfa, 0x50]);
    assert_eq!(violation(simulate(&world(approver(&call_other), &[]), send())), TraceViolation::StorageOutsideSender(OTHER_CONTRACT), "ar32-sload-other-account");
    // The same contract reached by DELEGATECALL reads the sender's storage: allowed.
    let mut delegate = vec![0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x60, 0x00];
    delegate.extend(push20(OTHER_CONTRACT));
    delegate.extend_from_slice(&[0x61, 0xff, 0xff, 0xf4, 0x50]);
    assert_eq!(simulate(&world(approver(&delegate), &[]), send()), Ok(()));
}

#[test]
fn ar32_write_outside_deploy() {
    // SSTORE(0, 1) in a VERIFY frame.
    assert_eq!(violation(simulate(&world(approver(&[0x60, 0x01, 0x60, 0x00, 0x55]), &[]), send())), TraceViolation::WriteOutsideDeploy(0x55));
    // CALL with value.
    let mut call_value = vec![0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x60, 0x01];
    call_value.extend(push20(APP));
    call_value.extend_from_slice(&[0x61, 0xff, 0xff, 0xf1, 0x50]);
    assert_eq!(violation(simulate(&world(approver(&call_value), &[]), send())), TraceViolation::WriteOutsideDeploy(0xf1));
    // CALLCODE with value.
    let mut callcode_value = vec![0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x60, 0x01];
    callcode_value.extend(push20(APP));
    callcode_value.extend_from_slice(&[0x61, 0xff, 0xff, 0xf2, 0x50]);
    assert_eq!(violation(simulate(&world(approver(&callcode_value), &[]), send())), TraceViolation::WriteOutsideDeploy(0xf2));
}

#[test]
fn ar32_call_to_eoa() {
    let eoa_address = Address::new([0x31; 20]);
    let accounts = |code: &[u8]| world(approver(code), &[(eoa_address, eoa(5))]);
    let mut call_eoa = vec![0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x60, 0x00];
    call_eoa.extend(push20(eoa_address));
    call_eoa.extend_from_slice(&[0x61, 0xff, 0xff, 0xfa, 0x50]);
    assert_eq!(violation(simulate(&accounts(&call_eoa), send())), TraceViolation::CallTarget(eoa_address));
    // An account that does not exist at all is no contract either.
    let nobody = Address::new([0x32; 20]);
    let mut call_nobody = vec![0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x60, 0x00];
    call_nobody.extend(push20(nobody));
    call_nobody.extend_from_slice(&[0x61, 0xff, 0xff, 0xfa, 0x50]);
    assert_eq!(violation(simulate(&accounts(&call_nobody), send())), TraceViolation::CallTarget(nobody));
    // EXTCODESIZE of an EOA.
    let mut extcodesize = push20(eoa_address);
    extcodesize.extend_from_slice(&[0x3b, 0x50]);
    assert_eq!(violation(simulate(&accounts(&extcodesize), send())), TraceViolation::CallTarget(eoa_address));
    // EXTCODECOPY (size, offset and destination 0) and EXTCODEHASH of an EOA.
    let mut extcodecopy = vec![0x60, 0x00, 0x60, 0x00, 0x60, 0x00];
    extcodecopy.extend(push20(eoa_address));
    extcodecopy.push(0x3c);
    assert_eq!(violation(simulate(&accounts(&extcodecopy), send())), TraceViolation::CallTarget(eoa_address));
    let mut extcodehash = push20(eoa_address);
    extcodehash.extend_from_slice(&[0x3f, 0x50]);
    assert_eq!(violation(simulate(&accounts(&extcodehash), send())), TraceViolation::CallTarget(eoa_address));
    // A call to a precompile (identity, 0x04) and to the sender itself are allowed, and so is EXTCODESIZE of a contract.
    let mut call_identity = vec![0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x60, 0x04, 0x61, 0xff, 0xff, 0xfa, 0x50];
    assert_eq!(simulate(&accounts(&call_identity), send()), Ok(()));
    let mut extcodesize_app = push20(APP);
    extcodesize_app.extend_from_slice(&[0x3b, 0x50]);
    assert_eq!(simulate(&accounts(&extcodesize_app), send()), Ok(()));
    // A contract that is delegated (an EIP-7702 indicator) is refused.
    let delegated = Address::new([0x33; 20]);
    let with_delegated = world(approver(&{
        let mut c = push20(delegated);
        c.extend_from_slice(&[0x3b, 0x50]);
        c
    }), &[(delegated, delegating(APP, 0))]);
    assert_eq!(violation(simulate(&with_delegated, send())), TraceViolation::CallTarget(delegated));
}

// ---- the deploy frame (AR32) ----

/// The creation code of a contract whose runtime code is `APPROVE_ALL` (7 bytes): `PUSH7 runtime; PUSH1 0; MSTORE; PUSH1 7; PUSH1 25; RETURN`.
fn init_code() -> Vec<u8> {
    let mut c = vec![0x66];
    c.extend_from_slice(APPROVE_ALL);
    c.extend_from_slice(&[0x60, 0x00, 0x52, 0x60, 0x07, 0x60, 0x19, 0xf3]);
    assert_eq!(c.len(), 16);
    c
}

/// A factory whose code runs `creates` times `CREATE(0, mem[16..32], 16)` with the init code in memory.
fn factory_code(creates: usize) -> Vec<u8> {
    let mut c = vec![0x6f];
    c.extend(init_code());
    c.extend_from_slice(&[0x60, 0x00, 0x52]);
    for _ in 0..creates {
        c.extend_from_slice(&[0x60, 0x10, 0x60, 0x10, 0x60, 0x00, 0xf0, 0x50]);
    }
    c.push(0x00);
    c
}

fn factory(creates: usize) -> AccountInfo {
    code_account(&factory_code(creates), 0, nz(1))
}

fn deploy_send_at(sender: Address, nonce: u64) -> Vec<u8> {
    encode_from(sender, &[f(Mode::Default, 0, Some(FACTORY), 400_000, &[]), verify(), call(APP, 100_000)], nonce, 100_000_000_000)
}

fn deploy_send(sender: Address) -> Vec<u8> {
    deploy_send_at(sender, nz(0))
}

#[test]
fn a_deploy_frame_that_installs_code_at_the_sender_is_accepted() {
    // The first contract the factory creates is at CREATE(factory, nonce 1).
    let sender = FACTORY.create(1);
    let accounts = world(eoa(0), &[(FACTORY, factory(1)), (sender, eoa(u128::from(BALANCE)))]);
    assert_eq!(simulate(&accounts, deploy_send(sender)), Ok(()));
}

#[test]
fn ar32_deploy_installs_no_code() {
    let sender = FACTORY.create(1);
    // A factory that does nothing: the sender stays without code, and its VERIFY frame cannot approve.
    let nothing = code_account(&[0x00], 0, nz(1));
    let accounts = world(eoa(0), &[(FACTORY, nothing), (sender, eoa(u128::from(BALANCE)))]);
    assert_eq!(simulate(&accounts, deploy_send(sender)), verify_failed());
}

#[test]
fn ar32_a_deploy_frame_may_create_only_at_the_sender() {
    // Two contracts: the first at the sender (CREATE with the factory's nonce 1), the second (nonce 2) elsewhere.
    let sender = FACTORY.create(1);
    let accounts = world(eoa(0), &[(FACTORY, factory(2)), (sender, eoa(u128::from(BALANCE)))]);
    assert_eq!(violation(simulate(&accounts, deploy_send(sender))), TraceViolation::CreateElsewhere(FACTORY.create(2)));
    // A deploy frame that writes the factory's own storage is a write outside the sender's.
    let mut code = factory_code(1);
    assert_eq!(code.pop(), Some(0x00));
    code.extend_from_slice(&[0x60, 0x01, 0x60, 0x00, 0x55, 0x00]);
    let accounts = world(eoa(0), &[(FACTORY, code_account(&code, 0, nz(1))), (sender, eoa(u128::from(BALANCE)))]);
    assert_eq!(violation(simulate(&accounts, deploy_send(sender))), TraceViolation::WriteOutsideDeploy(0x55));
}

#[test]
fn ar32_create_in_a_verify_frame_is_banned_even_when_a_deploy_frame_exists() {
    let sender = FACTORY.create(1);
    let creator = {
        let mut c = vec![0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0xf0, 0x50];
        c.extend_from_slice(APPROVE_ALL);
        code_account(&c, BALANCE, nz(1))
    };
    let accounts = world(eoa(0), &[(FACTORY, factory(1)), (sender, creator)]);
    // The sender already has code, so the deploy frame's CREATE would collide; the VERIFY frame's own CREATE is the violation the pool sees first.
    let result = simulate(&accounts, deploy_send_at(sender, nz(1)));
    assert!(matches!(result, Err(SimError::Trace(_))), "{result:?}");
}

// ---- a frame of the prefix that fails, and the end of the run at the first violation ----

#[test]
fn a_deploy_frame_that_reverts_refuses_the_transaction() {
    // The sender already has code and approves; the deploy frame runs a contract that reverts. The loop used to go on past it.
    let reverter = Address::new([0x5b; 20]);
    let accounts = world(approver(&[]), &[(reverter, code_account(REVERT, 0, nz(1)))]);
    let raw = encode_from(SENDER, &[f(Mode::Default, 0, Some(reverter), 100_000, &[]), verify(), call(APP, 100_000)], nz(1), 100_000_000_000);
    assert!(matches!(simulate(&accounts, raw), Err(SimError::Prefix(text)) if text == "frame 0 of the validation prefix failed"));
}

#[test]
fn a_deploy_frame_that_runs_out_of_gas_refuses_the_transaction() {
    let accounts = world(approver(&[]), &[]);
    let raw = encode_from(SENDER, &[f(Mode::Default, 0, Some(NOOP), 1, &[]), verify(), call(APP, 100_000)], nz(1), 100_000_000_000);
    assert!(matches!(simulate(&accounts, raw), Err(SimError::Prefix(text)) if text == "frame 0 of the validation prefix failed"));
}

/// The inspector's own run of a transaction (what `simulate_prefix` wraps), so that the whole run's outcome can be read.
fn traced(accounts: &[(Address, AccountInfo)], raw: Vec<u8>) -> (bool, TraceRules) {
    let tx = parse(raw);
    let prefix = tx.with_fields(recognize_prefix).expect("a recognized prefix");
    let plan = PrefixPlan { sender: tx.sender(), payer: prefix.payer, deploy: prefix.deploy_frame, expiry: prefix.expiry_frame, len: prefix.len, claims_verified: false };
    let mut evm = evm_at(T, accounts);
    evm.ext_mut().begin_validation(plan.deploy.is_some(), plan.len, false);
    let mut rules = TraceRules::new(plan);
    let recovered = Recovered::new_unchecked(OstiaEnvelope::Frame(tx.clone()), plan.sender);
    let approved = evm.transact_with_inspector(&recovered, &mut rules).is_ok();
    evm.ext_mut().end_validation();
    (approved, rules)
}

#[test]
fn after_a_violation_in_a_child_call_the_frame_that_called_it_stops_too() {
    // The child breaks a rule (GASPRICE). Its caller, the sender's code, would go on to approve: it is halted at its next instruction, so no payer is ever set.
    let child = Address::new([0x46; 20]);
    let mut call_child = vec![0x60, 0x00, 0x60, 0x00, 0x60, 0x00, 0x60, 0x00];
    call_child.extend(push20(child));
    call_child.extend_from_slice(&[0x61, 0xff, 0xff, 0xfa, 0x50]);
    let accounts = world(approver(&call_child), &[(child, code_account(&[0x3a, 0x50, 0x00], 0, nz(1)))]);
    let (ran_to_the_end, rules) = traced(&accounts, send());
    assert_eq!(rules.violation, Some(TraceViolation::BannedOpcode(0x3a)));
    assert!(!ran_to_the_end, "the run stopped at the violation");
    // The same code with a child that breaks no rule approves.
    let accounts = world(approver(&call_child), &[(child, code_account(&[0x00], 0, nz(1)))]);
    let (ran_to_the_end, rules) = traced(&accounts, send());
    assert_eq!((ran_to_the_end, rules.violation), (true, None));
}

#[test]
fn a_call_made_after_a_violation_fails_and_the_prefix_never_approves() {
    // A violation, then (in the same frame, if it ran on) a call to a contract that would read the sender's storage: neither the call nor the read happens.
    let accounts = world(approver(&[0x3a, 0x50, 0x60, 0x07, 0x54, 0x50]), &[]);
    let (ran_to_the_end, rules) = traced(&accounts, send());
    assert_eq!(rules.violation, Some(TraceViolation::BannedOpcode(0x3a)));
    assert!(rules.storage_reads.is_empty(), "nothing after the violation ran: {:?}", rules.storage_reads);
    assert!(!ran_to_the_end);
}

/// A database that cannot read one account.
struct Flaky {
    inner: InMemoryDB,
    bad: Address,
}

impl DynDatabase for Flaky {
    fn get_account(&mut self, address: &Address) -> DbResult<Option<AccountInfo>> {
        if *address == self.bad {
            return Err(DatabaseError::new(std::io::Error::other("the disk is gone"), true));
        }
        DynDatabase::get_account(&mut self.inner, address)
    }
    fn get_code_by_hash(&mut self, code_hash: &B256) -> DbResult<Bytecode> {
        DynDatabase::get_code_by_hash(&mut self.inner, code_hash)
    }
    fn get_storage(&mut self, address: &Address, key: &U256) -> DbResult<U256> {
        DynDatabase::get_storage(&mut self.inner, address, key)
    }
    fn get_block_hash(&mut self, number: &U256) -> DbResult<B256> {
        DynDatabase::get_block_hash(&mut self.inner, number)
    }
}

#[test]
fn a_failure_to_read_the_state_is_an_error_of_the_node_and_no_refusal_of_the_transaction() {
    // The sender's code reads the code size of an account the database cannot read: the rules need that account, and the read fails.
    let bad = Address::new([0x47; 20]);
    let mut code = push20(bad);
    code.extend_from_slice(&[0x3b, 0x50]);
    let mut db = InMemoryDB::default();
    for (address, info) in world(approver(&code), &[]) {
        db.insert_account_info(&address, info);
    }
    let tx = parse(send());
    let prefix = tx.with_fields(recognize_prefix).unwrap();
    let plan = PrefixPlan { sender: SENDER, payer: prefix.payer, deploy: None, expiry: None, len: prefix.len, claims_verified: false };
    let mut evm = evm_over(&common::factory(), T, U256::from(BASE_FEE), Flaky { inner: db, bad });
    let result = simulate_prefix(&mut evm, &tx, plan);
    assert!(matches!(result, Err(SimError::Internal(_))), "{result:?}");
}

// ---- the claims, and what the prefix read ----

#[test]
fn a_simulation_told_that_the_claims_hold_does_not_run_the_verifiers_again() {
    let key = key65(1);
    let forged = signed_with(&key, vec![verify(), call(APP, 100_000)], nz(1), |_, mut sig| {
        sig[10] ^= 1;
        sig
    });
    let accounts = world65(&key, &[]);
    let run = |claims_verified: bool| {
        let tx = parse(forged.clone());
        let prefix = tx.with_fields(recognize_prefix).unwrap();
        let plan = PrefixPlan { sender: SENDER, payer: prefix.payer, deploy: None, expiry: None, len: prefix.len, claims_verified };
        simulate_prefix(&mut evm_at(T, &accounts), &tx, plan)
    };
    assert!(run(false).is_err(), "the simulation that checks the claims refuses the forged one");
    assert!(run(true).is_ok(), "the pool checked them before: the simulation charges the proof frame and runs the others");
}

#[test]
fn the_slots_of_the_senders_storage_that_the_prefix_read_are_reported_once_each() {
    // SLOAD(3), SLOAD(5), SLOAD(3).
    let code = [0x60, 0x03, 0x54, 0x50, 0x60, 0x05, 0x54, 0x50, 0x60, 0x03, 0x54, 0x50];
    let tx = parse(send());
    let prefix = tx.with_fields(recognize_prefix).unwrap();
    let plan = PrefixPlan { sender: SENDER, payer: prefix.payer, deploy: None, expiry: None, len: prefix.len, claims_verified: false };
    let report = simulate_prefix(&mut evm_at(T, &world(approver(&code), &[])), &tx, plan).expect("accepted");
    assert_eq!(report.storage_reads, vec![U256::from(3), U256::from(5)]);
}

// ---- the simulation ends at the last frame of the prefix, which must have approved the payer ----

/// `APPROVE(0, 0, scope)`.
fn approve(scope: u8) -> Vec<u8> {
    vec![0x60, scope, 0x60, 0x00, 0x60, 0x00, 0xaa]
}

/// A contract that breaks a trace rule at once (GASPRICE): if a frame that follows the prefix ran, the inspector would record it.
const MARKER: &[u8] = &[0x3a, 0x50, 0x00];

fn marker_account() -> (Address, AccountInfo) {
    (Address::new([0x48; 20]), code_account(MARKER, 0, nz(1)))
}

/// The refusal of `raw` over `accounts`, and what the inspector saw: no frame after the prefix may have run, so no rule was broken.
fn refused_with_nothing_run_after(accounts: &[(Address, AccountInfo)], raw: Vec<u8>) {
    let (approved, rules) = traced(accounts, raw.clone());
    assert!(!approved, "the prefix does not approve");
    assert_eq!(rules.violation, None, "a frame after the prefix ran");
    assert_eq!(simulate(accounts, raw), does_not_approve());
}

#[test]
fn a_self_verify_that_returns_without_approving_ends_the_simulation_before_the_next_frame() {
    // VERIFY(sender, scope 3) that stops without APPROVE, then a DEFAULT frame that would break a rule.
    let (marker, marker_info) = marker_account();
    let accounts = world(code_account(&[0x00], BALANCE, nz(1)), &[(marker, marker_info)]);
    let raw = encode(&[verify(), f(Mode::Default, 0, Some(marker), 10_000_000, &[])], nz(1));
    refused_with_nothing_run_after(&accounts, raw);
}

#[test]
fn a_self_verify_that_approves_execution_only_is_refused_before_a_frame_that_would_approve_payment() {
    // The sender's code: with no calldata, APPROVE(execution); with calldata, GASPRICE then APPROVE(payment).
    let mut code = vec![0x36, 0x60, 0x0b, 0x57];
    code.extend(approve(2));
    code.extend_from_slice(&[0x5b, 0x3a, 0x50]);
    code.extend(approve(1));
    let accounts = world(code_account(&code, BALANCE, nz(1)), &[]);
    let raw = encode(&[verify(), f(Mode::Default, 1, Some(SENDER), 10_000_000, &[1])], nz(1));
    refused_with_nothing_run_after(&accounts, raw);
}

#[test]
fn a_frame_that_pays_and_returns_without_approving_ends_the_simulation_before_the_next_frame() {
    // VERIFY(sender, scope 2) approves execution; VERIFY(payer, scope 1) stops without APPROVE; a DEFAULT frame that would break a rule follows.
    let (marker, marker_info) = marker_account();
    let payer = Address::new([0x66; 20]);
    let accounts = world(code_account(&approve(2), BALANCE, nz(1)), &[(payer, code_account(&[0x00], BALANCE, nz(1))), (marker, marker_info)]);
    let raw = encode(&[f(Mode::Verify, 2, None, 40_000, &[]), f(Mode::Verify, 1, Some(payer), 40_000, &[]), f(Mode::Default, 0, Some(marker), 10_000_000, &[])], nz(1));
    refused_with_nothing_run_after(&accounts, raw);
}

#[test]
fn a_prefix_that_approves_at_its_last_frame_still_ends_there() {
    // The same shapes with a pay frame that approves are accepted, and the frame after them (which would break a rule) does not run.
    let (marker, marker_info) = marker_account();
    let payer = Address::new([0x66; 20]);
    let accounts = world(code_account(&approve(2), BALANCE, nz(1)), &[(payer, code_account(&approve(1), BALANCE, nz(1))), (marker, marker_info)]);
    let raw = encode(&[f(Mode::Verify, 2, None, 40_000, &[]), f(Mode::Verify, 1, Some(payer), 40_000, &[]), f(Mode::Default, 0, Some(marker), 10_000_000, &[])], nz(1));
    assert_eq!(simulate(&accounts, raw), Ok(()));
}
