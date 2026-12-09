// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Types 0 to 4 run on the node's type family exactly as they run on the stock one: the same transactions through the factory of the stock types (`OstiaEvmFactory`) and
//! through the node's own (`FrameEvmFactory`), before and after the first frame rule set, and every result is compared: status, gas, refund, output, address created, logs
//! and the state that is left. The six opcodes of EIP-8141 are undefined in a transaction of another type: they halt with all the gas.
mod common;

use alloy_consensus::{EthereumTxEnvelope, Signed, TxEip1559, TxEip2930, TxEip4844, TxEip7702, TxLegacy};
use alloy_eips::{
    eip2930::{AccessList, AccessListItem},
    eip7702::{Authorization, SignedAuthorization},
};
use alloy_primitives::{Address, Bytes, Signature, TxKind, B256, U256};
use common::*;
use evm2::{
    bytecode::Bytecode,
    env::BlockEnv,
    evm::{AccountInfo, InMemoryDB},
    interpreter::Host,
    BaseEvmTypes, Evm, EvmTypes, ExecutionConfig, SpecId, Version,
};
use ostia_node::{exec::OstiaEnvelope, exec::OstiaTypes, OstiaEvmFactory};
use reth_evm_ethereum::EvmFactory;

type Stock = EthereumTxEnvelope<TxEip4844>;

const SENDER_EOA: Address = OTHER;
const FUNDS: u128 = 1_000_000_000_000_000_000;
const WATCH_SLOTS: u64 = 12;

/// The block times to run at: before the first frame rule set, at it, and after it.
const TIMES: [u64; 3] = [T - 1, T, T + 1_000];

fn sig() -> Signature {
    Signature::new(U256::from(1), U256::from(2), false)
}

fn bytes(code: &[u8]) -> Bytes {
    Bytes::copy_from_slice(code)
}

fn legacy(nonce: u64, to: TxKind, gas: u64, value: u64, input: &[u8]) -> Stock {
    EthereumTxEnvelope::Legacy(Signed::new_unhashed(
        TxLegacy { chain_id: Some(CHAIN_ID), nonce, gas_price: 100, gas_limit: gas, to, value: U256::from(value), input: bytes(input) },
        sig(),
    ))
}

fn access_list(a: Address) -> AccessList {
    AccessList(vec![AccessListItem { address: a, storage_keys: vec![B256::ZERO, B256::with_last_byte(5)] }])
}

fn type_1(nonce: u64, to: Address, gas: u64, input: &[u8]) -> Stock {
    EthereumTxEnvelope::Eip2930(Signed::new_unhashed(
        TxEip2930 { chain_id: CHAIN_ID, nonce, gas_price: 100, gas_limit: gas, to: TxKind::Call(to), value: U256::ZERO, access_list: access_list(to), input: bytes(input) },
        sig(),
    ))
}

fn type_2(nonce: u64, to: TxKind, gas: u64, value: u64, input: &[u8]) -> Stock {
    EthereumTxEnvelope::Eip1559(Signed::new_unhashed(
        TxEip1559 {
            chain_id: CHAIN_ID,
            nonce,
            gas_limit: gas,
            max_fee_per_gas: 100,
            max_priority_fee_per_gas: 2,
            to,
            value: U256::from(value),
            access_list: AccessList::default(),
            input: bytes(input),
        },
        sig(),
    ))
}

/// A versioned hash: the KZG version byte, then anything.
fn blob_hash() -> B256 {
    let mut h = [0x22u8; 32];
    h[0] = 0x01;
    B256::from(h)
}

fn type_3(nonce: u64, to: Address, gas: u64, input: &[u8]) -> Stock {
    EthereumTxEnvelope::Eip4844(Signed::new_unhashed(
        TxEip4844 {
            chain_id: CHAIN_ID,
            nonce,
            gas_limit: gas,
            max_fee_per_gas: 100,
            max_priority_fee_per_gas: 2,
            to,
            value: U256::ZERO,
            access_list: AccessList::default(),
            blob_versioned_hashes: vec![blob_hash()],
            max_fee_per_blob_gas: 100,
            input: bytes(input),
        },
        sig(),
    ))
}

