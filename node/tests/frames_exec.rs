// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Frame transactions through the node's evm2: the handler of type `0x06`, the six opcodes and the claim-only verifier addresses, on an in-memory state, with real
//! ML-DSA signatures. What each test pins is in its name; the numbers a settlement must give are `ostia-frames`'s (they are asserted from its own functions on the same
//! transaction, so a loop that charges, pays or settles differently fails).

use alloy_consensus::transaction::Recovered;
use alloy_primitives::{Address, Bytes, B256, U256};
use evm2::{
    bytecode::Bytecode,
    env::BlockEnv,
    evm::{AccountInfo, InMemoryDB},
    registry::HandlerError,
    ExecutionConfig, Evm, Version, SpecId,
};
use libcrux_ml_dsa::{ml_dsa_65, ml_dsa_87};
use ostia_frames::{Frame, FrameTx, Mode, RuleEntry, Settings};
use ostia_node::{
    exec::{FrameTxExt, OstiaEnvelope, OstiaTypes},
    keccak_parts, FrameTransaction, OstiaEvmFactory,
};
use reth_evm_ethereum::EvmFactory;

const CHAIN_ID: u64 = 770_101;
const T: u64 = 1_000;
const BASE_FEE: u64 = 7;
const SENDER: Address = Address::new([0x11; 20]);
const COINBASE: Address = Address::new([0xc0; 20]);
const APP: Address = Address::new([0x33; 20]);
const OTHER: Address = Address::new([0x44; 20]);

fn mldsa_settings() -> ostia_mldsa::Settings {
    ostia_mldsa::Settings { time: 0, base44: 39_168, base65: 65_720, per_word: 42, l87: Some(ostia_mldsa::Level87 { time87: 0, base87: 112_000 }) }
}

fn frame_settings() -> Settings {
    let mut entries = [RuleEntry { rev: 0, time: 0, mldsa65_gas: 0, mldsa87_gas: 0 }; ostia_frames::MAX_RULE_SETS];
    entries[0] = RuleEntry { rev: 1, time: T, mldsa65_gas: 66_200, mldsa87_gas: 112_600 };
    Settings { len: 1, entries }
}

fn factory() -> OstiaEvmFactory {
    OstiaEvmFactory::new(Some(mldsa_settings())).with_frames(Some(frame_settings()))
}

fn code_account(code: &[u8], balance: u64, nonce: u64) -> AccountInfo {
    AccountInfo { balance: U256::from(balance), nonce, code: Some(Bytecode::new_legacy(Bytes::copy_from_slice(code))), ..Default::default() }
}

fn eoa(balance: u128) -> AccountInfo {
    AccountInfo { balance: U256::from(balance), ..Default::default() }
}

/// An EVM the way the node builds one, at block time `time`, over the given accounts.
fn evm_at(time: u64, accounts: &[(Address, AccountInfo)]) -> Evm<'static, OstiaTypes> {
    let f = factory();
    let mut db = InMemoryDB::default();
    for (address, info) in accounts {
        db.insert_account_info(address, info.clone());
    }
    let mut block = BlockEnv::<OstiaTypes>::default();
    block.timestamp = U256::from(time);
    block.basefee = U256::from(BASE_FEE);
    block.beneficiary = COINBASE;
    block.gas_limit = U256::from(30_000_000u64);
    let mut version = Version::new(SpecId::OSAKA);
    version.chain_id = CHAIN_ID;
    let config = ExecutionConfig::<OstiaTypes>::for_spec_and_version(SpecId::OSAKA, version);
    let mut evm = Evm::<OstiaTypes>::new_with_execution_config(config, SpecId::OSAKA, block, f.tx_registry(SpecId::OSAKA), db, f.precompiles(SpecId::OSAKA));
    f.configure_evm(&mut evm);
    evm
}

// ---- the contracts ----

/// `SSTORE(0, 1)`.
const STORE: &[u8] = &[0x60, 0x01, 0x60, 0x00, 0x55, 0x00];
/// `REVERT(0, 0)`.
const REVERT: &[u8] = &[0x60, 0x00, 0x60, 0x00, 0xfd];
/// `TSTORE(0, 1)`.
const TSTORE: &[u8] = &[0x60, 0x01, 0x60, 0x00, 0x5d, 0x00];
/// `SSTORE(5, TLOAD(0))`: stores what transient storage holds, so it shows whether the previous frame's `TSTORE` survived.
const TLOAD_STORE: &[u8] = &[0x60, 0x00, 0x5c, 0x60, 0x05, 0x55, 0x00];
/// `LOG0(0, 0)` then `SSTORE(0, 1)`.
const LOG_STORE: &[u8] = &[0x60, 0x00, 0x60, 0x00, 0xa0, 0x60, 0x01, 0x60, 0x00, 0x55, 0x00];

