// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The same claim is verified once in the node: the builder verifies a proof frame's claim when it builds a block, and the engine verifies it again when it imports the
//! block; the second time is answered from a bounded cache of verdicts keyed by everything the verdict depends on. The cache changes nothing a block can show (the same
//! gas, the same status, the same refusal), and the guest never uses it. One test, so that the count of verifications is nobody else's.
mod common;

use common::*;
use ostia_node::exec::claim_verifications;

#[test]
fn the_same_claim_is_verified_once_and_a_different_one_again() {
    let key = key65(41);
    let world = world65(&key, &[]);
    let raw = signed(&key, vec![verify(), call(APP, 100_000)], 1);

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
    let other = signed(&key, vec![verify(), call(APP, 100_000)], 2);
    let mut later = world65(&key, &[]);
    later[0].1.nonce = 2;
    run(&mut evm_at(T, &later), other).expect("valid");
    assert_eq!(claim_verifications(), before + 2);

    // A claim that fails is cached too, and fails again from the cache with the same refusal.
    let forged = signed_with(&key, vec![verify(), call(APP, 100_000)], 1, |_, mut sig| {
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
    let tight = signed(&Short(&key), vec![verify(), call(APP, 100_000)], 1);
    let err = run(&mut evm_at(T, &world), tight).expect_err("one gas short");
    assert!(rule_text(err).contains("ClaimFailed"));
    assert_eq!(claim_verifications(), n, "a frame whose gas is under the configured gas is refused before the ML-DSA check, and is not a verification");
    run(&mut evm_at(T, &world), raw.clone()).expect("the claim with enough gas still holds");
    assert_eq!(claim_verifications(), n, "and it is answered from the table");

    // A verdict that took no ML-DSA check is not kept: more of them than the table holds push nothing out. Proofs of the right length whose public key does not hash to
    // `key`, and frames whose gas is under the configured gas, each one distinct.
    let n = claim_verifications();
    for i in 0..300u32 {
        let wrong_key = signed(&Cheap { key: &key, wrong_key: Some(i), short: false }, vec![verify(), call(APP, 100_000)], 1);
        let err = run(&mut evm_at(T, &world), wrong_key).expect_err("a public key that is not the claim's");
        assert!(rule_text(err).contains("ClaimFailed"));
        let short = signed(&Cheap { key: &key, wrong_key: None, short: true }, vec![verify(), call(APP, 100_000 + u64::from(i))], 1);
        let err = run(&mut evm_at(T, &world), short).expect_err("one gas short");
        assert!(rule_text(err).contains("ClaimFailed"));
    }
    assert_eq!(claim_verifications(), n, "none of them reached the ML-DSA check");
    run(&mut evm_at(T, &world), raw).expect("the honest claim still holds");
    assert_eq!(claim_verifications(), n, "and its verdict was still in the table");
    run(&mut evm_at(T, &world), forged.clone()).expect_err("the forged claim fails");
    assert_eq!(claim_verifications(), n, "as was the forged claim's");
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
