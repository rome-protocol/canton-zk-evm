// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The user account of frame transactions (accounts/direct/DirectAccount.yul) in the node: the first send that creates it through the standard deployer, what the pool and the block do with it, and its transfers.
//! Its bytes, its address vectors and the vector file are `accounts/test/vectors/direct-account.json`; `accounts/test/DirectAccount.t.sol` runs its code on every input it branches on.
mod common;

use alloy_consensus::{transaction::Recovered, Signed, TxEip1559};
use alloy_primitives::{hex, keccak256, Address, Bytes, Signature, TxKind, B256, U256};
use common::*;
use evm2::{bytecode::Bytecode, evm::AccountInfo};
use libcrux_ml_dsa::{ml_dsa_65, ml_dsa_87};
use ostia_frames::Mode;
use ostia_node::{
    exec::{
        validate::{simulate_prefix, PrefixPlan, PrefixReport, SimError},
        OstiaEnvelope, OstiaTypes,
    },
    node::frame_pool::{admit, AccountView, AdmitError, Env, FeePolicy, Head, Prefix, Refusal, Simulator, StateView},
    ChainSettings, FrameEvmFactory, FrameTransaction, OstiaTx,
};
use serde_json::Value;
use std::{convert::Infallible, sync::LazyLock};

static FILE: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("../../accounts/test/vectors/direct-account.json")).expect("direct-account.json is JSON"));

fn bytes(v: &Value) -> Vec<u8> {
    hex::decode(v.as_str().expect("a string")).expect("hex")
}

fn b32(v: &Value) -> [u8; 32] {
    bytes(v).try_into().expect("32 bytes")
}

const NOW: u64 = T + 10;
const BALANCE: u64 = 1_000_000_000_000_000_000;
const VALUE: u64 = 1_000_000;
const MAX_FEE: u64 = 100_000_000_000;
const RECIPIENT: Address = Address::new([0x77; 20]);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Level {
    L65,
    L87,
}

impl Level {
    fn name(self) -> &'static str {
        if self == Level::L65 { "mldsa65" } else { "mldsa87" }
    }
    fn key(self, seed: [u8; 32]) -> Box<dyn Signer> {
        match self {
            Level::L65 => Box::new(Key65(ml_dsa_65::generate_key_pair(seed))),
            Level::L87 => Box::new(Key87(ml_dsa_87::generate_key_pair(seed))),
        }
    }
}

/// An address vector of the file: a seed at a level, its key, its init code and the address the standard deployer gives it.
struct Vector {
    level: Level,
    seed: [u8; 32],
    public_key: Vec<u8>,
    key_hash: [u8; 32],
    init: Vec<u8>,
    address: Address,
}

fn vectors() -> Vec<Vector> {
    FILE["accounts"]
        .as_array()
        .expect("accounts")
        .iter()
        .map(|a| Vector {
            level: if a["level"] == "mldsa65" { Level::L65 } else { Level::L87 },
            seed: b32(&a["seed"]),
            public_key: bytes(&a["publicKey"]),
            key_hash: b32(&a["keyHash"]),
            init: bytes(&a["initcode"]),
            address: Address::from_slice(&bytes(&a["address"])),
        })
        .collect()
}

impl Vector {
    fn key(&self) -> Box<dyn Signer> {
        self.level.key(self.seed)
    }
    /// The code the account has once created: its level's template with the key hash in its field.
    fn runtime(&self) -> Vec<u8> {
        let at = FILE["levels"][self.level.name()]["keyOffset"].as_u64().unwrap() as usize;
        let mut code = bytes(&FILE["levels"][self.level.name()]["template"]);
        code[at..at + 32].copy_from_slice(&self.key_hash);
        code
    }
    /// The account as it is once created and has not sent yet (a contract's nonce is 1).
    fn existing(&self) -> (Address, AccountInfo) {
        (self.address, code_account(&self.runtime(), BALANCE, nz(1)))
    }
    /// The account as it is before its first send: an address with a balance and nothing else.
    fn funded(&self) -> (Address, AccountInfo) {
        (self.address, eoa(u128::from(BALANCE)))
    }
}

