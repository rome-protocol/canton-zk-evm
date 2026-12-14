// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The ML-DSA precompiles at 0x12, 0x13 and 0x14 as contract code reaches them: CALL, STATICCALL, DELEGATECALL and CALLCODE, a value transfer, a transaction sent to
//! them, initcode, and the exact gas, at the old and at the new prices, before and after each activation. Every scenario runs on both families of the node (the stock
//! types through `OstiaEvmFactory` and the node's own through `FrameEvmFactory`) and must give the same outcome.
//!
//! Gas is read as a difference between block times of one and the same transaction, so that the intrinsic gas, the calldata and the contract's own steps cancel:
//! an address that is not served is a cold, empty account (EIP-2929: 2,600 to call it), and a served one is warm (100) and costs the precompile's gas on top.
mod common;

use alloy_consensus::{EthereumTxEnvelope, Signed, TxEip4844, TxLegacy};
use alloy_primitives::{Address, Bytes, Signature, TxKind, U256};
use common::*;
use evm2::{
    env::BlockEnv,
    evm::{AccountInfo, InMemoryDB},
    BaseEvmTypes, Evm, ExecutionConfig, SpecId, Version,
};
use ostia_frames::{MlDsaSchedule, PriceEntry};
use ostia_mldsa::{Level87, Settings};
use ostia_node::{exec::OstiaEnvelope, exec::OstiaTypes, FrameEvmFactory, OstiaEvmFactory};
use reth_evm_ethereum::EvmFactory;

/// 0x12 and 0x13 start here, at the old prices.
const T0: u64 = 1_000;
/// The release: the new prices and 0x14 start here.
const T_NEW: u64 = 3_000;
const CALLER: Address = Address::new([0xa1; 20]);
const SENDER_EOA: Address = OTHER;
const FUNDS: u128 = 1_000_000_000_000_000_000;

fn base() -> Settings {
    Settings { time: T0, base44: 39_168, base65: 65_720, per_word: 42, l87: Some(Level87 { time87: T_NEW, base87: 112_000 }) }
}

fn schedule() -> MlDsaSchedule {
    MlDsaSchedule::new(base(), &[PriceEntry { time: T_NEW, base44: 24_000, base65: 37_400, base87: 56_800, per_word: 6 }]).unwrap()
}

/// The gas of the call at this block time and address for `input_len` bytes, from the crate's own formula.
fn price(addr: u8, time: u64, input_len: usize) -> u64 {
    ostia_mldsa::gas(addr, &schedule().at(time), input_len)
}

fn fixed(addr: u8) -> usize {
    ostia_mldsa::sizes(addr).map(|(pk, sig)| pk + sig).unwrap()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Call,
    CallCode,
    DelegateCall,
    StaticCall,
}

/// A contract that copies its calldata to memory 0, calls `addr` with it (all of it, the given gas or all the gas, a value for CALL and CALLCODE), and stores the call's
/// success in slot 7 and the first output word in slot 8.
fn caller_code(addr: u8, kind: Kind, value: u8, call_gas: Option<u32>) -> Vec<u8> {
    let mut c = vec![0x36, 0x5f, 0x5f, 0x37]; // CALLDATACOPY(0, 0, CALLDATASIZE)
    c.extend_from_slice(&[0x60, 0x20, 0x61, 0x20, 0x00, 0x36, 0x5f]); // retSize 32, retOffset 0x2000, argsSize, argsOffset 0
    if matches!(kind, Kind::Call | Kind::CallCode) {
        c.extend_from_slice(&[0x60, value]);
    }
    c.extend_from_slice(&[0x60, addr]);
    match call_gas {
        Some(g) => c.extend_from_slice(&[0x62, (g >> 16) as u8, (g >> 8) as u8, g as u8]),
        None => c.push(0x5a),
    }
    c.push(match kind {
        Kind::Call => 0xf1,
        Kind::CallCode => 0xf2,
        Kind::DelegateCall => 0xf4,
        Kind::StaticCall => 0xfa,
    });
    c.extend_from_slice(&[0x60, 0x07, 0x55, 0x61, 0x20, 0x00, 0x51, 0x60, 0x08, 0x55, 0x00]);
    c
}