/// An authorization that sets the code of its authority to a delegation to `delegate`. The signature is not a real one: some values of `r` recover to some address, and
/// the first that does is used; the authority is that address.
fn authorization(delegate: Address) -> (SignedAuthorization, Address) {
    for r in 1u64..500 {
        let auth = SignedAuthorization::new_unchecked(Authorization { chain_id: U256::ZERO, address: delegate, nonce: 0 }, 0, U256::from(r), U256::from(r + 7));
        if let Ok(authority) = auth.recover_authority() {
            return (auth, authority);
        }
    }
    panic!("no authorization recovers");
}

fn type_4(nonce: u64, to: Address, gas: u64, auth: SignedAuthorization) -> Stock {
    EthereumTxEnvelope::Eip7702(Signed::new_unhashed(
        TxEip7702 {
            chain_id: CHAIN_ID,
            nonce,
            gas_limit: gas,
            max_fee_per_gas: 100,
            max_priority_fee_per_gas: 2,
            to,
            value: U256::ZERO,
            access_list: AccessList::default(),
            authorization_list: vec![auth],
            input: Bytes::new(),
        },
        sig(),
    ))
}

// ---- the two EVMs ----

fn block(time: u64) -> BlockEnv<BaseEvmTypes> {
    let mut block = BlockEnv::<BaseEvmTypes>::default();
    block.timestamp = U256::from(time);
    block.basefee = U256::from(BASE_FEE);
    block.beneficiary = COINBASE;
    block.gas_limit = U256::from(30_000_000u64);
    block
}

fn database(accounts: &[(Address, AccountInfo)]) -> InMemoryDB {
    let mut db = InMemoryDB::default();
    for (address, info) in accounts {
        db.insert_account_info(address, info.clone());
    }
    db
}

fn version() -> Version {
    let mut version = Version::new(SpecId::OSAKA);
    version.chain_id = CHAIN_ID;
    version
}

/// What a transaction left, as text, so that the two type families compare: the result without its type-specific extension, and the state of the watched accounts.
fn outcome<T: EvmTypes>(evm: &mut Evm<'_, T>, result: &evm2::TxResult<T>, watch: &[Address]) -> String {
    let mut text = format!(
        "status {} gas {} state_gas {} refunded {} floor {} stop {:?} output {} created {:?} logs {:?}\n",
        result.status, result.total_gas_spent, result.state_gas_spent, result.refunded, result.floor_gas, result.stop, result.output, result.created_address, result.logs
    );
    for address in watch {
        let info = evm.read_account_info(address).unwrap();
        text += &format!("{address}: {:?}\n", info.map(|i| (i.balance, i.nonce, i.code.map(|c| c.original_bytes()))));
        for key in 0..WATCH_SLOTS {
            let value = Host::sload(evm, address, &U256::from(key), false).ok().map(|s| s.value).unwrap_or_default();
            text += &format!("  slot {key} = {value}\n");
        }
    }
    text
}

fn run_stock(time: u64, accounts: &[(Address, AccountInfo)], tx: &Stock, from: Address, watch: &[Address]) -> String {
    let factory = OstiaEvmFactory::new(Some(mldsa_settings()));
    let config = ExecutionConfig::<BaseEvmTypes>::for_spec_and_version(SpecId::OSAKA, version());
    let mut evm = Evm::<BaseEvmTypes>::new_with_execution_config(config, SpecId::OSAKA, block(time), factory.tx_registry(SpecId::OSAKA), database(accounts), factory.precompiles(SpecId::OSAKA));
    factory.configure_evm(&mut evm);
    let recovered = alloy_consensus::transaction::Recovered::new_unchecked(evm2::ethereum::TxEnvelope::from(tx.clone()), from);
    let result = match evm.transact(&recovered) {
        Ok(executed) => executed.commit(),
        Err(e) => return format!("invalid: {e}"),
    };
    outcome(&mut evm, &result, watch)
}

