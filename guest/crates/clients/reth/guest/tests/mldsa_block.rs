// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! A block before the release replays unchanged under the price list: the same block, with calls to 0x12 and 0x13 at a time before the release, goes through the guest's
//! own validation under the genesis without the price list and under the genesis with it (the release later), and both give the hash the test's own roots make: the
//! same receipts, the same gas used and the same state root. From the release the same block is refused under the list (its gas is the old prices').

mod block;
mod common;

use alloy_consensus::{Receipt, ReceiptEnvelope, ReceiptWithBloom, SignableTransaction, TxLegacy};
use alloy_eips::Encodable2718;
use alloy_primitives::{Address, Bloom, Bytes, Log, Signature, TxKind, B256, U256};
use block::*;
use common::CHAIN_ID;
use guest_reth::frame::OstiaTx;
use k256::ecdsa::SigningKey;
use stateless_reth::UncompressedPublicKey;

const GAS_PRICE: u128 = 100;
const MLDSA: &str = include_str!("../../../../../mldsa/vectors/mldsa.json");

fn key() -> SigningKey {
    SigningKey::from_slice(&[0x42u8; 32]).unwrap()
}

fn address_of(k: &SigningKey) -> (Address, UncompressedPublicKey) {
    let point = k.verifying_key().to_encoded_point(false);
    let bytes: [u8; 65] = point.as_bytes().try_into().unwrap();
    (Address::from_raw_public_key(&bytes[1..]), UncompressedPublicKey(bytes))
}

fn sign_hash(k: &SigningKey, hash: B256) -> Signature {
    let (sig, rec) = k.sign_prehash_recoverable(hash.as_slice()).unwrap();
    Signature::from_signature_and_parity(sig, rec.is_y_odd())
}

/// The vectors of `mldsa.json` at `addr` (as `0x12`), with a valid signature first and then the others: (input, the word's last byte).
fn vectors(addr: &str) -> Vec<(Vec<u8>, u8)> {
    let doc: serde_json::Value = serde_json::from_str(MLDSA).unwrap();
    doc["vectors"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["addr"] == addr)
        .map(|v| {
            let word = alloy_primitives::hex::decode(v["output"].as_str().unwrap()).unwrap();
            (alloy_primitives::hex::decode(v["input"].as_str().unwrap()).unwrap(), word[31])
        })
        .collect()
}

/// The chain config of the guest with `ostiaMlDsa` as the genesis today has it (the first entry's prices; 0x14 and the first rule set from `release`), and with the price
/// list of the release when `prices` is set.
fn config(release: u64, prices: bool) -> alloy_genesis::ChainConfig {
    let mut c = chain_config(release);
    let mut mldsa = serde_json::json!({ "time": 0, "base44": 39168, "base65": 65720, "perWord": 42, "time87": release, "base87": 112000 });
    if prices {
        mldsa["prices"] = serde_json::json!([{ "time": release, "base44": 23906, "base65": 37287, "base87": 56743, "perWord": 6 }]);
    }
    c.extra_fields.insert("ostiaMlDsa".into(), mldsa);
    c
}

/// What a transaction straight to a precompile with this input uses: the intrinsic gas and the precompile's, or the calldata floor (EIP-7623) if that is higher.
fn used(price: u64, input: &[u8]) -> u64 {
    let zeros = input.iter().filter(|b| **b == 0).count() as u64;
    let ones = input.len() as u64 - zeros;
    (21_000 + 4 * zeros + 16 * ones + price).max(21_000 + 10 * (zeros + 4 * ones))
}

/// The memory expansion gas of `n` bytes from nothing (3 per word and the square of the words over 512).
fn memory(n: u64) -> u64 {
    let words = n.div_ceil(32);
    3 * words + words * words / 512
}

/// A contract that calls the precompile at `addr` with `n` zero bytes of memory as its input (the call has no calldata of its own, so the calldata floor does not bind: the
/// transaction costs what the precompile is priced at): `PUSH1 0, PUSH1 0, PUSH2 n, PUSH1 0, PUSH1 0, PUSH1 addr, GAS, CALL, POP, STOP`.
fn caller_code(addr: u8, n: u16) -> Vec<u8> {
    vec![0x60, 0x00, 0x60, 0x00, 0x61, (n >> 8) as u8, n as u8, 0x60, 0x00, 0x60, 0x00, 0x60, addr, 0x5a, 0xf1, 0x50, 0x00]
}

/// What a transaction to such a contract uses: 21,000, six pushes (18), GAS (2), the CALL's warm access (100) and the memory it expands, the precompile's gas, and the POP (2).
fn used_via(price: u64, n: u64) -> u64 {
    21_000 + 18 + 2 + 100 + memory(n) + price + 2
}

const CALLER12: Address = Address::new([0xa2; 20]);
const CALLER13: Address = Address::new([0xa3; 20]);
/// The input length of the contract's calls: the fixed part of the level and one message word (as in the vectors).
const LEN12: u64 = 1312 + 2420 + 32;
const LEN13: u64 = 1952 + 3309 + 32;

