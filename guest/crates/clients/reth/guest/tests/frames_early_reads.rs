// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Reads a frame cannot afford: the state of an account that a frame is charged for (the target, a delegate, a contract verifier) is read only when the frame's own gas
//! covers the charge, so a transaction cannot make the guest fetch accounts that its frames never get to use (each is a branch of the state witness, proven). The
//! node's engine does the same, and the outcome of a frame that cannot pay is as it was: it halts and is charged its whole limit.

mod common;
use std::{
    convert::Infallible,
    sync::{Arc, Mutex},
};

use alloy_evm::EvmFactory;
use alloy_primitives::{Address, Bytes, B256, U256};
use common::*;
use guest_reth::frame::tx::FrameTransaction;
use ostia_frames::Mode;
use revm::{
    bytecode::Bytecode,
    database::CacheDB,
    database_interface::EmptyDB,
    state::AccountInfo,
    Database,
};

const SENDER: u8 = 0x51;

/// The accounts the state asked its database for.
#[derive(Clone, Default)]
struct Reads(Arc<Mutex<Vec<Address>>>);

impl Reads {
    fn of(&self, a: Address) -> usize {
        self.0.lock().unwrap().iter().filter(|x| **x == a).count()
    }
}

#[derive(Debug)]
struct Counting {
    inner: CacheDB<EmptyDB>,
    reads: Reads,
}

impl std::fmt::Debug for Reads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Reads")
    }
}

impl Database for Counting {
    type Error = Infallible;
    fn basic(&mut self, address: Address) -> Result<Option<AccountInfo>, Self::Error> {
        self.reads.0.lock().unwrap().push(address);
        self.inner.basic(address)
    }
    fn code_by_hash(&mut self, code_hash: B256) -> Result<Bytecode, Self::Error> {
        self.inner.code_by_hash(code_hash)
    }
    fn storage(&mut self, address: Address, index: U256) -> Result<U256, Self::Error> {
        self.inner.storage(address, index)
    }
    fn block_hash(&mut self, number: u64) -> Result<B256, Self::Error> {
        self.inner.block_hash(number)
    }
}

/// Runs `tx` on the chain with a database that records its reads: the frames' gas and statuses, and the reads.
fn run_counting(c: &Chain, tx: &Tx) -> (Result<Vec<(bool, u64)>, String>, Reads) {
    let reads = Reads::default();
    let db = Counting { inner: c.db.clone(), reads: reads.clone() };
    let ftx = FrameTransaction::new(Bytes::from(tx.encode()));
    let mut evm = factory().create_evm(db, env_at(T));
    let out = match evm.transact_frame_tx(&ftx, tx.sender, 0) {
        Ok(o) => Ok(o.receipt.frames.iter().map(|f| (f.status == 1, f.gas_used)).collect()),
        Err(revm::context_interface::result::EVMError::Transaction(revm::context_interface::result::InvalidTransaction::Str(s))) => Err(s.to_string()),
        Err(e) => panic!("not a rule's refusal: {e:?}"),
    };
    (out, reads)
}

/// A contract with a lot of code that stops at once: what it costs is the read.
fn big_code() -> Vec<u8> {
    vec![0x00; 20_000]
}

#[test]
fn a_frame_that_cannot_pay_a_cold_access_does_not_read_its_target() {
    let far = addr(0x5c);
    for (limit, reads, ok) in [(COLD - 1, 0, false), (COLD, 1, true)] {
        let mut c = plain_chain();
        c.account(far, 1, 0, &big_code());
        let tx = Tx::new(addr(SENDER), 1, vec![F::verify(), F::call(far, limit)]);
        let (out, seen) = run_counting(&c, &tx);
        let frames = out.expect("the transaction is valid whatever the frame does");
        assert_eq!(frames[1].0, ok, "limit {limit}");
        assert_eq!(seen.of(far), reads, "limit {limit}: reads of the target");
        if !ok {
            assert_eq!(frames[1].1, limit, "a frame that cannot pay the access halts and is charged its whole limit");
        }
    }
}

#[test]
fn a_frame_that_cannot_pay_a_delegates_access_does_not_read_the_delegate() {
    let (account, delegate) = (addr(0x5a), addr(0x5d));
    for (limit, reads, ok) in [(2 * COLD - 1, 0, false), (2 * COLD, 1, true)] {
        let mut c = plain_chain();
        c.delegated(account, delegate, 0);
        c.account(delegate, 1, 0, &big_code());
        let tx = Tx::new(addr(SENDER), 1, vec![F::verify(), F::call(account, limit)]);
        let (out, seen) = run_counting(&c, &tx);
        let frames = out.expect("valid");
        assert_eq!(frames[1].0, ok, "limit {limit}");
        assert_eq!(seen.of(delegate), reads, "limit {limit}: reads of the delegate");
        if !ok {
            assert_eq!(frames[1].1, limit);
        }
    }
}