fn deployer() -> Address {
    Address::from_slice(&bytes(&FILE["deployer"]["address"]))
}

fn deploy_limit() -> u64 {
    FILE["deployLimit"].as_u64().unwrap()
}

/// `accounts` and the world around them: the standard deployer, the coinbase, the recipient of a send's value, the app contract of the control tests.
fn world(mut accounts: Vec<(Address, AccountInfo)>) -> Vec<(Address, AccountInfo)> {
    accounts.extend([(deployer(), code_account(&bytes(&FILE["deployer"]["runtime"]), 0, nz(1))), (COINBASE, eoa(0)), (RECIPIENT, eoa(0)), (APP, code_account(STORE, 0, nz(1)))]);
    accounts
}

// ---- the transactions ----

fn pay_out() -> F {
    call(RECIPIENT, 100_000).value(VALUE)
}

/// A send of the account at `nonce`, signed by the vector's own key.
fn send(v: &Vector, nonce: u64) -> Vec<u8> {
    signed_from(v.address, &*v.key(), vec![verify(), pay_out()], nonce, MAX_FEE, |_, sig| sig)
}

/// The first send: the proof frame, the deploy frame with `limit`, a VERIFY frame and a SENDER frame with value, at nonce 0.
fn first_send(v: &Vector, limit: u64) -> Vec<u8> {
    // The deploy frame: a DEFAULT frame to the standard deployer with the salt (32 zero bytes) and the account's init code.
    let mut data = vec![0u8; 32];
    data.extend_from_slice(&v.init);
    signed_from(v.address, &*v.key(), vec![f(Mode::Default, 0, Some(deployer()), limit, &data), verify(), pay_out()], nz(0), MAX_FEE, |_, sig| sig)
}

/// One proof frame of a transaction: the claim of `key` over `msg`, or over the transaction's own signature hash when `msg` is none. The proof holds either way.
struct Proof<'a> {
    key: &'a dyn Signer,
    msg: Option<[u8; 32]>,
}

/// A transaction of these proof frames and then `rest`, from `sender`.
fn proofs_tx(sender: Address, proofs: &[Proof], rest: Vec<F>, nonce: u64) -> Vec<u8> {
    let build = |sigs: &[Vec<u8>]| {
        let mut frames = vec![];
        for (p, sig) in proofs.iter().zip(sigs) {
            let mut data = p.key.key_hash().to_vec();
            data.extend_from_slice(&p.msg.unwrap_or([0; 32]));
            data.extend_from_slice(&p.key.pk());
            data.extend_from_slice(sig);
            frames.push(f(Mode::Proof, 0, Some(p.key.verifier()), p.key.limit(), &data));
        }
        for r in &rest {
            frames.push(F { mode: r.mode, flags: r.flags, target: r.target, limit: r.limit, value: r.value, data: r.data.clone() });
        }
        encode_from(sender, &frames, nonce, MAX_FEE)
    };
    let placeholders: Vec<Vec<u8>> = proofs.iter().map(|p| vec![0; p.key.sign(&[0; 32]).len()]).collect();
    let sig_hash = FrameTransaction::from_envelope_bytes(Bytes::from(build(&placeholders))).unwrap().sig_hash();
    let sigs: Vec<Vec<u8>> = proofs.iter().map(|p| p.key.sign(p.msg.as_ref().map_or(sig_hash.as_slice(), |m| m.as_slice()))).collect();
    build(&sigs)
}

/// A type 2 transfer of `value` from `from` to `to` with the given gas limit. The signature is a placeholder: the sender is given.
fn type_2_transfer(from: Address, nonce: u64, to: Address, gas_limit: u64, value: u64) -> Recovered<OstiaEnvelope> {
    let tx = TxEip1559 {
        chain_id: CHAIN_ID,
        nonce,
        gas_limit,
        max_fee_per_gas: 100,
        max_priority_fee_per_gas: 2,
        to: TxKind::Call(to),
        value: U256::from(value),
        ..Default::default()
    };
    let signed = Signed::new_unhashed(tx, Signature::new(U256::from(1), U256::from(2), false));
    Recovered::new_unchecked(OstiaTx::Eth(signed.into()).into(), from)
}