fn run_ours(time: u64, accounts: &[(Address, AccountInfo)], tx: &Stock, from: Address, watch: &[Address]) -> String {
    let factory = factory();
    let mut node_block = BlockEnv::<OstiaTypes>::default();
    node_block.timestamp = U256::from(time);
    node_block.basefee = U256::from(BASE_FEE);
    node_block.beneficiary = COINBASE;
    node_block.gas_limit = U256::from(30_000_000u64);
    let config = ExecutionConfig::<OstiaTypes>::for_spec_and_version(SpecId::OSAKA, version());
    let mut evm = Evm::<OstiaTypes>::new_with_execution_config(config, SpecId::OSAKA, node_block, factory.tx_registry(SpecId::OSAKA), database(accounts), factory.precompiles(SpecId::OSAKA));
    factory.configure_evm(&mut evm);
    let recovered = alloy_consensus::transaction::Recovered::new_unchecked(OstiaEnvelope::Eth(evm2::ethereum::TxEnvelope::from(tx.clone())), from);
    let result = match evm.transact(&recovered) {
        Ok(executed) => executed.commit(),
        Err(e) => return format!("invalid: {e}"),
    };
    outcome(&mut evm, &result, watch)
}

/// The same transaction on both, at every block time: the same outcome. `status` is what the scenario is meant to do, so that a scenario that does nothing cannot pass.
fn same_on_both(name: &str, accounts: &[(Address, AccountInfo)], tx: &Stock, watch: &[Address], status: bool) -> String {
    let mut all = accounts.to_vec();
    all.push((SENDER_EOA, eoa(FUNDS)));
    all.push((COINBASE, eoa(0)));
    let mut watched = watch.to_vec();
    watched.extend([SENDER_EOA, COINBASE]);
    let mut first = String::new();
    for time in TIMES {
        let stock = run_stock(time, &all, tx, SENDER_EOA, &watched);
        let ours = run_ours(time, &all, tx, SENDER_EOA, &watched);
        assert_eq!(stock, ours, "{name} at {time}");
        assert!(stock.starts_with(&format!("status {status} ")), "{name} at {time}: meant to give status {status}: {stock}");
        first = stock;
    }
    first
}

// ---- contracts ----

/// `TSTORE(0, 1); SSTORE(5, TLOAD(0))`.
const TSTORE_THEN_TLOAD: &[u8] = &[0x60, 0x01, 0x5f, 0x5d, 0x5f, 0x5c, 0x60, 0x05, 0x55, 0x00];

/// `SSTORE(7, STATICCALL(gas, to, 0, 0, 0, 0))`.
fn static_call(to: Address) -> Vec<u8> {
    let mut c = vec![0x5f, 0x5f, 0x5f, 0x5f, 0x73];
    c.extend_from_slice(to.as_slice());
    c.extend_from_slice(&[0x5a, 0xfa, 0x60, 0x07, 0x55, 0x00]);
    c
}

/// `SSTORE(8, CALL(gas, to, 9, 0, 0, 0, 0))`.
fn call_with_value(to: Address) -> Vec<u8> {
    let mut c = vec![0x5f, 0x5f, 0x5f, 0x5f, 0x60, 0x09, 0x73];
    c.extend_from_slice(to.as_slice());
    c.extend_from_slice(&[0x5a, 0xf1, 0x60, 0x08, 0x55, 0x00]);
    c
}

/// `SELFDESTRUCT(to)`.
fn self_destruct(to: Address) -> Vec<u8> {
    let mut c = vec![0x73];
    c.extend_from_slice(to.as_slice());
    c.push(0xff);
    c
}

/// An infinite loop: it runs out of gas.
const SPIN: &[u8] = &[0x5b, 0x5f, 0x56];
/// Initcode that returns one byte of runtime code (`STOP`).
const INITCODE: &[u8] = &[0x60, 0x01, 0x5f, 0xf3];

const A: Address = Address::new([0xa1; 20]);
const B: Address = Address::new([0xb2; 20]);
const C: Address = Address::new([0xc3; 20]);

fn contract(code: &[u8], balance: u64) -> AccountInfo {
    code_account(code, balance, 1)
}

// ---- the scenarios ----

