// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Reads a frame cannot afford: the state of an account that a frame is charged for (the target, a delegate, a contract verifier) is read only when the frame's own gas
//! covers the charge, so a transaction cannot make the node (and the prover, whose guest does the same) fetch accounts that its frames never get to use. The outcome of a
//! frame that cannot pay is as it was: it halts and is charged its whole limit.
mod common;

use std::sync::{Arc, Mutex};

use alloy_primitives::{Address, B256, U256};
use common::*;
use evm2::{
    bytecode::Bytecode,
    env::BlockEnv,
    evm::{AccountInfo, DbResult, DynDatabase, InMemoryDB},
    interpreter::Word,
    ExecutionConfig, Evm, SpecId, Version,
};
use ostia_frames::Mode;
use ostia_node::exec::OstiaTypes;
use reth_evm_ethereum::EvmFactory;

/// The accounts the state asked its database for, in order.
#[derive(Clone, Default)]
struct Reads(Arc<Mutex<Vec<Address>>>);

impl Reads {
    fn of(&self, a: Address) -> usize {
        self.0.lock().unwrap().iter().filter(|x| **x == a).count()
    }
}

struct Counting {
    inner: InMemoryDB,
    reads: Reads,
}

impl DynDatabase for Counting {
    fn get_account(&mut self, address: &Address) -> DbResult<Option<AccountInfo>> {
        self.reads.0.lock().unwrap().push(*address);
        self.inner.get_account(address)
    }
    fn get_code_by_hash(&mut self, code_hash: &B256) -> DbResult<Bytecode> {
        self.inner.get_code_by_hash(code_hash)
    }
    fn get_storage(&mut self, address: &Address, key: &Word) -> DbResult<Word> {
        self.inner.get_storage(address, key)
    }
    fn get_block_hash(&mut self, number: &Word) -> DbResult<B256> {
        self.inner.get_block_hash(number)
    }
}

/// An EVM like `evm_at` whose database records the accounts it is asked for.
fn counting_evm(accounts: &[(Address, AccountInfo)]) -> (Evm<'static, OstiaTypes>, Reads) {
    let f = factory();
    let mut inner = InMemoryDB::default();
    for (address, info) in accounts {
        inner.insert_account_info(address, info.clone());
    }
    let reads = Reads::default();
    let mut block = BlockEnv::<OstiaTypes>::default();
    block.timestamp = U256::from(T);
    block.basefee = U256::from(BASE_FEE);
    block.beneficiary = COINBASE;
    block.gas_limit = U256::from(30_000_000u64);
    let mut version = Version::new(SpecId::OSAKA);
    version.chain_id = CHAIN_ID;
    let config = ExecutionConfig::<OstiaTypes>::for_spec_and_version(SpecId::OSAKA, version);
    let mut evm = Evm::<OstiaTypes>::new_with_execution_config(config, SpecId::OSAKA, block, f.tx_registry(SpecId::OSAKA), Counting { inner, reads: reads.clone() }, f.precompiles(SpecId::OSAKA));
    f.configure_evm(&mut evm);
    (evm, reads)
}

/// A contract with a lot of code that stops at once: what it costs is the read.
fn big_code() -> Vec<u8> {
    vec![0x00; 20_000]
}

const COLD: u64 = 2_600;

#[test]
fn a_frame_that_cannot_pay_a_cold_access_does_not_read_its_target() {
    let key = key65(1);
    let far = Address::new([0x5c; 20]);
    for (limit, reads, status) in [(COLD - 1, 0, 0u8), (COLD, 1, 1)] {
        let (mut evm, seen) = counting_evm(&world65(&key, &[(far, code_account(&big_code(), 0, nz(1)))]));
        let result = run(&mut evm, signed(&key, vec![verify(), call(far, limit)], nz(1))).expect("the transaction is valid whatever the frame does");
        assert_eq!(statuses(&result.ext), [1, 1, status], "limit {limit}");
        assert_eq!(seen.of(far), reads, "limit {limit}: reads of the target");
        if status == 0 {
            assert_eq!(result.ext.frames[2].gas_used, limit, "a frame that cannot pay the access halts and is charged its whole limit");
        }
    }
}