// ---- the chains ----

/// Rule set 2 from `T2`, which holds `0x7715`, and the SLH-DSA precompiles from the same time.
const T2: u64 = T + 5;

/// Rule set 1: the two ML-DSA rows.
fn rule_set_1() -> ChainSettings {
    ChainSettings { mldsa: Some(ostia_frames::MlDsaSchedule::single(mldsa_settings())), slhdsa: None, frames: Some(frame_settings()) }
}

/// Rule set 2 in force at `NOW`: the three rows.
fn rule_set_2() -> ChainSettings {
    ChainSettings { slhdsa: Some(ostia_slhdsa::Settings { time: T2, ..slhdsa_settings() }), frames: Some(frame_settings_2(T2)), ..rule_set_1() }
}

/// Rule set 2 without the row of `level`'s verifier.
fn without(level: Level) -> ChainSettings {
    let verifier = bytes(&FILE["levels"][level.name()]["verifier"]);
    let row = ostia_frames::VERIFIERS.iter().position(|r| r.address == verifier.as_slice()).expect("the level's verifier is a row");
    let mut c = rule_set_2();
    let frames = c.frames.as_mut().expect("rule set 2 has frames");
    frames.entries[1].gas[row] = None;
    c
}

/// An EVM of chain `c` at `NOW`, over `accounts`.
fn evm_on(c: &ChainSettings, accounts: &[(Address, AccountInfo)]) -> evm2::Evm<'static, OstiaTypes> {
    evm_at_with(&FrameEvmFactory::from_schedule(c.mldsa, c.slhdsa).with_frames(c.frames), NOW, accounts)
}

/// Runs `body` on rule set 1 and then on rule set 2.
fn replay(body: fn(&ChainSettings)) {
    for (name, c) in [("rule set 1", rule_set_1()), ("rule set 2", rule_set_2())] {
        println!("{name}");
        body(&c);
    }
}

// ---- the pool ----

/// The state the pool reads and the simulation of the validation prefix, both over the same accounts, as the node's validator does (the claims are checked before the simulation).
struct Net<'a> {
    c: &'a ChainSettings,
    accounts: &'a [(Address, AccountInfo)],
}

impl StateView for Net<'_> {
    type Error = Infallible;
    fn account(&self, address: Address) -> Result<AccountView, Infallible> {
        let info = self.accounts.iter().find(|(a, _)| *a == address).map(|(_, i)| i);
        Ok(info.map_or_else(AccountView::default, |i| {
            let has_code = i.code.as_ref().is_some_and(|c| !c.original_bytes().is_empty());
            AccountView { nonce: i.nonce, balance: i.balance, has_code, code_hash: has_code.then(|| B256::repeat_byte(9)) }
        }))
    }
    fn storage(&self, _address: Address, _slot: U256) -> Result<U256, Infallible> {
        Ok(U256::ZERO)
    }
}

impl Simulator for Net<'_> {
    fn simulate(&self, tx: &FrameTransaction, prefix: &Prefix) -> Result<PrefixReport, SimError> {
        let plan = PrefixPlan { sender: tx.sender(), payer: prefix.payer, deploy: prefix.deploy_frame, expiry: prefix.expiry_frame, len: prefix.len, claims_verified: true };
        simulate_prefix(&mut evm_on(self.c, self.accounts), tx, plan)
    }
}