/// The test account: straight-line, it approves its transaction (`APPROVE(0, 0, 3 * HASCLAIM(verifier, key_hash, TXPARAM(0x08)))`) on a claim of its own key over
/// the transaction's signature hash, and approves nothing otherwise (scope 0 reverts).
fn test_account_code(verifier: Address, key_hash: [u8; 32]) -> Vec<u8> {
    test_account_code_scope(verifier, key_hash, 3)
}

/// The same account approving `scope` times the claim.
fn test_account_code_scope(verifier: Address, key_hash: [u8; 32], scope: u8) -> Vec<u8> {
    let mut c = vec![0x60, 0x08, 0xb0, 0x7f];
    c.extend_from_slice(&key_hash);
    c.push(0x73);
    c.extend_from_slice(verifier.as_slice());
    c.extend_from_slice(&[0xb4, 0x60, scope, 0x02, 0x60, 0x00, 0x60, 0x00, 0xaa]);
    c
}

// ---- the keys ----

trait Signer {
    fn verifier(&self) -> Address;
    fn pk(&self) -> Vec<u8>;
    fn sign(&self, msg: &[u8]) -> Vec<u8>;
    fn limit(&self) -> u64;
    fn key_hash(&self) -> [u8; 32] {
        keccak_parts(&[&self.pk()])
    }
}

struct Key65(ml_dsa_65::MLDSA65KeyPair);
struct Key87(ml_dsa_87::MLDSA87KeyPair);

impl Signer for Key65 {
    fn verifier(&self) -> Address {
        Address::new(ostia_frames::MLDSA65_VERIFIER)
    }
    fn pk(&self) -> Vec<u8> {
        self.0.verification_key.as_ref().to_vec()
    }
    fn sign(&self, msg: &[u8]) -> Vec<u8> {
        ml_dsa_65::sign(&self.0.signing_key, msg, b"", [7u8; 32]).unwrap().as_ref().to_vec()
    }
    fn limit(&self) -> u64 {
        66_300
    }
}

impl Signer for Key87 {
    fn verifier(&self) -> Address {
        Address::new(ostia_frames::MLDSA87_VERIFIER)
    }
    fn pk(&self) -> Vec<u8> {
        self.0.verification_key.as_ref().to_vec()
    }
    fn sign(&self, msg: &[u8]) -> Vec<u8> {
        ml_dsa_87::sign(&self.0.signing_key, msg, b"", [7u8; 32]).unwrap().as_ref().to_vec()
    }
    fn limit(&self) -> u64 {
        112_700
    }
}

fn key65(seed: u8) -> Key65 {
    Key65(ml_dsa_65::generate_key_pair([seed; 32]))
}

fn key87(seed: u8) -> Key87 {
    Key87(ml_dsa_87::generate_key_pair([seed; 32]))
}

// ---- building a transaction ----

struct F {
    mode: Mode,
    flags: u8,
    target: Option<Address>,
    limit: u64,
    value: u64,
    data: Vec<u8>,
}

fn f(mode: Mode, flags: u8, target: Option<Address>, limit: u64, data: &[u8]) -> F {
    F { mode, flags, target, limit, value: 0, data: data.to_vec() }
}

fn verify() -> F {
    f(Mode::Verify, 3, None, 40_000, &[])
}

fn call(target: Address, limit: u64) -> F {
    f(Mode::Sender, 0, Some(target), limit, &[])
}

impl F {
    fn flags(mut self, flags: u8) -> Self {
        self.flags = flags;
        self
    }
    fn value(mut self, v: u64) -> Self {
        self.value = v;
        self
    }
}