#[test]
fn a_frame_that_cannot_pay_a_delegates_access_does_not_read_the_delegate() {
    let key = key65(1);
    let (account, delegate) = (Address::new([0x5a; 20]), Address::new([0x5d; 20]));
    let world = |extra: &mut Vec<(Address, AccountInfo)>| {
        extra.push((account, delegating(delegate, 0)));
        extra.push((delegate, code_account(&big_code(), 0, nz(1))));
    };
    // The target's own access is 2,600 and the delegate's another 2,600: one gas short of both pays the first and not the second.
    for (limit, reads, status) in [(2 * COLD - 1, 0, 0u8), (2 * COLD, 1, 1)] {
        let mut extra = Vec::new();
        world(&mut extra);
        let (mut evm, seen) = counting_evm(&world65(&key, &extra));
        let result = run(&mut evm, signed(&key, vec![verify(), call(account, limit)], nz(1))).expect("valid");
        assert_eq!(statuses(&result.ext), [1, 1, status], "limit {limit}");
        assert_eq!(seen.of(delegate), reads, "limit {limit}: reads of the delegate");
        if status == 0 {
            assert_eq!(result.ext.frames[2].gas_used, limit);
        }
    }
}

#[test]
fn a_proof_frame_that_cannot_pay_a_contract_verifiers_access_does_not_read_the_verifier() {
    let verifier = Address::new([0x88; 20]);
    let key_hash = [7u8; 32];
    for (limit, reads, holds) in [(COLD - 1, 0, false), (COLD + 100, 1, true)] {
        let accounts = vec![
            (SENDER, code_account(&test_account_code(verifier, key_hash), 1_000_000_000_000_000_000, nz(1))),
            (COINBASE, eoa(0)),
            (APP, code_account(STORE, 0, nz(1))),
            (verifier, code_account(&big_code(), 0, nz(1))),
        ];
        let (mut evm, seen) = counting_evm(&accounts);
        let mut data = key_hash.to_vec();
        data.extend_from_slice(&[0; 32]);
        data.extend_from_slice(&[1]);
        let raw = encode(&[f(Mode::Proof, 0, Some(verifier), limit, &data), verify(), call(APP, 100_000)], nz(1));
        let result = run(&mut evm, raw);
        assert_eq!(result.is_ok(), holds, "limit {limit}");
        assert_eq!(seen.of(verifier), reads, "limit {limit}: reads of the verifier");
    }
}

const WARM: u64 = 100;

#[test]
fn a_frame_whose_target_is_warm_runs_on_less_than_the_cold_charge_and_pays_the_warm_access() {
    let key = key65(1);
    let far = Address::new([0x5c; 20]);
    for limit in [WARM, 500, COLD - 1] {
        let (mut evm, seen) = counting_evm(&world65(&key, &[(far, code_account(&big_code(), 0, nz(1)))]));
        // The second frame warms the target; the third is to the same account with a limit under the cold charge.
        let result = run(&mut evm, signed(&key, vec![verify(), call(far, 100_000), call(far, limit)], nz(1))).expect("valid");
        assert_eq!(statuses(&result.ext), [1, 1, 1, 1], "limit {limit}: the frame runs");
        assert_eq!(result.ext.frames[3].gas_used, WARM, "limit {limit}: charged the warm access and nothing else");
        assert_eq!(seen.of(far), 1, "limit {limit}: the target is read once, by the frame that warmed it");
    }
    // The control: one gas under the warm access is a frame that cannot pay it.
    let (mut evm, _) = counting_evm(&world65(&key, &[(far, code_account(&big_code(), 0, nz(1)))]));
    let result = run(&mut evm, signed(&key, vec![verify(), call(far, 100_000), call(far, WARM - 1)], nz(1))).expect("valid");
    assert_eq!(statuses(&result.ext), [1, 1, 1, 0]);
    assert_eq!(result.ext.frames[3].gas_used, WARM - 1);
}