/// What the pool does with `raw` on the head `NOW` of chain `c` over `accounts`: admitted, or the refusal.
fn pool(c: &ChainSettings, accounts: &[(Address, AccountInfo)], raw: &[u8]) -> Result<(), Refusal> {
    let net = Net { c, accounts };
    let head = Head { number: 100, timestamp: NOW, base_fee: BASE_FEE, gas_limit: 30_000_000 };
    let env = Env { head, settings: c, chain_id: CHAIN_ID, max_size: 128 * 1024, price_bump: 10, policy: FeePolicy::default(), local: true, state: &net, sim: &net, pending: &[], changed: None, verdicts: None };
    match admit(&FrameTransaction::from_envelope_bytes(Bytes::copy_from_slice(raw)).unwrap(), &env) {
        Ok(_) => Ok(()),
        Err(AdmitError::Refused(refusal)) => Err(refusal),
        Err(other) => panic!("the pool could not decide: {other}"),
    }
}

fn prefix_fails() -> Result<(), Refusal> {
    Err(Refusal::PrefixFails("VerifyFailed".into()))
}

/// Whether the EVM holds code at `a`, and its hash.
fn code_hash_of(evm: &mut evm2::Evm<'_, OstiaTypes>, a: Address) -> Option<B256> {
    evm.read_account_info(&a).unwrap().map(|i| i.code_hash).filter(|h| *h != B256::ZERO && *h != keccak256([]))
}

/// The account as the EVM holds it after a transaction, for the next simulation: its balance and nonce, and the code the account must have (the hash the EVM reports is checked against it).
fn as_held(evm: &mut evm2::Evm<'_, OstiaTypes>, v: &Vector) -> (Address, AccountInfo) {
    assert_eq!(code_hash_of(evm, v.address), Some(keccak256(v.runtime())), "the account's code is its level's template with its key");
    let held = evm.read_account_info(&v.address).unwrap().unwrap();
    (v.address, AccountInfo { balance: held.balance, nonce: held.nonce, code: Some(Bytecode::new_legacy(Bytes::from(v.runtime()))), ..Default::default() })
}

// ---- A1: the first send, and the next ----

#[test]
fn a1_the_first_send_creates_the_account_and_pays_and_the_next_send_works() {
    replay(a1);
}

fn a1(c: &ChainSettings) {
    for v in vectors() {
        let accounts = world(vec![v.funded()]);
        let first = first_send(&v, deploy_limit());
        assert_eq!(pool(c, &accounts, &first), Ok(()), "the pool admits the first send of {:?}", v.level);

        let mut evm = evm_on(c, &accounts);
        let result = run(&mut evm, first).expect("a valid first send");
        assert_eq!(statuses(&result.ext), [1, 1, 1, 1], "proof, deploy, verify and send");
        assert_eq!(result.ext.payer, v.address, "the account pays for itself");
        let held = as_held(&mut evm, &v);
        assert_eq!(nonce(&mut evm, v.address), 2, "the deployer's creation made it 1 and APPROVE 2");
        assert_eq!(balance(&mut evm, RECIPIENT), U256::from(VALUE));
        assert!(balance(&mut evm, v.address) < U256::from(BALANCE - VALUE), "the account paid the fee as well");

        let accounts_after = world(vec![held]);
        let second = send(&v, nz(2));
        assert_eq!(pool(c, &accounts_after, &second), Ok(()), "the pool admits the send at nonce 2");
        let result = run(&mut evm, second).expect("a valid send at nonce 2");
        assert_eq!(statuses(&result.ext), [1, 1, 1]);
        assert_eq!(balance(&mut evm, RECIPIENT), U256::from(2 * VALUE));
        assert_eq!(nonce(&mut evm, v.address), 3);
    }
}

// ---- A2: what does not approve ----

#[test]
fn a2_a_claim_that_is_not_the_accounts_own_over_this_transaction_approves_nothing() {
    replay(a2);
}