#[test]
fn a_type_0_transfer_a_type_0_call_and_a_type_0_create() {
    same_on_both("legacy transfer", &[(B, eoa(0))], &legacy(0, TxKind::Call(B), 21_000, 1_000, &[]), &[B], true);
    same_on_both("legacy call", &[(A, contract(STORE, 0))], &legacy(0, TxKind::Call(A), 100_000, 0, &[1, 2, 3]), &[A], true);
    same_on_both("legacy create", &[], &legacy(0, TxKind::Create, 200_000, 0, INITCODE), &[], true);
}

#[test]
fn a_type_1_call_with_an_access_list() {
    same_on_both("type 1", &[(A, contract(STORE, 0))], &type_1(0, A, 100_000, &[]), &[A], true);
}

#[test]
fn a_type_2_call_logs_revert_out_of_gas_and_create() {
    same_on_both("type 2 call", &[(A, contract(STORE, 0))], &type_2(0, TxKind::Call(A), 100_000, 0, &[]), &[A], true);
    same_on_both("type 2 logs", &[(A, contract(LOG_STORE, 0))], &type_2(0, TxKind::Call(A), 100_000, 0, &[]), &[A], true);
    same_on_both("type 2 revert", &[(A, contract(REVERT, 0))], &type_2(0, TxKind::Call(A), 100_000, 5, &[]), &[A], false);
    same_on_both("type 2 out of gas", &[(A, contract(SPIN, 0))], &type_2(0, TxKind::Call(A), 100_000, 0, &[]), &[A], false);
    same_on_both("type 2 create", &[], &type_2(0, TxKind::Create, 200_000, 0, INITCODE), &[], true);
}

#[test]
fn transient_storage_in_a_type_2_transaction_calls_static_calls_and_reverts() {
    // TSTORE then TLOAD in the same account.
    same_on_both("tstore then tload", &[(A, contract(TSTORE_THEN_TLOAD, 0))], &type_2(0, TxKind::Call(A), 100_000, 0, &[]), &[A], true);
    // A STATICCALL into a contract that writes transient storage fails with the write protection, and the caller goes on.
    let out = same_on_both("tstore in a static call", &[(A, contract(&static_call(B), 0)), (B, contract(TSTORE, 0))], &type_2(0, TxKind::Call(A), 200_000, 0, &[]), &[A, B], true);
    assert!(out.contains("slot 7 = 0"), "the static call failed: {out}");
    // A plain call into the same contract works.
    let mut call_b = vec![0x5f, 0x5f, 0x5f, 0x5f, 0x5f, 0x73];
    call_b.extend_from_slice(B.as_slice());
    call_b.extend_from_slice(&[0x5a, 0xf1, 0x60, 0x07, 0x55, 0x00]);
    let out = same_on_both("tstore in a call", &[(A, contract(&call_b, 0)), (B, contract(TSTORE, 0))], &type_2(0, TxKind::Call(A), 200_000, 0, &[]), &[A, B], true);
    assert!(out.contains("slot 7 = 1"), "the call worked: {out}");
    // A transient write that is reverted with its call: a contract that writes and reverts, called from another that goes on.
    let writer_then_revert: &[u8] = &[0x60, 0x01, 0x5f, 0x5d, 0x5f, 0x5f, 0xfd];
    let out = same_on_both("tstore reverted", &[(A, contract(&call_b, 0)), (B, contract(writer_then_revert, 0))], &type_2(0, TxKind::Call(A), 200_000, 0, &[]), &[A, B], true);
    assert!(out.contains("slot 7 = 0"), "the inner call reverted: {out}");
    // Several transient writes in one transaction, to several accounts, and a second call that reads what the first left.
    let mut twice = vec![];
    for target in [B, C, B] {
        twice.extend_from_slice(&[0x5f, 0x5f, 0x5f, 0x5f, 0x5f, 0x73]);
        twice.extend_from_slice(target.as_slice());
        twice.extend_from_slice(&[0x5a, 0xf1, 0x50]);
    }
    twice.extend_from_slice(&[0x00]);
    same_on_both("tstore in several accounts", &[(A, contract(&twice, 0)), (B, contract(TSTORE_THEN_TLOAD, 0)), (C, contract(TSTORE_THEN_TLOAD, 0))], &type_2(0, TxKind::Call(A), 300_000, 0, &[]), &[A, B, C], true);
}