fn legacy_call(to: TxKind, gas: u64, value: u64, input: &[u8]) -> EthereumTxEnvelope<TxEip4844> {
    EthereumTxEnvelope::Legacy(Signed::new_unhashed(
        TxLegacy { chain_id: Some(CHAIN_ID), nonce: 0, gas_price: 100, gas_limit: gas, to, value: U256::from(value), input: Bytes::copy_from_slice(input) },
        Signature::new(U256::from(1), U256::from(2), false),
    ))
}

#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    status: bool,
    gas: u64,
    output: Vec<u8>,
    slot7: U256,
    slot8: U256,
    /// The balance of the called address after the transaction.
    callee: U256,
}

fn accounts(extra: &[(Address, AccountInfo)]) -> Vec<(Address, AccountInfo)> {
    let mut v = vec![(SENDER_EOA, eoa(FUNDS)), (COINBASE, eoa(0))];
    v.extend_from_slice(extra);
    v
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

fn read<T: evm2::EvmTypes>(evm: &mut Evm<'_, T>, address: Address, callee: Address) -> (U256, U256, U256) {
    use evm2::interpreter::Host;
    let slot = |evm: &mut Evm<'_, T>, k: u64| Host::sload(evm, &address, &U256::from(k), false).ok().map(|s| s.value).unwrap_or_default();
    let (s7, s8) = (slot(evm, 7), slot(evm, 8));
    let balance = evm.read_account_info(&callee).unwrap().map(|i| i.balance).unwrap_or_default();
    (s7, s8, balance)
}

/// The transaction through the stock family (`OstiaEvmFactory`).
fn run_stock(time: u64, accounts: &[(Address, AccountInfo)], tx: &EthereumTxEnvelope<TxEip4844>, callee: Address) -> Outcome {
    let factory = OstiaEvmFactory::from_schedule(Some(schedule()), None);
    let mut block = BlockEnv::<BaseEvmTypes>::default();
    block.timestamp = U256::from(time);
    block.basefee = U256::from(BASE_FEE);
    block.beneficiary = COINBASE;
    block.gas_limit = U256::from(30_000_000u64);
    let config = ExecutionConfig::<BaseEvmTypes>::for_spec_and_version(SpecId::OSAKA, version());
    let mut evm = Evm::<BaseEvmTypes>::new_with_execution_config(config, SpecId::OSAKA, block, factory.tx_registry(SpecId::OSAKA), database(accounts), factory.precompiles(SpecId::OSAKA));
    factory.configure_evm(&mut evm);
    let recovered = alloy_consensus::transaction::Recovered::new_unchecked(evm2::ethereum::TxEnvelope::from(tx.clone()), SENDER_EOA);
    let result = evm.transact(&recovered).unwrap_or_else(|e| panic!("valid: {e}")).commit();
    let (slot7, slot8, callee) = read(&mut evm, CALLER, callee);
    Outcome { status: result.status, gas: result.total_gas_spent, output: result.output.to_vec(), slot7, slot8, callee }
}

/// The same through the node's own family (`FrameEvmFactory`).
fn run_ours(time: u64, accounts: &[(Address, AccountInfo)], tx: &EthereumTxEnvelope<TxEip4844>, callee: Address) -> Outcome {
    let factory = FrameEvmFactory::from_schedule(Some(schedule()), None);
    let mut block = BlockEnv::<OstiaTypes>::default();
    block.timestamp = U256::from(time);
    block.basefee = U256::from(BASE_FEE);
    block.beneficiary = COINBASE;
    block.gas_limit = U256::from(30_000_000u64);
    let config = ExecutionConfig::<OstiaTypes>::for_spec_and_version(SpecId::OSAKA, version());
    let mut evm = Evm::<OstiaTypes>::new_with_execution_config(config, SpecId::OSAKA, block, factory.tx_registry(SpecId::OSAKA), database(accounts), factory.precompiles(SpecId::OSAKA));
    factory.configure_evm(&mut evm);
    let recovered = alloy_consensus::transaction::Recovered::new_unchecked(OstiaEnvelope::Eth(evm2::ethereum::TxEnvelope::from(tx.clone())), SENDER_EOA);
    let result = evm.transact(&recovered).unwrap_or_else(|e| panic!("valid: {e}")).commit();
    let (slot7, slot8, callee) = read(&mut evm, CALLER, callee);
    Outcome { status: result.status, gas: result.total_gas_spent, output: result.output.to_vec(), slot7, slot8, callee }
}

/// Both families, the same outcome.
fn run(time: u64, accounts: &[(Address, AccountInfo)], tx: &EthereumTxEnvelope<TxEip4844>, callee: Address) -> Outcome {
    let stock = run_stock(time, accounts, tx, callee);
    let ours = run_ours(time, accounts, tx, callee);
    assert_eq!(stock, ours, "the two families at {time}");
    stock
}

/// An input of `message` bytes after the fixed part that is mostly zero, so that the calldata floor (EIP-7623) stays below the transaction's gas and the gas shows: the
/// check answers word 0, at the same gas as for any input of this length.
fn zero_input(addr: u8, message: usize) -> Vec<u8> {
    vec![0u8; fixed(addr) + message]
}

/// One scenario: the caller contract is called by a type 0 transaction with `input`.
fn call_caller(time: u64, addr: u8, kind: Kind, value: u8, call_gas: Option<u32>, input: &[u8]) -> Outcome {
    let acc = accounts(&[(CALLER, code_account(&caller_code(addr, kind, value, call_gas), 1_000, nz(1)))]);
    let tx = legacy_call(TxKind::Call(CALLER), 600_000, 0, input);
    run(time, &acc, &tx, Address::with_last_byte(addr))
}

const KINDS: [Kind; 4] = [Kind::Call, Kind::CallCode, Kind::DelegateCall, Kind::StaticCall];

#[test]
fn every_kind_of_call_reaches_the_precompile_and_pays_its_gas_at_the_old_and_the_new_price() {
    for addr in [0x12u8, 0x13] {
        for kind in KINDS {
            for message in [0usize, 1, 32, 33, 1024] {
                let input = zero_input(addr, message);
                let before = call_caller(T0 - 1, addr, kind, 0, None, &input);
                assert!(before.status && before.slot7 == U256::from(1), "{addr:#x} {kind:?}: a call to an account that is not served succeeds");
                // Not served yet: a cold, empty account, which answers nothing.
                for at in [0, T0 - 1] {
                    assert_eq!(call_caller(at, addr, kind, 0, None, &input).gas, before.gas, "{addr:#x} {kind:?} at {at}");
                }
                // From T0 at the old price (a warm address: 100 instead of 2,600), and from T_NEW at the new one.
                for at in [T0, T0 + 1, T_NEW - 1, T_NEW, T_NEW + 1, u64::MAX] {
                    let out = call_caller(at, addr, kind, 0, None, &input);
                    assert!(out.status && out.slot7 == U256::from(1), "{addr:#x} {kind:?} at {at}");
                    let want = before.gas - 2_600 + 100 + price(addr, at, input.len());
                    assert_eq!(out.gas, want, "{addr:#x} {kind:?}, {message} message bytes, at {at}");
                    assert!(out.gas > before.gas);
                }
                // The two prices differ as the schedule says.
                let old = call_caller(T_NEW - 1, addr, kind, 0, None, &input).gas;
                let new = call_caller(T_NEW, addr, kind, 0, None, &input).gas;
                let words = message.div_ceil(32) as u64;
                let (old_base, new_base) = if addr == 0x12 { (39_168, 24_000) } else { (65_720, 37_400) };
                assert_eq!(old, new + (old_base + 42 * words) - (new_base + 6 * words));
            }
        }
    }
}

#[test]
fn ml_dsa_87_is_an_ordinary_account_until_the_release_and_priced_new_from_it() {
    let addr = 0x14u8;
    for kind in KINDS {
        let input = zero_input(addr, 32);
        let before = call_caller(T_NEW - 1, addr, kind, 0, None, &input);
        // No price entry of 0x14 is ever in force before the release: it is not served.
        assert_eq!(call_caller(T0, addr, kind, 0, None, &input).gas, before.gas, "{kind:?}");
        assert_eq!(call_caller(0, addr, kind, 0, None, &input).gas, before.gas, "{kind:?}");
        let at = call_caller(T_NEW, addr, kind, 0, None, &input);
        assert!(at.status && at.slot7 == U256::from(1));
        assert_eq!(at.gas, before.gas - 2_600 + 100 + 56_800 + 6, "{kind:?}");
        assert_eq!(call_caller(u64::MAX, addr, kind, 0, None, &input).gas, at.gas);
    }
}

#[test]
fn the_exact_gas_passes_and_one_less_runs_out_at_both_prices() {
    for (addr, time, base) in [(0x12u8, T_NEW - 1, 39_168u64), (0x13, T_NEW - 1, 65_720), (0x12, T_NEW, 24_000), (0x13, T_NEW, 37_400), (0x14, T_NEW, 56_800)] {
        for kind in KINDS {
            let input = zero_input(addr, 33);
            let per_word = if time < T_NEW { 42 } else { 6 };
            let gas = base + 2 * per_word;
            assert_eq!(price(addr, time, input.len()), gas);
            let exact = call_caller(time, addr, kind, 0, Some(gas as u32), &input);
            assert_eq!(exact.slot7, U256::from(1), "{addr:#x} {kind:?} at {time}: the exact gas is enough");
            let short = call_caller(time, addr, kind, 0, Some(gas as u32 - 1), &input);
            assert_eq!(short.slot7, U256::ZERO, "{addr:#x} {kind:?} at {time}: one less is not");
            // The failed call took all the gas it was given (one less than the price), and the caller stored a zero where the other stored a one (22,100 against 2,200).
            assert_eq!(exact.gas, short.gas + 1 + 19_900, "{addr:#x} {kind:?} at {time}");
            assert!(short.status, "the caller goes on");
        }
    }
}

#[test]
fn a_valid_signature_through_every_kind_gives_word_one_and_a_wrong_one_word_zero() {
    let vectors: serde_json::Value = serde_json::from_str(include_str!("../../guest/mldsa/vectors/mldsa.json")).unwrap();
    let unhex = |s: &str| (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect::<Vec<u8>>();
    let mut checked = 0;
    for v in vectors["vectors"].as_array().unwrap() {
        let addr = u8::from_str_radix(v["addr"].as_str().unwrap().trim_start_matches("0x"), 16).unwrap();
        let input = unhex(v["input"].as_str().unwrap());
        let word = unhex(v["output"].as_str().unwrap());
        // The vectors that are not too long for a transaction, one of each level and answer.
        if input.len() > 9_000 || input.len() < fixed(addr) || checked >= 12 {
            continue;
        }
        checked += 1;
        let time = if addr == 0x14 { T_NEW } else { T_NEW - 1 };
        for kind in KINDS {
            let acc = accounts(&[(CALLER, code_account(&caller_code(addr, kind, 0, None), 1_000, nz(1)))]);
            let tx = legacy_call(TxKind::Call(CALLER), 3_000_000, 0, &input);
            let out = run(time, &acc, &tx, Address::with_last_byte(addr));
            assert!(out.status && out.slot7 == U256::from(1), "{addr:#x} {kind:?}");
            assert_eq!(out.slot8, U256::from(word[31]), "{addr:#x} {kind:?}: word {}", word[31]);
        }
    }
    assert!(checked >= 6);
}

#[test]
fn a_value_transfer_to_the_precompile_moves_the_value_and_costs_the_same_gas_on_top() {
    for addr in [0x12u8, 0x13] {
        for kind in [Kind::Call, Kind::CallCode] {
            let input = zero_input(addr, 32);
            let before = call_caller(T0 - 1, addr, kind, 1, None, &input);
            for at in [T0, T_NEW - 1, T_NEW] {
                let out = call_caller(at, addr, kind, 1, None, &input);
                assert!(out.status && out.slot7 == U256::from(1), "{addr:#x} {kind:?} at {at}");
                assert_eq!(out.gas, before.gas - 2_600 + 100 + price(addr, at, input.len()), "{addr:#x} {kind:?} at {at}");
                // CALL moves the value to the address; CALLCODE to the caller itself.
                assert_eq!(out.callee, if kind == Kind::Call { U256::from(1) } else { U256::ZERO }, "{addr:#x} {kind:?} at {at}");
            }
            assert_eq!(before.callee, if kind == Kind::Call { U256::from(1) } else { U256::ZERO });
        }
    }
}

#[test]
fn a_transaction_sent_to_the_precompile_gets_its_word_from_the_activation_and_nothing_before() {
    let vectors: serde_json::Value = serde_json::from_str(include_str!("../../guest/mldsa/vectors/mldsa.json")).unwrap();
    let unhex = |s: &str| (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect::<Vec<u8>>();
    // A valid ML-DSA-65 input.
    let (addr, input) = vectors["vectors"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["addr"] == "0x13" && v["output"].as_str().unwrap().ends_with('1') && v["input"].as_str().unwrap().len() / 2 < 6_000)
        .map(|v| (0x13u8, unhex(v["input"].as_str().unwrap())))
        .unwrap();
    let to = Address::with_last_byte(addr);
    let acc = accounts(&[]);
    let tx = legacy_call(TxKind::Call(to), 1_000_000, 0, &input);
    // Before: an empty account, a plain transaction with nothing to run.
    for at in [0, T0 - 1] {
        let out = run(at, &acc, &tx, to);
        assert!(out.status && out.output.is_empty(), "at {at}");
    }
    // From the activation: the precompile answers word 1, at the old and at the new price.
    for at in [T0, T_NEW - 1, T_NEW, u64::MAX] {
        let out = run(at, &acc, &tx, to);
        assert!(out.status, "at {at}");
        let mut word = vec![0u8; 32];
        word[31] = 1;
        assert_eq!(out.output, word, "at {at}");
    }
    // A transaction to 0x14 before the release is a plain transfer.
    let to87 = Address::with_last_byte(0x14);
    let input87 = zero_input(0x14, 0);
    let tx87 = legacy_call(TxKind::Call(to87), 1_000_000, 0, &input87);
    assert!(run(T_NEW - 1, &acc, &tx87, to87).output.is_empty());
    assert_eq!(run(T_NEW, &acc, &tx87, to87).output.len(), 32);
}

/// Initcode that copies the input behind it, calls `addr` with it and returns no runtime code: a contract creation whose constructor makes the call.
fn initcode_calling(addr: u8, input: &[u8]) -> Vec<u8> {
    let n = input.len();
    let mut c = vec![0x61, (n >> 8) as u8, n as u8, 0x60, 0x00, 0x5f, 0x39]; // CODECOPY(0, prefix_len, n): the offset is patched below
    c.extend_from_slice(&[0x60, 0x20, 0x61, 0x20, 0x00, 0x61, (n >> 8) as u8, n as u8, 0x5f, 0x5f, 0x60, addr, 0x5a, 0xf1, 0x50, 0x5f, 0x5f, 0xf3]);
    let prefix = c.len();
    c[4] = prefix as u8;
    c.extend_from_slice(input);
    c
}

#[test]
fn initcode_that_calls_the_precompile_pays_the_same_price() {
    for addr in [0x12u8, 0x13] {
        let input = zero_input(addr, 32);
        let init = initcode_calling(addr, &input);
        let acc = accounts(&[]);
        let tx = legacy_call(TxKind::Create, 1_000_000, 0, &init);
        let before = run(T0 - 1, &acc, &tx, Address::with_last_byte(addr));
        assert!(before.status, "{addr:#x}");
        for at in [T0, T_NEW - 1, T_NEW, u64::MAX] {
            let out = run(at, &acc, &tx, Address::with_last_byte(addr));
            assert!(out.status, "{addr:#x} at {at}");
            assert_eq!(out.gas, before.gas - 2_600 + 100 + price(addr, at, input.len()), "{addr:#x} initcode at {at}");
        }
    }
}

#[test]
fn the_address_stays_warm_for_the_whole_transaction() {
    // Two calls in one transaction against one: the second call is the same whatever the time (the address is warm after the first access, served or not), so the
    // difference between the two transactions changes with the block time by exactly the price of the check that the second one runs.
    let input = zero_input(0x13, 0);
    let seg = caller_code(0x13, Kind::StaticCall, 0, None);
    let mut twice = seg[..seg.len() - 1].to_vec();
    twice.extend_from_slice(&seg);
    let acc = accounts(&[(CALLER, code_account(&twice, 1_000, nz(1)))]);
    let tx = legacy_call(TxKind::Call(CALLER), 600_000, 0, &input);
    let second = |t: u64| run(t, &acc, &tx, Address::with_last_byte(0x13)).gas - call_caller(t, 0x13, Kind::StaticCall, 0, None, &input).gas;
    let before = second(T0 - 1);
    assert_eq!(second(T0) - before, price(0x13, T0, input.len()));
    assert_eq!(second(T_NEW - 1) - before, price(0x13, T_NEW - 1, input.len()));
    assert_eq!(second(T_NEW) - before, price(0x13, T_NEW, input.len()));
}