fn a2(c: &ChainSettings) {
    for level in [Level::L65, Level::L87] {
        let v = vectors().into_iter().find(|v| v.level == level).unwrap();
        let accounts = world(vec![v.existing()]);
        let seed_2 = vectors().into_iter().filter(|w| w.level == level).nth(1).unwrap();
        let other_message = keccak256(b"another message").0;
        let rest = || vec![verify(), pay_out()];
        let cases: Vec<(&str, Vec<u8>)> = vec![
            ("a valid claim of another key at the verifier", signed_from(v.address, &*seed_2.key(), rest(), nz(1), MAX_FEE, |_, sig| sig)),
            ("the right key over another message", proofs_tx(v.address, &[Proof { key: &*v.key(), msg: Some(other_message) }], rest(), nz(1))),
            ("a valid claim at the other level's verifier", signed_from(v.address, &*(if level == Level::L65 { Level::L87 } else { Level::L65 }).key(v.seed), rest(), nz(1), MAX_FEE, |_, sig| sig)),
            ("no proof frame", encode_from(v.address, &rest(), nz(1), MAX_FEE)),
        ];
        for (name, raw) in cases {
            assert_eq!(pool(c, &accounts, &raw), prefix_fails(), "{level:?}: {name}: the pool refuses it");
            let mut evm = evm_on(c, &accounts);
            let err = run(&mut evm, raw).expect_err(name);
            assert!(rule_text(err).contains("VerifyFailed"), "{level:?}: {name}");
            assert_eq!(nonce(&mut evm, v.address), 1, "{name}: nothing changed");
        }
        // The control: the account's own claim over this transaction.
        assert_eq!(pool(c, &accounts, &send(&v, nz(1))), Ok(()));
    }
}

// ---- A3: a DEFAULT frame with scope bits ----

#[test]
fn a3_a_default_frame_with_scope_bits_does_not_approve() {
    replay(a3);
}

fn a3(c: &ChainSettings) {
    for v in vectors().into_iter().take(2) {
        let key = v.key();
        let raw = signed_from(v.address, &*key, vec![f(Mode::Default, 3, Some(v.address), 40_000, &[]), call(APP, 100_000)], nz(1), MAX_FEE, |_, sig| sig);
        // The control: the test account approves in a DEFAULT frame with scope bits, so the same transaction is valid with its code at the sender.
        let test_account = code_account(&test_account_code(key.verifier(), key.key_hash()), BALANCE, nz(1));
        let mut control = evm_on(c, &world(vec![(v.address, test_account)]));
        let result = run(&mut control, raw.clone()).expect("the control is valid");
        assert_eq!(statuses(&result.ext), [1, 1, 1]);
        // The user account approves only in a VERIFY frame: the frame reverts, nothing is approved, and the SENDER frame has no approval to run on.
        let mut evm = evm_on(c, &world(vec![v.existing()]));
        let err = run(&mut evm, raw).expect_err("the DEFAULT frame approved nothing");
        assert!(rule_text(err).contains("SenderBeforeApproval"), "{:?}", v.level);
    }
}

// ---- A4: a SENDER frame of its own transaction to the account ----

#[test]
fn a4_a_sender_frame_of_its_own_transaction_to_the_account_stops_with_no_data_and_reverts_with_data() {
    replay(a4);
}

fn a4(c: &ChainSettings) {
    for v in vectors().into_iter().take(2) {
        let to_self = |data: &[u8]| signed_from(v.address, &*v.key(), vec![verify(), f(Mode::Sender, 0, Some(v.address), 100_000, data).value(5)], nz(1), MAX_FEE, |_, sig| sig);
        let mut evm = evm_on(c, &world(vec![v.existing()]));
        let result = run(&mut evm, to_self(&[])).expect("valid");
        assert_eq!(statuses(&result.ext), [1, 1, 1], "empty data: the frame succeeds");
        let mut evm = evm_on(c, &world(vec![v.existing()]));
        let result = run(&mut evm, to_self(&[1])).expect("the transaction stays valid");
        assert_eq!(statuses(&result.ext), [1, 1, 0], "one byte of data: the frame reverts");
        assert_eq!(nonce(&mut evm, v.address), 2);
    }
}

// ---- A5: transfers at the measured gas ----

