// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The same claim is verified once in the node: the builder verifies a proof frame's claim when it builds a block, and the engine verifies it again when it imports the
//! block; the second time is answered from a bounded cache of verdicts keyed by everything the verdict depends on. The cache changes nothing a block can show (the same
//! gas, the same status, the same refusal), and the guest never uses it. One test, so that the count of verifications is nobody else's.
mod common;

use common::*;
use ostia_frames::{MlDsaSchedule, PriceEntry};
use ostia_node::{exec::claim_verifications, FrameEvmFactory};

#[test]
fn the_same_claim_is_verified_once_and_a_different_one_again() {
    let key = key65(41);
    let world = world65(&key, &[]);
    let raw = signed(&key, vec![verify(), call(APP, 100_000)], nz(1));

    let before = claim_verifications();
    // The builder.
    let started = std::time::Instant::now();
    let built = run(&mut evm_at(T, &world), raw.clone()).expect("valid");
    let first = started.elapsed();
    assert_eq!(claim_verifications(), before + 1, "the first run verifies");
    // The import: the same transaction in a fresh EVM.
    let started = std::time::Instant::now();
    let imported = run(&mut evm_at(T, &world), raw.clone()).expect("valid");
    eprintln!("the transaction: {first:?} when the claim is verified, {:?} when the verdict is remembered", started.elapsed());
    assert_eq!(claim_verifications(), before + 1, "the second run asks the cache");
    assert_eq!(statuses(&built.ext), statuses(&imported.ext));
    assert_eq!(built.ext.frames[0].gas_used, imported.ext.frames[0].gas_used, "a hit costs what a miss costs");

    // Another message (another nonce, so another signature hash) is another claim.
    let other = signed(&key, vec![verify(), call(APP, 100_000)], nz(2));
    let mut later = world65(&key, &[]);
    later[0].1.nonce = 2;
    run(&mut evm_at(T, &later), other).expect("valid");
    assert_eq!(claim_verifications(), before + 2);

    // A claim that fails is cached too, and fails again from the cache with the same refusal.
    let forged = signed_with(&key, vec![verify(), call(APP, 100_000)], nz(1), |_, mut sig| {
        sig[2016] ^= 1;
        sig
    });
    let n = claim_verifications();
    for _ in 0..2 {
        let err = run(&mut evm_at(T, &world), forged.clone()).expect_err("forged");
        assert!(rule_text(err).contains("ClaimFailed"));
    }
    assert_eq!(claim_verifications(), n + 1, "a forged claim is verified once");

    // What the verdict depends on is in the key: the same claim with the proof frame's limit one under the level's gas is its own entry and fails, though the claim
    // with enough gas still holds.
    let n = claim_verifications();
    let tight = signed(&Short(&key), vec![verify(), call(APP, 100_000)], nz(1));
    let err = run(&mut evm_at(T, &world), tight).expect_err("one gas short");
    assert!(rule_text(err).contains("ClaimFailed"));
    assert_eq!(claim_verifications(), n, "a frame whose gas is under the configured gas is refused before the ML-DSA check, and is not a verification");
    run(&mut evm_at(T, &world), raw.clone()).expect("the claim with enough gas still holds");
    assert_eq!(claim_verifications(), n, "and it is answered from the table");

    // A verdict that took no ML-DSA check is not kept: more of them than the table holds push nothing out. Proofs of the right length whose public key does not hash to
    // `key`, and frames whose gas is under the configured gas, each one distinct.
    let n = claim_verifications();
    for i in 0..300u32 {
        let wrong_key = signed(&Cheap { key: &key, wrong_key: Some(i), short: false }, vec![verify(), call(APP, 100_000)], nz(1));
        let err = run(&mut evm_at(T, &world), wrong_key).expect_err("a public key that is not the claim's");
        assert!(rule_text(err).contains("ClaimFailed"));
        let short = signed(&Cheap { key: &key, wrong_key: None, short: true }, vec![verify(), call(APP, 100_000 + u64::from(i))], nz(1));
        let err = run(&mut evm_at(T, &world), short).expect_err("one gas short");
        assert!(rule_text(err).contains("ClaimFailed"));
    }
    assert_eq!(claim_verifications(), n, "none of them reached the ML-DSA check");
    run(&mut evm_at(T, &world), raw.clone()).expect("the honest claim still holds");
    assert_eq!(claim_verifications(), n, "and its verdict was still in the table");
    run(&mut evm_at(T, &world), forged.clone()).expect_err("the forged claim fails");
    assert_eq!(claim_verifications(), n, "as was the forged claim's");

    // The ML-DSA settings in force are part of the key: the same claim under other settings is verified again, whether the other settings change what the check costs...
    let n = claim_verifications();
    let mut dearer = mldsa_settings();
    dearer.per_word += 1;
    let under_dearer = FrameEvmFactory::new(Some(dearer)).with_frames(Some(frame_settings()));
    run(&mut evm_at_with(&under_dearer, T, &world), raw.clone()).expect("the claim holds under the other settings");
    assert_eq!(claim_verifications(), n + 1, "the same claim under other ML-DSA settings is verified again");
    run(&mut evm_at_with(&under_dearer, T, &world), raw.clone()).expect("and again");
    run(&mut evm_at(T, &world), raw).expect("the claim under the first settings still holds");
    assert_eq!(claim_verifications(), n + 1, "each settings has its own entry, and both are remembered");

    // The settings in force are those of the block's time (prices no earlier case used, so the entry is new): a claim verified in a block before a price change is verified again in a block after it, and not again in
    // another block under the same prices.
    let schedule = MlDsaSchedule::new(mldsa_settings(), &[PriceEntry { time: T + 10, base44: 39_168, base65: 65_720, base87: 112_000, per_word: 44 }]).expect("a schedule");
    let scheduled = FrameEvmFactory::from_schedule(Some(schedule), None).with_frames(Some(frame_settings()));
    let again = signed(&key, vec![verify(), call(APP, 100_000)], nz(1));
    run(&mut evm_at_with(&scheduled, T, &world), again.clone()).expect("a block before the price change");
    let n = claim_verifications();
    run(&mut evm_at_with(&scheduled, T + 10, &world), again.clone()).expect("a block at the price change");
    assert_eq!(claim_verifications(), n + 1, "the same claim in a block under other prices is verified again");
    run(&mut evm_at_with(&scheduled, T + 11, &world), again).expect("a later block under the same prices");
    assert_eq!(claim_verifications(), n + 1, "and a block under the same prices answers from the table");

    // ...or whether the level is served at all: ML-DSA-87 claim holds with the level and fails without it, and neither answer is taken for the other.
    let key87 = key87(42);
    let world87 = vec![
        (SENDER, code_account(&test_account_code(key87.verifier(), key87.key_hash()), 1_000_000_000_000_000_000, nz(1))),
        (COINBASE, eoa(0)),
        (APP, code_account(STORE, 0, nz(1))),
    ];
    let raw87 = signed(&key87, vec![verify(), call(APP, 100_000)], nz(1));
    let n = claim_verifications();
    run(&mut evm_at(T, &world87), raw87.clone()).expect("the ML-DSA-87 claim holds where the level is served");
    assert_eq!(claim_verifications(), n + 1);
    let mut without_87 = mldsa_settings();
    without_87.l87 = None;
    let under_none = FrameEvmFactory::new(Some(without_87)).with_frames(Some(frame_settings()));
    let err = run(&mut evm_at_with(&under_none, T, &world87), raw87.clone()).expect_err("the level is not served");
    assert!(rule_text(err).contains("ClaimFailed"));
    assert_eq!(claim_verifications(), n + 2, "the verdict of the first settings is not the verdict of the second");
    run(&mut evm_at(T, &world87), raw87).expect("the first settings still hold");
    assert_eq!(claim_verifications(), n + 2, "and each verdict is remembered under its own settings");

    // The SLH-DSA settings in force are part of the key too, field by field (S6): the same `0x7715` claim under other settings, or with none, is verified again, and each
    // verdict is remembered under its own settings.
    let key128 = key128s(43);
    let world128 = vec![
        (SENDER, code_account(&test_account_code(key128.verifier(), key128.key_hash()), 1_000_000_000_000_000_000, nz(1))),
        (COINBASE, eoa(0)),
        (APP, code_account(STORE, 0, nz(1))),
    ];
    let raw128 = signed(&key128, vec![verify(), call(APP, 100_000)], nz(1));
    let t2 = T + 10;
    let n = claim_verifications();
    run(&mut evm_at_with(&factory_2(t2), t2, &world128), raw128.clone()).expect("the SLH-DSA-SHA2-128s claim holds");
    assert_eq!(claim_verifications(), n + 1);
    run(&mut evm_at_with(&factory_2(t2), t2, &world128), raw128.clone()).expect("and again");
    assert_eq!(claim_verifications(), n + 1, "the second run asks the cache");
    let mut dearer = slhdsa_settings();
    dearer.per_word += 1;
    let dear = FrameEvmFactory::from_schedule(Some(MlDsaSchedule::single(mldsa_settings())), Some(ostia_slhdsa::Settings { time: t2, ..dearer })).with_frames(Some(frame_settings_2(t2)));
    run(&mut evm_at_with(&dear, t2, &world128), raw128.clone()).expect("the claim holds under the other settings");
    assert_eq!(claim_verifications(), n + 2, "the same claim under other SLH-DSA settings is verified again");
    // The rule set holds the row and the chain has no `ostiaSlhDsa` (the reader refuses this config; the factory fails closed): the claim fails, and that verdict is not the first's.
    let without = FrameEvmFactory::from_schedule(Some(MlDsaSchedule::single(mldsa_settings())), None).with_frames(Some(frame_settings_2(t2)));
    let err = run(&mut evm_at_with(&without, t2, &world128), raw128.clone()).expect_err("no SLH-DSA settings");
    assert!(rule_text(err).contains("ClaimFailed"));
    assert_eq!(claim_verifications(), n + 3, "the verdict of the first settings is not the verdict of none");
    run(&mut evm_at_with(&factory_2(t2), t2, &world128), raw128).expect("the first settings still hold");
    assert_eq!(claim_verifications(), n + 3, "and each verdict is remembered under its own settings");
}