/// A block of four transactions from one key: straight to 0x12 (a valid signature), straight to 0x13 (a valid signature), and through a contract to 0x12 and to 0x13 (zero
/// input of the right length, so the answer is word 0). The first two are at the calldata floor, the last two at the precompile's price: `gas_of(addr, input length)` is
/// that price. The roots are what the test works out for itself.
fn expected(price_of: impl Fn(u8, u64) -> u64) -> (Expected, Vec<Option<UncompressedPublicKey>>) {
    let k = key();
    let (from, pk) = address_of(&k);
    // valid signatures over a 32-byte message, as the contracts' calls have an input of that length
    let valid12 = vectors("0x12").into_iter().find(|v| v.1 == 1 && v.0.len() as u64 == LEN12).unwrap().0;
    let valid13 = vectors("0x13").into_iter().find(|v| v.1 == 1 && v.0.len() as u64 == LEN13).unwrap().0;
    // (to, calldata, gas the transaction uses)
    let calls: Vec<(Address, Vec<u8>, u64)> = vec![
        (Address::with_last_byte(0x12), valid12.clone(), used(price_of(0x12, LEN12), &valid12)),
        (Address::with_last_byte(0x13), valid13.clone(), used(price_of(0x13, LEN13), &valid13)),
        (CALLER12, vec![], used_via(price_of(0x12, LEN12), LEN12)),
        (CALLER13, vec![], used_via(price_of(0x13, LEN13), LEN13)),
    ];
    let mut txs = vec![];
    let mut receipts = vec![];
    let mut cumulative = 0u64;
    for (nonce, (to, input, gas)) in calls.iter().enumerate() {
        let tx = TxLegacy {
            chain_id: Some(CHAIN_ID),
            nonce: nonce as u64,
            gas_price: GAS_PRICE,
            gas_limit: 2_000_000,
            to: TxKind::Call(*to),
            value: U256::ZERO,
            input: Bytes::copy_from_slice(input),
        };
        let signed = tx.clone().into_signed(sign_hash(&k, tx.signature_hash()));
        txs.push(OstiaTx::Eth(alloy_consensus::EthereumTxEnvelope::Legacy(signed)));
        cumulative += gas;
        let r = Receipt { status: true.into(), cumulative_gas_used: cumulative, logs: Vec::<Log>::new() };
        receipts.push(ReceiptEnvelope::Legacy(ReceiptWithBloom::new(r, Bloom::ZERO)).encoded_2718());
    }
    let funds = U256::from(10u128.pow(18));
    let mut pre = State::new();
    pre.insert(from, Acct { nonce: 0, balance: funds, ..Default::default() });
    pre.insert(CALLER12, Acct { nonce: 1, code: caller_code(0x12, LEN12 as u16), ..Default::default() });
    pre.insert(CALLER13, Acct { nonce: 1, code: caller_code(0x13, LEN13 as u16), ..Default::default() });
    let mut post = pre.clone();
    // The sender pays the gas price for each unit; the base fee is burned and the rest is the coinbase's.
    post.insert(from, Acct { nonce: calls.len() as u64, balance: funds - U256::from(cumulative as u128 * GAS_PRICE), ..Default::default() });
    post.insert(COINBASE, Acct { balance: U256::from(cumulative as u128 * (GAS_PRICE - common::BASE_FEE as u128)), ..Default::default() });
    (Expected { pre, post, txs, receipts, logs: vec![], gas_used: cumulative }, vec![Some(pk.clone()), Some(pk.clone()), Some(pk.clone()), Some(pk)])
}

/// The first entry's price of the precompile at `addr` for an input of `len` bytes.
fn first_entry_price(addr: u8, len: u64) -> u64 {
    let s = ostia_mldsa::Settings { time: 0, base44: 39_168, base65: 65_720, per_word: 42, l87: None };
    ostia_mldsa::gas(addr, &s, len as usize)
}

/// The price of the release.
fn release_price(addr: u8, len: u64) -> u64 {
    let s = ostia_mldsa::Settings { time: 0, base44: 23_906, base65: 37_287, per_word: 6, l87: None };
    ostia_mldsa::gas(addr, &s, len as usize)
}

#[test]
fn a_block_before_the_release_is_the_same_block_under_the_price_list() {
    let (e, keys) = expected(first_entry_price);
    // Before the release (a time between the parent's and the release).
    let time = PARENT_TIME + 1;
    assert!(time < RULES_TIME);
    let built = build(&e, time);
    let want = built.block.header.hash_slow();
    let plain = validate(built.block.clone(), keys.clone(), built.witness.clone(), &config(RULES_TIME, false)).expect("the genesis without the list accepts the block");
    let listed = validate(built.block.clone(), keys.clone(), built.witness.clone(), &config(RULES_TIME, true)).expect("the genesis with the list accepts the block");
    // Both give the hash of the header the test built: the receipts root, the gas used and the state root are the test's own.
    assert_eq!(plain, want);
    assert_eq!(listed, want);
    assert!(built.block.header.gas_used > 200_000, "the calls did run: {}", built.block.header.gas_used);
}

#[test]
fn the_same_block_from_the_release_is_refused_under_the_list_for_its_gas() {
    // The control: the list is not ignored. At the release the entry's prices apply, and the block that holds the first entry's gas no longer matches.
    let (e, keys) = expected(first_entry_price);
    let built = build(&e, RULES_TIME);
    assert!(validate(built.block.clone(), keys.clone(), built.witness.clone(), &config(RULES_TIME, false)).is_ok(), "without the list the prices do not change");
    assert!(validate(built.block.clone(), keys.clone(), built.witness.clone(), &config(RULES_TIME, true)).is_err());
    // A block with the release's gas is the one the list accepts at the release.
    let (e, keys) = expected(release_price);
    let built = build(&e, RULES_TIME);
    assert_eq!(validate(built.block.clone(), keys, built.witness, &config(RULES_TIME, true)).expect("accepted"), built.block.header.hash_slow());
}