#[test]
fn a5_a_type_2_transfer_succeeds_at_the_gas_of_the_path_and_fails_below_it() {
    replay(a5);
}

fn a5(c: &ChainSettings) {
    let g = FILE["transferGas"].as_u64().unwrap();
    let from = Address::new([0x99; 20]);
    let v = &vectors()[0];
    let transfer = |gas: u64| {
        let mut evm = evm_on(c, &world(vec![v.existing(), (from, eoa(u128::from(BALANCE)))]));
        let result = run_tx(&mut evm, &type_2_transfer(from, nz(0), v.address, gas, VALUE));
        (result.status, balance(&mut evm, v.address))
    };
    let held = U256::from(BALANCE);
    assert_eq!(transfer(21_000 + g), (true, held + U256::from(VALUE)), "21,000 + G");
    assert_eq!(transfer(21_000 + g - 1), (false, held), "21,000 + G - 1 fails and moves nothing");
    assert_eq!(transfer(21_000), (false, held), "21,000 fails and moves nothing");
    // Before the account exists the address has no code, and a transfer of 21,000 gas succeeds.
    let mut evm = evm_on(c, &world(vec![v.funded(), (from, eoa(u128::from(BALANCE)))]));
    let result = run_tx(&mut evm, &type_2_transfer(from, nz(0), v.address, 21_000, VALUE));
    assert!(result.status);
    assert_eq!(balance(&mut evm, v.address), U256::from(BALANCE) + U256::from(VALUE));
}

// ---- A7: as a sponsor ----

#[test]
fn a7_the_account_pays_for_another_account_only_with_its_own_claim() {
    replay(a7);
}

fn a7(c: &ChainSettings) {
    let all = vectors();
    let (sender, sponsor) = (&all[0], &all[3]);
    let accounts = world(vec![sender.existing(), sponsor.existing()]);
    let rest = || vec![f(Mode::Verify, 2, None, 40_000, &[]), f(Mode::Verify, 1, Some(sponsor.address), 40_000, &[]), pay_out()];
    let (sender_key, sponsor_key) = (sender.key(), sponsor.key());
    let both = proofs_tx(sender.address, &[Proof { key: &*sender_key, msg: None }, Proof { key: &*sponsor_key, msg: None }], rest(), nz(1));
    assert_eq!(pool(c, &accounts, &both), Ok(()));
    let mut evm = evm_on(c, &accounts);
    let result = run(&mut evm, both).expect("a sponsored send");
    assert_eq!(statuses(&result.ext), [1, 1, 1, 1, 1]);
    assert_eq!(result.ext.payer, sponsor.address, "the sponsor pays");
    assert_eq!(balance(&mut evm, sender.address), U256::from(BALANCE - VALUE), "the sender gave only the value");
    assert!(balance(&mut evm, sponsor.address) < U256::from(BALANCE), "the sponsor paid the fee");

    // Without the sponsor's claim over this transaction (the sender's own claim only, or the sponsor's over another message) the transaction is invalid.
    let other_message = keccak256(b"another message").0;
    for (name, proofs) in [
        ("no claim of the sponsor", vec![Proof { key: &*sender_key, msg: None }]),
        ("the sponsor's claim over another message", vec![Proof { key: &*sender_key, msg: None }, Proof { key: &*sponsor_key, msg: Some(other_message) }]),
    ] {
        let raw = proofs_tx(sender.address, &proofs, rest(), nz(1));
        assert_eq!(pool(c, &accounts, &raw), prefix_fails(), "{name}");
        let err = run(&mut evm_on(c, &accounts), raw).expect_err(name);
        assert!(rule_text(err).contains("VerifyFailed"), "{name}");
    }
}

// ---- A9: the deploy frame ----

#[test]
fn a9_the_deploy_limit_creates_the_account_and_one_gas_less_does_not() {
    replay(a9_limit);
}