#[test]
fn a_call_with_value_and_a_self_destruct_in_a_type_2_transaction() {
    let out = same_on_both("call with value", &[(A, contract(&call_with_value(B), 100)), (B, eoa(0))], &type_2(0, TxKind::Call(A), 200_000, 0, &[]), &[A, B], true);
    assert!(out.contains("slot 8 = 1"), "{out}");
    same_on_both("self destruct", &[(A, contract(&self_destruct(B), 500)), (B, eoa(0))], &type_2(0, TxKind::Call(A), 200_000, 0, &[]), &[A, B], true);
}

#[test]
fn a_type_3_blob_transaction() {
    same_on_both("type 3", &[(A, contract(STORE, 0))], &type_3(0, A, 100_000, &[]), &[A], true);
}

#[test]
fn a_type_4_transaction_that_sets_a_delegation_and_calls_through_it() {
    let (auth, authority) = authorization(A);
    let out = same_on_both("type 4", &[(A, contract(STORE, 0))], &type_4(0, authority, 200_000, auth), &[A, authority], true);
    // The delegate's code ran in the authority's own storage.
    assert!(out.contains(&format!("{authority}: Some(")), "{out}");
    let authority_part = out.split(&format!("{authority}:")).nth(1).unwrap();
    assert!(authority_part.contains("slot 0 = 1"), "the delegated code wrote the authority's slot: {out}");
}

#[test]
fn a_transaction_sent_directly_to_a_verifier_address_fails_after_the_first_rule_set_and_is_an_ordinary_account_before() {
    // The EIP: "an otherwise valid transaction of another type sent directly to the address fails execution": its top-level call consumes all its gas. Before the rule set the
    // address is an ordinary account, so a call to it succeeds with nothing to run. (Not a type difference: the one place where the two families differ, on purpose.)
    let to = Address::new(ostia_frames::MLDSA65_VERIFIER);
    let tx = type_2(0, TxKind::Call(to), 100_000, 0, &[]);
    let accounts = [(SENDER_EOA, eoa(FUNDS)), (COINBASE, eoa(0))];
    let before = run_ours(T - 1, &accounts, &tx, SENDER_EOA, &[]);
    assert!(before.starts_with("status true gas 21000 "), "{before}");
    let after = run_ours(T, &accounts, &tx, SENDER_EOA, &[]);
    assert!(after.starts_with("status false gas 100000 "), "{after}");
    // The stock family has no verifier address at all.
    assert!(run_stock(T, &accounts, &tx, SENDER_EOA, &[]).starts_with("status true gas 21000 "));
}

#[test]
fn each_of_the_six_opcodes_halts_with_all_the_gas_in_a_transaction_of_each_stock_type() {
    // APPROVE, TXPARAM, FRAMEDATALOAD, FRAMEDATACOPY, FRAMEPARAM, HASCLAIM: undefined outside a frame transaction. Eight words are on the stack, deep enough for any of them.
    for opcode in [0xaau8, 0xb0, 0xb1, 0xb2, 0xb3, 0xb4] {
        let mut code = vec![0x5f; 8];
        code.extend_from_slice(&[opcode, 0x00]);
        let accounts = [(A, contract(&code, 0))];
        let txs: Vec<(&str, Stock)> = vec![
            ("type 0", legacy(0, TxKind::Call(A), 100_000, 0, &[])),
            ("type 1", type_1(0, A, 100_000, &[])),
            ("type 2", type_2(0, TxKind::Call(A), 100_000, 0, &[])),
            ("type 3", type_3(0, A, 100_000, &[])),
        ];
        for (name, tx) in txs {
            let out = same_on_both(&format!("{name}, opcode {opcode:#x}"), &accounts, &tx, &[A], false);
            // The gas of a halt is all of it: 100,000.
            assert!(out.contains("gas 100000 "), "{name}, opcode {opcode:#x}: {out}");
        }
        let (auth, authority) = authorization(A);
        let out = same_on_both(&format!("type 4, opcode {opcode:#x}"), &accounts, &type_4(0, authority, 100_000, auth), &[A], false);
        assert!(out.contains("gas 100000 "), "type 4, opcode {opcode:#x}: {out}");
    }
}