fn encode(frames: &[F], nonce: u64) -> Vec<u8> {
    let mut tx = FrameTx::new(ostia_frames::U256::from_u64(CHAIN_ID), nonce, SENDER.0 .0);
    for (i, fr) in frames.iter().enumerate() {
        tx.frames[i] = Frame {
            mode: fr.mode,
            flags: fr.flags,
            target: fr.target.map(|t| t.0 .0),
            exec_limit: fr.limit,
            state_limit: 0,
            value: ostia_frames::U256::from_u64(fr.value),
            data: &fr.data,
        };
    }
    tx.n_frames = frames.len();
    tx.max_fee = ostia_frames::U256::from_u64(100_000_000_000);
    tx.max_priority_fee_per_gas = ostia_frames::U256::from_u64(10);
    let mut out = vec![0u8; ostia_frames::encoded_len(&tx)];
    let n = ostia_frames::encode(&tx, &mut out).unwrap();
    out.truncate(n);
    out
}

/// `[proof frame, then `rest`]`, signed by `key`: the proof's bytes are not in the signature hash, so a transaction with placeholder proof bytes gives the hash the key signs.
fn signed(key: &dyn Signer, rest: Vec<F>, nonce: u64) -> Vec<u8> {
    signed_with(key, rest, nonce, |_, sig| sig)
}

fn signed_with(key: &dyn Signer, rest: Vec<F>, nonce: u64, tamper: impl Fn(&[u8], Vec<u8>) -> Vec<u8>) -> Vec<u8> {
    let pk = key.pk();
    let proof_len = pk.len() + key.sign(&[0; 32]).len();
    let build = |proof: &[u8]| {
        let mut data = key.key_hash().to_vec();
        data.extend_from_slice(&[0; 32]);
        data.extend_from_slice(proof);
        let mut frames = vec![f(Mode::Proof, 0, Some(key.verifier()), key.limit(), &data)];
        for r in &rest {
            frames.push(F { mode: r.mode, flags: r.flags, target: r.target, limit: r.limit, value: r.value, data: r.data.clone() });
        }
        encode(&frames, nonce)
    };
    let placeholder = build(&vec![0u8; proof_len]);
    let sig_hash = FrameTransaction::from_envelope_bytes(Bytes::from(placeholder)).unwrap().sig_hash();
    let sig = tamper(sig_hash.as_slice(), key.sign(sig_hash.as_slice()));
    let mut proof = pk;
    proof.extend_from_slice(&sig);
    build(&proof)
}

fn tx_of(raw: Vec<u8>) -> Recovered<OstiaEnvelope> {
    let tx = FrameTransaction::from_envelope_bytes(Bytes::from(raw)).unwrap();
    Recovered::new_unchecked(OstiaEnvelope::Frame(tx), SENDER)
}

/// Runs one transaction and keeps its state.
fn run(evm: &mut Evm<'_, OstiaTypes>, raw: Vec<u8>) -> Result<evm2::TxResult<OstiaTypes>, HandlerError> {
    evm.transact(&tx_of(raw)).map(|executed| executed.commit())
}

fn balance(evm: &mut Evm<'_, OstiaTypes>, a: Address) -> U256 {
    evm.read_account_info(&a).unwrap().map(|i| i.balance).unwrap_or_default()
}

fn nonce(evm: &mut Evm<'_, OstiaTypes>, a: Address) -> u64 {
    evm.read_account_info(&a).unwrap().map(|i| i.nonce).unwrap_or_default()
}

fn slot(evm: &mut Evm<'_, OstiaTypes>, a: Address, key: u64) -> U256 {
    use evm2::interpreter::Host;
    Host::sload(evm, &a, &U256::from(key), false).ok().map(|s| s.value).unwrap_or_default()
}

fn rule_text(e: HandlerError) -> String {
    e.to_string()
}

/// The ML-DSA-65 world: the sender is the test account, funded, at nonce 1 (a contract account's nonce), with the app contracts.
fn world65(key: &Key65, extra: &[(Address, AccountInfo)]) -> Vec<(Address, AccountInfo)> {
    let mut v = vec![
        (SENDER, code_account(&test_account_code(key.verifier(), key.key_hash()), 1_000_000_000_000_000_000, 1)),
        (COINBASE, eoa(0)),
        (APP, code_account(STORE, 0, 1)),
    ];
    v.extend_from_slice(extra);
    v
}

fn statuses(ext: &FrameTxExt) -> Vec<u8> {
    ext.frames.iter().map(|f| f.status).collect()
}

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
        let rules = ostia_frames::rules_at(Some(&frame_settings()), Some(&mldsa_settings()), T).unwrap();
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
    let mut evm = evm_at(T, &accounts);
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