#[test]
fn a_proof_frame_that_cannot_pay_a_contract_verifiers_access_does_not_read_the_verifier() {
    let verifier = addr(0x60);
    for (limit, reads, holds) in [(COLD - 1, 0, false), (COLD + 100, 1, true)] {
        let mut c = plain_chain();
        c.account(verifier, 1, 0, &big_code());
        let mut data = vec![1u8; 32];
        data.extend_from_slice(&[0u8; 32]);
        data.extend_from_slice(&[9u8; 8]);
        let tx = Tx::new(addr(SENDER), 1, vec![F::new(Mode::Proof, 0, Some(verifier), limit, &data), F::new(Mode::Verify, 3, None, 20_000, &[])]);
        let (out, seen) = run_counting(&c, &tx);
        assert_eq!(out.is_ok(), holds, "limit {limit}");
        assert_eq!(seen.of(verifier), reads, "limit {limit}: reads of the verifier");
    }
}

const WARM: u64 = 100;

#[test]
fn a_frame_whose_target_is_warm_runs_on_less_than_the_cold_charge_and_pays_the_warm_access() {
    let far = addr(0x5c);
    for limit in [WARM, 500, COLD - 1] {
        let mut c = plain_chain();
        c.account(far, 1, 0, &big_code());
        // The second frame warms the target; the third is to the same account with a limit under the cold charge.
        let tx = Tx::new(addr(SENDER), 1, vec![F::verify(), F::call(far, 100_000), F::call(far, limit)]);
        let (out, seen) = run_counting(&c, &tx);
        let frames = out.expect("valid");
        assert!(frames[2].0, "limit {limit}: the frame runs");
        assert_eq!(frames[2].1, WARM, "limit {limit}: charged the warm access and nothing else");
        assert_eq!(seen.of(far), 1, "limit {limit}: the target is read once, by the frame that warmed it");
    }
    // The control: one gas under the warm access is a frame that cannot pay it.
    let mut c = plain_chain();
    c.account(far, 1, 0, &big_code());
    let (out, _) = run_counting(&c, &Tx::new(addr(SENDER), 1, vec![F::verify(), F::call(far, 100_000), F::call(far, WARM - 1)]));
    let frames = out.expect("valid");
    assert!(!frames[2].0);
    assert_eq!(frames[2].1, WARM - 1);
}

#[test]
fn a_frame_whose_delegate_is_warm_runs_on_less_than_the_cold_charge_left_after_its_target() {
    let (account, delegate) = (addr(0x5a), addr(0x5d));
    // The delegate is warmed by an earlier frame; the target is cold. What is left of the limit after the target's cold access is under the delegate's cold charge, and the
    // delegate is warm: the frame runs and pays the target's cold access and the delegate's warm one.
    for limit in [COLD + WARM, COLD + 500, 2 * COLD - 1] {
        let mut c = plain_chain();
        c.delegated(account, delegate, 0);
        c.account(delegate, 1, 0, &big_code());
        let tx = Tx::new(addr(SENDER), 1, vec![F::verify(), F::call(delegate, 100_000), F::call(account, limit)]);
        let (out, seen) = run_counting(&c, &tx);
        let frames = out.expect("valid");
        assert!(frames[2].0, "limit {limit}: the frame runs");
        assert_eq!(frames[2].1, COLD + WARM, "limit {limit}: the target cold, the delegate warm");
        assert_eq!(seen.of(delegate), 1, "limit {limit}: the delegate is read once, by the frame that warmed it");
    }
    // Target and delegate both warmed by an earlier frame: the second frame pays two warm accesses.
    for limit in [2 * WARM, 500, COLD - 1] {
        let mut c = plain_chain();
        c.delegated(account, delegate, 0);
        c.account(delegate, 1, 0, &big_code());
        let tx = Tx::new(addr(SENDER), 1, vec![F::verify(), F::call(account, 100_000), F::call(account, limit)]);
        let (out, _) = run_counting(&c, &tx);
        let frames = out.expect("valid");
        assert!(frames[2].0, "limit {limit}: the frame runs");
        assert_eq!(frames[2].1, 2 * WARM, "limit {limit}: two warm accesses");
    }
}