/// The key of the test, with a proof frame whose limit is one gas short.
struct Short<'a>(&'a Key65);

impl Signer for Short<'_> {
    fn verifier(&self) -> alloy_primitives::Address {
        self.0.verifier()
    }
    fn pk(&self) -> Vec<u8> {
        self.0.pk()
    }
    fn sign(&self, msg: &[u8]) -> Vec<u8> {
        self.0.sign(msg)
    }
    fn limit(&self) -> u64 {
        self.0.limit() - 1
    }
}

/// A claim that is refused before the ML-DSA check, and costs nothing to make: the signature is zeros. With `wrong_key`, the claimed key is another one; with `short`,
/// the proof frame's limit is one gas short.
struct Cheap<'a> {
    key: &'a Key65,
    wrong_key: Option<u32>,
    short: bool,
}

impl Signer for Cheap<'_> {
    fn verifier(&self) -> alloy_primitives::Address {
        self.key.verifier()
    }
    fn pk(&self) -> Vec<u8> {
        self.key.pk()
    }
    fn sign(&self, _: &[u8]) -> Vec<u8> {
        vec![0; self.key.sign(&[0; 32]).len()]
    }
    fn limit(&self) -> u64 {
        self.key.limit() - u64::from(self.short)
    }
    fn key_hash(&self) -> [u8; 32] {
        match self.wrong_key {
            Some(i) => {
                let mut h = [0xee; 32];
                h[..4].copy_from_slice(&i.to_be_bytes());
                h
            }
            None => self.key.key_hash(),
        }
    }
}