#[test]
fn a_frame_whose_delegate_is_warm_runs_on_less_than_the_cold_charge_left_after_its_target() {
    let key = key65(1);
    let (account, delegate) = (Address::new([0x5a; 20]), Address::new([0x5d; 20]));
    let accounts = [(account, delegating(delegate, 0)), (delegate, code_account(&big_code(), 0, nz(1)))];
    // The delegate is warmed by an earlier frame; the target is cold. What is left of the limit after the target's cold access is under the delegate's cold charge, and the
    // delegate is warm: the frame runs and pays the target's cold access and the delegate's warm one.
    for limit in [COLD + WARM, COLD + 500, 2 * COLD - 1] {
        let (mut evm, seen) = counting_evm(&world65(&key, &accounts));
        let result = run(&mut evm, signed(&key, vec![verify(), call(delegate, 100_000), call(account, limit)], nz(1))).expect("valid");
        assert_eq!(statuses(&result.ext), [1, 1, 1, 1], "limit {limit}: the frame runs");
        assert_eq!(result.ext.frames[3].gas_used, COLD + WARM, "limit {limit}: the target cold, the delegate warm");
        assert_eq!(seen.of(delegate), 1, "limit {limit}: the delegate is read once, by the frame that warmed it");
    }
    // A delegate warmed by being a delegate: the same account twice; the second frame pays two warm accesses.
    for limit in [2 * WARM, 500, COLD - 1] {
        let (mut evm, _) = counting_evm(&world65(&key, &accounts));
        let result = run(&mut evm, signed(&key, vec![verify(), call(account, 100_000), call(account, limit)], nz(1))).expect("valid");
        assert_eq!(statuses(&result.ext), [1, 1, 1, 1], "limit {limit}: the frame runs");
        assert_eq!(result.ext.frames[3].gas_used, 2 * WARM, "limit {limit}: two warm accesses");
    }
}

/// The claim of a proof frame to the contract verifier `code` (given `proof` after the key and the message), in a transaction that holds: the accounts the state asked its database for.
fn verifier_reads(code: &[u8], proof: &[u8]) -> (Evm<'static, OstiaTypes>, Reads) {
    let verifier = Address::new([0x88; 20]);
    let key_hash = [7u8; 32];
    let accounts = vec![
        (SENDER, code_account(&test_account_code(verifier, key_hash), 1_000_000_000_000_000_000, nz(1))),
        (COINBASE, eoa(0)),
        (APP, code_account(STORE, 0, nz(1))),
        (verifier, code_account(code, 0, nz(1))),
    ];
    let (mut evm, seen) = counting_evm(&accounts);
    let mut data = key_hash.to_vec();
    data.extend_from_slice(&[0; 32]);
    data.extend_from_slice(proof);
    let raw = encode(&[f(Mode::Proof, 0, Some(verifier), 400_000, &data), verify(), call(APP, 100_000)], nz(1));
    let _ = run(&mut evm, raw).expect("the claim holds");
    (evm, seen)
}

/// A precompile that a contract verifier calls is read from the block's state, as the guest's is: it is in the witness. One it does not call is not, and neither is the pure
/// context's own account.
#[test]
fn a_contract_verifier_that_calls_sha_256_reads_its_account() {
    let (_, seen) = verifier_reads(&[staticcall_empty(2), vec![0x00]].concat(), &[1]);
    assert!(seen.of(Address::with_last_byte(2)) >= 1, "SHA-256 is read");
    assert_eq!(seen.of(Address::with_last_byte(1)), 0, "ecrecover is not called, so it is not read");
    assert_eq!(seen.of(Address::new([0xfe; 20])), 0);
}

#[test]
fn a_contract_verifier_that_calls_ml_dsa_65_reads_its_account() {
    let (input, answer) = mldsa65_vector();
    let (_, seen) = verifier_reads(&mldsa65_checked(&[], answer), &input);
    assert!(seen.of(Address::with_last_byte(0x13)) >= 1, "ML-DSA-65 is read");
    assert_eq!(seen.of(Address::with_last_byte(0x12)), 0, "ML-DSA-44 is not called, so it is not read");
    assert_eq!(seen.of(Address::new([0xfe; 20])), 0);
}

/// The control: a verifier that calls nothing reads no precompile.
#[test]
fn a_contract_verifier_that_calls_no_precompile_reads_none() {
    let (evm, seen) = verifier_reads(&[0x00], &[1]);
    for address in evm.precompiles().addresses() {
        assert_eq!(seen.of(address), 0, "{address}");
    }
    assert_eq!(seen.of(Address::new([0xfe; 20])), 0);
}