fn a9_limit(c: &ChainSettings) {
    let limit = deploy_limit();
    for v in vectors() {
        let accounts = world(vec![v.funded()]);
        assert_eq!(pool(c, &accounts, &first_send(&v, limit)), Ok(()), "the pool admits the first send at L");
        let mut evm = evm_on(c, &accounts);
        let _ = run(&mut evm, first_send(&v, limit)).expect("valid at L");
        as_held(&mut evm, &v); // the block creates the account at L

        let short = first_send(&v, limit - 1);
        assert_eq!(pool(c, &accounts, &short), Err(Refusal::PrefixFails("frame 1 of the validation prefix failed".into())), "the pool refuses the first send at L - 1: the deploy frame fails");
        let mut evm = evm_on(c, &accounts);
        let err = run(&mut evm, short).expect_err("invalid at L - 1");
        assert!(rule_text(err).contains("VerifyFailed"), "the VERIFY frame has no code to approve");
        assert_eq!(code_hash_of(&mut evm, v.address), None, "nothing is created at L - 1");
    }
}

#[test]
fn a9_an_account_created_first_by_someone_else_makes_the_first_send_invalid_and_the_rebuilt_send_works() {
    replay(a9_other);
}

fn a9_other(c: &ChainSettings) {
    for v in vectors().into_iter().take(2) {
        let accounts = world(vec![v.funded(), (Address::new([0x99; 20]), eoa(u128::from(BALANCE)))]);
        // Anyone can call the deployer with the same salt and init code: a type 2 call creates the account.
        let mut evm = evm_on(c, &accounts);
        let mut data = vec![0u8; 32];
        data.extend_from_slice(&v.init);
        let created = run_tx(&mut evm, &type_2_call(Address::new([0x99; 20]), nz(0), deployer(), 300_000, &data));
        assert!(created.status);
        let after = world(vec![as_held(&mut evm, &v)]); // created by someone else
        assert_eq!(nonce(&mut evm, v.address), 1);

        let first = first_send(&v, deploy_limit());
        assert_eq!(pool(c, &after, &first), Err(Refusal::Nonce { have: 0, want: 1 }), "the nonce-0 send is refused");
        assert!(rule_text(run(&mut evm, first).expect_err("the nonce-0 send is invalid")).contains("WrongNonce"));

        let rebuilt = send(&v, nz(1));
        assert_eq!(pool(c, &after, &rebuilt), Ok(()), "the rebuilt send, with no deploy frame, is admitted");
        let result = run(&mut evm, rebuilt).expect("and executes");
        assert_eq!(statuses(&result.ext), [1, 1, 1]);
        assert_eq!(nonce(&mut evm, v.address), 2);
    }
}

// ---- the replay depends on the rows ----

/// Rule set 2 without a level's verifier row fails the first send of that level: the replay is on rule set 2 and reads the row.
#[test]
#[should_panic(expected = "the pool admits the first send of L65")]
fn the_replay_fails_without_the_row_of_the_65_verifier() {
    a1(&without(Level::L65));
}

#[test]
#[should_panic(expected = "the pool admits the first send of L87")]
fn the_replay_fails_without_the_row_of_the_87_verifier() {
    a1(&without(Level::L87));
}

// ---- A10: the address vectors ----

#[test]
fn a10_every_vector_is_what_key_generation_and_the_deployer_give() {
    let all = vectors();
    assert_eq!(all.len(), 6);
    for v in &all {
        let key = v.key();
        assert_eq!(key.pk(), v.public_key, "the public key of {:?} from its seed", v.level);
        assert_eq!(key.key_hash(), v.key_hash);
        assert_eq!(key.verifier(), Address::from_slice(&bytes(&FILE["levels"][v.level.name()]["verifier"])), "the level's verifier is the node's");
        assert_eq!(v.address, deployer().create2(B256::ZERO, keccak256(&v.init)), "the CREATE2 address of the init code at salt 0");
    }
    assert_eq!(all.iter().map(|v| v.address).collect::<std::collections::BTreeSet<_>>().len(), 6, "six addresses");
}
