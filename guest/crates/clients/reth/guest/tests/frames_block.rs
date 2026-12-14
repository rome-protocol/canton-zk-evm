// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! A block that holds a frame transaction, through the guest's own validation (witness, execution, roots): the same state root and the
//! same receipts root as the test works out for itself, and, for each invalid case, a refusal by the name of the rule and not by a missing
//! witness node or a root that no longer matches. Blocks of types 0 to 4 give the same result as with Ethereum's own EVM configuration.

mod block;
mod common;

use alloy_consensus::{Receipt, ReceiptEnvelope, ReceiptWithBloom, SignableTransaction, TxEip1559, TxLegacy};
use alloy_eips::Encodable2718;
use alloy_primitives::{Address, Bloom, Bytes, Log, LogData, Signature, TxKind, B256, U256};
use block::*;
use common::*;
use guest_reth::frame::{FrameTransaction, OstiaTx};
use k256::ecdsa::SigningKey;
use ostia_frames::{encode_receipt, receipt_len, FrameReceipt, Mode, Status};
use stateless_reth::UncompressedPublicKey;

const SENDER: u8 = 0x51;
const APP: u8 = 0x61;

fn eth(n: u128) -> U256 {
    U256::from(n)
}

fn core_gas(tx: &Tx) -> ostia_frames::Anchors {
    let raw = tx.encode();
    let d = ostia_frames::decode(&raw).unwrap();
    ostia_frames::anchors(&d, &ostia_frames::Rules { entry: frame_settings().entries[0], mldsa: mldsa_settings(), slhdsa: None }).unwrap()
}

fn frame_tx(tx: &Tx) -> OstiaTx {
    OstiaTx::Frame(FrameTransaction::new(Bytes::from(tx.encode())))
}

/// `SSTORE(0, 5)` then `LOG0` with no data: the app of the block tests.
fn app_code() -> Vec<u8> {
    Asm::new().p1(5).store(0).p1(0).p1(0).op(LOG0).op(STOP).code()
}

const APP_GAS: u64 = 2_600 + 3 + 3 + 22_100 + 3 + 3 + 375; // entry, two pushes, a cold SSTORE of a fresh slot, two pushes, LOG0
const VERIFY_GAS: u64 = 100 + 46; // the test account's approval

fn log_of_app() -> Log {
    Log { address: addr(APP), data: LogData::new_unchecked(vec![], Bytes::new()) }
}

fn payload(cumulative: u64, payer: Address, frames: &[(Status, u64, Vec<u8>)]) -> Vec<u8> {
    let frames: Vec<FrameReceipt<'_>> = frames
        .iter()
        .map(|(s, g, l)| FrameReceipt { status: *s, gas_used_execution: *g, gas_used_state: 0, logs_rlp: l })
        .collect();
    let mut out = vec![0u8; receipt_len(cumulative, &payer.0 .0, &frames)];
    encode_receipt(cumulative, &payer.0 .0, &frames, &mut out).unwrap();
    out
}

/// The valid block: an ML-DSA-65 send, `[proof, VERIFY, SENDER call]`, and what it leaves.
struct Valid {
    expected: Expected,
    tx: Tx,
}

fn valid_block(level: Level) -> Valid {
    let pq = Pq::new(level, 1);
    let mut tx = Tx::new(addr(SENDER), 1, vec![proof_frame(level), F::verify(), F::call(addr(APP), 100_000)]);
    sign(&mut tx, &pq, 0);

    // Gas: the proof frame is charged its limit; the others what they used; the calldata floor binds for a proof this size.
    let a = core_gas(&tx);
    let unused = (100_000 - VERIFY_GAS) + (100_000 - APP_GAS);
    let gas_used = (a.standard_gas_limit - unused).max(a.calldata_floor);
    assert_eq!(gas_used, a.calldata_floor);

    let mut pre = State::new();
    pre.insert(addr(SENDER), Acct { nonce: 1, balance: eth(10u128.pow(18)), code: account_code(level, pq.key_hash()), ..Default::default() });
    pre.insert(addr(APP), Acct { nonce: 1, code: app_code(), ..Default::default() });

    let mut post = pre.clone();
    let paid = U256::from(gas_used) * U256::from(BASE_FEE + 2);
    let s = post.get_mut(&addr(SENDER)).unwrap();
    s.nonce = 2;
    s.balance -= paid;
    post.get_mut(&addr(APP)).unwrap().storage.insert(U256::ZERO, U256::from(5));
    post.insert(COINBASE, Acct { balance: U256::from(gas_used) * U256::from(2), ..Default::default() });

    let mut one_log = Vec::new();
    alloy_rlp::encode_list::<Log, Log>(&[log_of_app()], &mut one_log);
    let receipt = payload(
        gas_used,
        addr(SENDER),
        &[(Status::Success, level.limit(), vec![0xc0]), (Status::Success, VERIFY_GAS, vec![0xc0]), (Status::Success, APP_GAS, one_log)],
    );
    Valid {
        expected: Expected { pre, post, txs: vec![frame_tx(&tx)], receipts: vec![receipt], logs: vec![log_of_app()], gas_used },
        tx,
    }
}

#[test]
fn a_block_with_an_ml_dsa_65_send_has_the_state_root_and_the_receipts_root_the_test_works_out() {
    let v = valid_block(Level::L65);
    let built = build(&v.expected, BLOCK_TIME);
    let want = built.block.header.hash_slow();
    let got = validate(built.block, vec![None], built.witness, &chain_config(RULES_TIME)).expect("a valid block");
    assert_eq!(got, want);
}

#[test]
fn the_same_with_ml_dsa_87() {
    let v = valid_block(Level::L87);
    let built = build(&v.expected, BLOCK_TIME);
    let want = built.block.header.hash_slow();
    assert_eq!(validate(built.block, vec![None], built.witness, &chain_config(RULES_TIME)).unwrap(), want);
}

#[test]
fn a_wrong_receipts_root_or_state_root_is_refused_for_what_it_is() {
    let v = valid_block(Level::L65);
    let mut built = build(&v.expected, BLOCK_TIME);
    built.block.header.receipts_root = B256::repeat_byte(1);
    let e = validate(built.block, vec![None], built.witness, &chain_config(RULES_TIME)).unwrap_err();
    assert!(e.contains("ConsensusValidationFailed") && e.contains("BodyReceiptRootDiff"), "{e}");
    let mut built = build(&v.expected, BLOCK_TIME);
    built.block.header.state_root = B256::repeat_byte(2);
    let e = validate(built.block, vec![None], built.witness, &chain_config(RULES_TIME)).unwrap_err();
    assert!(e.contains("PostStateRootMismatch"), "{e}");
}

/// A block whose one transaction is `tx`, on the valid block's pre-state: refused, by the rule `name`, in execution.
fn refused(tx: &Tx, name: &str, rules_time: u64, block_time: u64) {
    let mut v = valid_block(Level::L65);
    v.expected.txs = vec![frame_tx(tx)];
    let built = build(&v.expected, block_time);
    let e = validate(built.block, vec![None], built.witness, &chain_config(rules_time)).unwrap_err();
    assert!(e.starts_with("StatelessExecutionFailed") && e.contains("EVM reported invalid transaction") && e.contains(&format!("): {name}")), "{name}: {e}");
}

fn good() -> Tx {
    valid_block(Level::L65).tx
}

#[test]
fn the_valid_twin_is_the_one_that_the_invalid_cases_change() {
    let v = valid_block(Level::L65);
    let built = build(&v.expected, BLOCK_TIME);
    assert!(validate(built.block, vec![None], built.witness, &chain_config(RULES_TIME)).is_ok());
}

#[test]
fn bad_proofs_are_refused_as_failed_claims() {
    let level = Level::L65;
    let pq = Pq::new(level, 1);
    // A forged signature, one bit changed.
    let mut t = good();
    let last = t.frames[0].data.len() - 1;
    t.frames[0].data[last] ^= 1;
    refused(&t, "ClaimFailed", RULES_TIME, BLOCK_TIME);
    // A proof one byte short and one byte long.
    for len in [level.proof_len() - 1, level.proof_len() + 1] {
        let mut t = good();
        let mut d = pq.key_hash().to_vec();
        d.extend_from_slice(&[0u8; 32]);
        d.extend_from_slice(&vec![7u8; len]);
        t.frames[0].data = d;
        refused(&t, "ClaimFailed", RULES_TIME, BLOCK_TIME);
    }
    // A limit one below the verifier's gas and the warm access.
    let mut t = good();
    t.frames[0].exec = level.limit() - 1;
    sign(&mut t, &pq, 0);
    refused(&t, "ClaimFailed", RULES_TIME, BLOCK_TIME);
    // A wrong key hash: the key hash is the claim's, and the proof is another key's.
    let other = Pq::new(level, 2);
    let mut t = good();
    t.frames[0].data = other.proof_data(&t, 0);
    t.frames[0].data[..32].copy_from_slice(pq.key_hash().as_slice());
    refused(&t, "ClaimFailed", RULES_TIME, BLOCK_TIME);
    // The other level's proof sent to this level's address.
    let pq87 = Pq::new(Level::L87, 1);
    let mut t = good();
    t.frames[0].data = pq87.proof_data(&t, 0);
    refused(&t, "ClaimFailed", RULES_TIME, BLOCK_TIME);
    // A well formed proof to each of the EIP's own three addresses.
    for last in [0xa1u8, 0xa2, 0xa3] {
        let mut a = [0u8; 20];
        a[18] = 0x81;
        a[19] = last;
        let mut t = good();
        t.frames[0].target = Some(Address::new(a));
        refused(&t, "ClaimFailed", RULES_TIME, BLOCK_TIME);
    }
}

#[test]
fn a_claim_that_is_not_the_accounts_leaves_the_verify_frame_to_revert() {
    // The account tests another key's claim: the proof holds, but not the claim the account approves on.
    let level = Level::L65;
    let other = Pq::new(level, 2);
    let mut t = good();
    t.frames[0].data = other.proof_data(&t, 0);
    refused(&t, "VerifyFailed", RULES_TIME, BLOCK_TIME);
}

#[test]
fn bad_approvals_and_orders() {
    // Each case changes one thing and signs the changed transaction, so that the proof holds and it is the rule under test that refuses.
    let pq = Pq::new(Level::L65, 1);
    // No payer: the VERIFY frame approves execution only.
    let mut t = good();
    t.frames[1].flags = 2;
    sign(&mut t, &pq, 0);
    refused(&t, "NoPayer", RULES_TIME, BLOCK_TIME);
    // A SENDER frame before the approval.
    let mut t = good();
    t.frames.swap(1, 2);
    sign(&mut t, &pq, 0);
    refused(&t, "SenderBeforeApproval", RULES_TIME, BLOCK_TIME);
    // A VERIFY frame that reverts: an account with no code, whose default code cannot approve.
    let mut t = good();
    t.sender = addr(0x52);
    t.nonce = 0;
    sign(&mut t, &pq, 0);
    refused(&t, "VerifyFailed", RULES_TIME, BLOCK_TIME);
}

#[test]
fn bad_nonce_fee_static_rules_and_time() {
    for nonce in [0, 2] {
        let mut t = good();
        t.nonce = nonce;
        refused(&t, "WrongNonce", RULES_TIME, BLOCK_TIME);
    }
    let mut t = good();
    t.max_fee = 1;
    refused(&t, "InsufficientMaxFee", RULES_TIME, BLOCK_TIME);
    // A state limit in any frame: the proof frame's is the first one the rules look at.
    let mut t = good();
    t.state_limit = 1;
    refused(&t, "ProofStateGas", RULES_TIME, BLOCK_TIME);
    let mut blob = vec![0xa0, 1];
    blob.extend_from_slice(&[7u8; 31]);
    let mut t = good();
    t.blob_raw = blob;
    refused(&t, "BlobsNotEmpty", RULES_TIME, BLOCK_TIME);
    // A transaction before the first rule set's time is invalid in the block: the same valid block, with the rule set starting after it.
    refused(&good(), "NotActive", BLOCK_TIME + 1, BLOCK_TIME);
}

/// `nonce_keys` is the second item of the payload: any content in it is invalid.
#[test]
fn nonce_keys_that_are_not_empty_are_refused() {
    let raw = good().encode();
    // Decode the payload's items, change the second, and write the list again.
    let body = &raw[1..];
    let mut buf = body;
    let header = alloy_rlp::Header::decode(&mut buf).unwrap();
    assert!(header.list);
    let mut items: Vec<Vec<u8>> = vec![];
    let mut rest = &buf[..header.payload_length];
    while !rest.is_empty() {
        let mut probe = rest;
        let h = alloy_rlp::Header::decode(&mut probe).unwrap();
        let n = (rest.len() - probe.len()) + h.payload_length;
        items.push(rest[..n].to_vec());
        rest = &rest[n..];
    }
    assert_eq!(items[1], vec![0xc0]);
    items[1] = vec![0xc1, 0x01];
    let payload_len: usize = items.iter().map(Vec::len).sum();
    let mut out = vec![0x06];
    alloy_rlp::Header { list: true, payload_length: payload_len }.encode(&mut out);
    for i in &items {
        out.extend_from_slice(i);
    }
    let mut v = valid_block(Level::L65);
    v.expected.txs = vec![OstiaTx::Frame(FrameTransaction::new(Bytes::from(out)))];
    let built = build(&v.expected, BLOCK_TIME);
    let e = validate(built.block, vec![None], built.witness, &chain_config(RULES_TIME)).unwrap_err();
    assert!(e.contains("): NonceKeysNotEmpty"), "{e}");
}

#[test]
fn a_transaction_that_does_not_decode_is_refused_by_the_decoders_rule() {
    // A type byte and a payload that is not a frame transaction.
    let mut v = valid_block(Level::L65);
    v.expected.txs = vec![OstiaTx::Frame(FrameTransaction::new(Bytes::from(vec![0x06, 0xc1, 0x01])))];
    let built = build(&v.expected, BLOCK_TIME);
    let e = validate(built.block, vec![None], built.witness, &chain_config(RULES_TIME)).unwrap_err();
    assert!(e.contains("EVM reported invalid transaction") && e.contains("Rlp("), "{e}");
}

#[test]
fn the_keys_pair_with_the_transactions_none_for_a_frame_transaction_and_one_for_each_other() {
    let v = valid_block(Level::L65);
    let built = build(&v.expected, BLOCK_TIME);
    // A key for a frame transaction.
    let e = validate(built.block.clone(), vec![Some(UncompressedPublicKey([4u8; 65]))], built.witness.clone(), &chain_config(RULES_TIME)).unwrap_err();
    assert!(e.contains("KeyPairing"), "{e}");
    // No entry at all.
    let e = validate(built.block, vec![], built.witness, &chain_config(RULES_TIME)).unwrap_err();
    assert!(e.contains("Number of public keys must match number of transactions"), "{e}");
}

#[test]
fn a_frame_transaction_that_does_not_fit_what_is_left_of_the_blocks_gas_is_refused() {
    // The first transaction burns about 16 million gas in one SENDER frame; the second reserves 16 million, which no longer fits in 30 million.
    let mut c = good();
    let burn = Asm::new().op(0x5b).p1(0).op(0x56).code(); // JUMPDEST PUSH1 0 JUMP
    let heavy = |nonce: u64| {
        let mut t = Tx::new(addr(SENDER), nonce, vec![F::new(Mode::Verify, 3, None, 20_000, &[]), F::call(addr(0x62), 16_000_000)]);
        // The test account that approves without a claim.
        t.max_fee = 1_000_000_000_000;
        t
    };
    c.frames.clear();
    let _ = c;
    let mut v = valid_block(Level::L65);
    v.expected.pre.get_mut(&addr(SENDER)).unwrap().code = approve_all();
    v.expected.pre.insert(addr(0x62), Acct { nonce: 1, code: burn, ..Default::default() });
    v.expected.txs = vec![frame_tx(&heavy(1)), frame_tx(&heavy(2))];
    let built = build(&v.expected, BLOCK_TIME);
    let e = validate(built.block, vec![None, None], built.witness, &chain_config(RULES_TIME)).unwrap_err();
    assert!(e.contains("): BlockGasReservation"), "{e}");
}

// ---- blocks of types 0 to 4 ----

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

/// A block of one legacy and one EIP-1559 transfer from one key.
fn stock_block() -> (Expected, Vec<Option<UncompressedPublicKey>>) {
    let k = key();
    let (from, pk) = address_of(&k);
    let to = addr(0x99);
    let legacy = TxLegacy { chain_id: Some(CHAIN_ID), nonce: 0, gas_price: 20, gas_limit: 21_000, to: TxKind::Call(to), value: U256::from(1_000), input: Bytes::new() };
    let legacy = legacy.clone().into_signed(sign_hash(&k, legacy.signature_hash()));
    let dynamic = TxEip1559 {
        chain_id: CHAIN_ID,
        nonce: 1,
        gas_limit: 21_000,
        max_fee_per_gas: 100,
        max_priority_fee_per_gas: 2,
        to: TxKind::Call(to),
        value: U256::from(5),
        ..Default::default()
    };
    let dynamic = dynamic.clone().into_signed(sign_hash(&k, dynamic.signature_hash()));
    let txs: Vec<OstiaTx> = vec![
        OstiaTx::Eth(alloy_consensus::EthereumTxEnvelope::Legacy(legacy)),
        OstiaTx::Eth(alloy_consensus::EthereumTxEnvelope::Eip1559(dynamic)),
    ];

    let mut pre = State::new();
    pre.insert(from, Acct { nonce: 0, balance: eth(10u128.pow(18)), ..Default::default() });
    let mut post = pre.clone();
    // Legacy: gas price 20 (tip 13 over the base fee 7); EIP-1559: price min(100, 7 + 2) = 9 (tip 2).
    let cost = 21_000u128 * 20 + 1_000 + 21_000 * 9 + 5;
    let s = post.get_mut(&from).unwrap();
    s.nonce = 2;
    s.balance -= eth(cost);
    post.insert(to, Acct { balance: eth(1_005), ..Default::default() });
    post.insert(COINBASE, Acct { balance: eth(21_000 * 13 + 21_000 * 2), ..Default::default() });

    let receipt = |ty: u8, cumulative: u64| -> Vec<u8> {
        let r = Receipt { status: true.into(), cumulative_gas_used: cumulative, logs: Vec::<Log>::new() };
        let with_bloom = ReceiptWithBloom::new(r, Bloom::ZERO);
        match ty {
            0 => ReceiptEnvelope::Legacy(with_bloom).encoded_2718(),
            _ => ReceiptEnvelope::Eip1559(with_bloom).encoded_2718(),
        }
    };
    let expected = Expected { pre, post, txs, receipts: vec![receipt(0, 21_000), receipt(2, 42_000)], logs: vec![], gas_used: 42_000 };
    (expected, vec![Some(pk.clone()), Some(pk)])
}

#[test]
fn a_block_of_types_0_to_4_gives_the_same_result_as_ethereums_own_configuration_and_the_same_rlp() {
    let (expected, keys) = stock_block();
    for time in [PARENT_TIME + 1, BLOCK_TIME] {
        let built = build(&expected, time);
        // The block's RLP is the bytes of Ethereum's own block type.
        let mut bytes = Vec::new();
        alloy_rlp::Encodable::encode(&built.block, &mut bytes);
        let stock: reth_ethereum_primitives::Block = alloy_rlp::Decodable::decode(&mut bytes.as_slice()).unwrap();
        let mut again = Vec::new();
        alloy_rlp::Encodable::encode(&stock, &mut again);
        assert_eq!(bytes, again);
        let ours: guest_reth::frame::OstiaBlock = alloy_rlp::Decodable::decode(&mut bytes.as_slice()).unwrap();
        assert_eq!(ours, built.block);

        // Ethereum's own EVM configuration over the same block and witness.
        let config = chain_config(RULES_TIME);
        let spec = guest_reth::get_chain_spec(&config);
        let want = built.block.header.hash_slow();
        let theirs = {
            let keys: Vec<UncompressedPublicKey> = keys.iter().map(|k| k.clone().unwrap()).collect();
            let recovered = stateless_reth::recover_block_with_public_keys(stock, keys, &*spec).unwrap();
            let evm = reth_evm_ethereum::EthEvmConfig::new(spec.clone());
            stateless_reth::stateless_validation_recovered_with_trie::<stateless_reth_tries::zeth::SparseState, _, _>(
                recovered,
                built.witness.clone(),
                spec.clone(),
                evm,
            )
            .unwrap()
            .block_hash
        };
        assert_eq!(theirs, want);
        let got = validate(built.block, keys.clone(), built.witness, &config).unwrap();
        assert_eq!(got, theirs, "at time {time}");
    }
}

/// One transaction of a mixed block: the frame transaction of the valid block, or an EIP-1559 transfer of the given nonce.
#[derive(Clone, Copy)]
enum Item {
    Frame,
    Transfer(u64),
}

/// A block of the given transactions in the given order, with the roots worked out from the expected accounts and receipts: the frame
/// transaction is the valid block's, the transfers are from one key to one address (5 + nonce wei each, at 9 wei of gas price, 2 of tip).
fn mixed_block(order: &[Item]) -> (Expected, Vec<Option<UncompressedPublicKey>>) {
    let v = valid_block(Level::L65);
    let frame_gas = v.expected.gas_used;
    let k = key();
    let (from, pk) = address_of(&k);
    let to = addr(0x99);
    let mut pre = v.expected.pre.clone();
    pre.insert(from, Acct { nonce: 0, balance: eth(10u128.pow(18)), ..Default::default() });
    let mut post = v.expected.post.clone();
    post.insert(from, pre[&from].clone());

    let mut txs = vec![];
    let mut keys = vec![];
    let mut receipts = vec![];
    let mut cumulative = 0u64;
    let mut transfers = 0u128;
    let mut spent = 0u128;
    let mut one_log = Vec::new();
    alloy_rlp::encode_list::<Log, Log>(&[log_of_app()], &mut one_log);
    for item in order {
        match *item {
            Item::Frame => {
                cumulative += frame_gas;
                txs.push(frame_tx(&v.tx));
                keys.push(None);
                receipts.push(payload(
                    cumulative,
                    addr(SENDER),
                    &[
                        (Status::Success, Level::L65.limit(), vec![0xc0]),
                        (Status::Success, VERIFY_GAS, vec![0xc0]),
                        (Status::Success, APP_GAS, one_log.clone()),
                    ],
                ));
            }
            Item::Transfer(nonce) => {
                let value = 5 + nonce as u128;
                let t = TxEip1559 {
                    chain_id: CHAIN_ID,
                    nonce,
                    gas_limit: 21_000,
                    max_fee_per_gas: 100,
                    max_priority_fee_per_gas: 2,
                    to: TxKind::Call(to),
                    value: U256::from(value),
                    ..Default::default()
                };
                let signed = t.clone().into_signed(sign_hash(&k, t.signature_hash()));
                txs.push(OstiaTx::Eth(alloy_consensus::EthereumTxEnvelope::Eip1559(signed)));
                keys.push(Some(pk.clone()));
                cumulative += 21_000;
                let r = Receipt { status: true.into(), cumulative_gas_used: cumulative, logs: Vec::<Log>::new() };
                receipts.push(ReceiptEnvelope::Eip1559(ReceiptWithBloom::new(r, Bloom::ZERO)).encoded_2718());
                transfers += value;
                spent += 21_000 * 9 + value;
            }
        }
    }
    let n = order.iter().filter(|i| matches!(i, Item::Transfer(_))).count() as u64;
    let s = post.get_mut(&from).unwrap();
    s.nonce = n;
    s.balance -= eth(spent);
    if transfers > 0 {
        post.insert(to, Acct { balance: eth(transfers), ..Default::default() });
    }
    post.get_mut(&COINBASE).unwrap().balance += eth(21_000 * 2 * n as u128);
    (Expected { pre, post, txs, receipts, logs: vec![log_of_app()], gas_used: cumulative }, keys)
}

#[test]
fn executed_blocks_that_hold_both_kinds_of_transaction_have_the_roots_the_test_works_out() {
    // A frame transaction between two others, then one first: the EVM's state, the nonces and the warm sets carry from one transaction to the next.
    for order in [
        vec![Item::Transfer(0), Item::Frame, Item::Transfer(1)],
        vec![Item::Frame, Item::Transfer(0), Item::Transfer(1)],
        vec![Item::Transfer(0), Item::Transfer(1), Item::Frame],
    ] {
        let (expected, keys) = mixed_block(&order);
        let built = build(&expected, BLOCK_TIME);
        let want = built.block.header.hash_slow();
        let got = validate(built.block, keys, built.witness, &chain_config(RULES_TIME)).expect("a valid block");
        assert_eq!(got, want);
    }
}

/// Several frame transactions and others in one block, one of the frame transactions not a valid one: the block, and the optional key of each transaction.
fn frames_and_others_block() -> (Built, Vec<Option<UncompressedPublicKey>>) {
    let (stock, keys) = stock_block();
    let mut txs = vec![frame_tx(&good()), stock.txs[0].clone(), frame_tx(&good()), stock.txs[1].clone(), frame_tx(&good())];
    // A frame transaction that does not decode still takes exactly its own bytes: the one whose payload is a list of the wrong shape.
    txs.push(OstiaTx::Frame(FrameTransaction::new(Bytes::from(vec![0x06, 0xc1, 0x01]))));
    let mut v = valid_block(Level::L65);
    v.expected.txs = txs;
    let keys = vec![None, keys[0].clone(), None, keys[1].clone(), None, None];
    (build(&v.expected, BLOCK_TIME), keys)
}

#[test]
fn a_block_of_several_frame_transactions_and_others_survives_its_rlp_and_the_prover_inputs_encoding() {
    // The transactions follow one another in the block's list: each must take exactly its own bytes when the block is read.
    let (built, keys) = frames_and_others_block();
    let mut bytes = Vec::new();
    alloy_rlp::Encodable::encode(&built.block, &mut bytes);
    let back: guest_reth::frame::OstiaBlock = alloy_rlp::Decodable::decode(&mut bytes.as_slice()).unwrap();
    assert_eq!(back, built.block);
    assert_eq!(back.body.transactions.len(), 6);

    // The prover's input: the block as RLP, the chain config, one optional key for each transaction (none exactly for a frame transaction).
    let input = guest_reth::RethInputPublic { block: built.block.clone(), chain_config: chain_config(RULES_TIME), public_keys: keys.clone() };
    let encoded = input.serialize().unwrap();
    let decoded = guest_reth::RethInputPublic::deserialize(&encoded).unwrap();
    assert_eq!(decoded.block, built.block);
    assert_eq!(decoded.public_keys.iter().map(Option::is_some).collect::<Vec<_>>(), keys.iter().map(Option::is_some).collect::<Vec<_>>());
}

/// Compares `bytes` with the hex in `guest/fixtures/<name>`; `WRITE_PUBLIC_INPUT_FIXTURE` writes the file.
fn pinned(name: &str, bytes: &[u8]) {
    let hex = alloy_primitives::hex::encode(bytes);
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../fixtures").join(name);
    if std::env::var_os("WRITE_PUBLIC_INPUT_FIXTURE").is_some() {
        std::fs::write(&path, format!("{hex}\n")).unwrap();
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap().trim(), hex, "guest/fixtures/{name} is the layout the input tool must write");
}

/// The bytes of the guest's public input for a block of types 0 to 4, for a block of one frame transaction and for a block of both kinds, each pinned
/// in a file that `prover/make-input` checks its own bytes against (the tool writes the same layout for the blocks it reads: the block's RLP, the
/// chain config, one optional key for each transaction).
#[test]
fn the_public_input_of_a_block_of_types_0_to_4_is_the_pinned_layout_the_input_tool_writes() {
    let (stock, keys) = stock_block();
    let built = build(&stock, BLOCK_TIME);
    let input = guest_reth::RethInputPublic { block: built.block, chain_config: chain_config(RULES_TIME), public_keys: keys };
    pinned("public-input-stock.hex", &input.serialize().unwrap());
}

#[test]
fn the_public_input_of_a_frame_transaction_block_and_of_a_mixed_block_is_the_pinned_layout_the_input_tool_writes() {
    let built = build(&valid_block(Level::L65).expected, BLOCK_TIME);
    let input = guest_reth::RethInputPublic { block: built.block, chain_config: chain_config(RULES_TIME), public_keys: vec![None] };
    pinned("public-input-frame.hex", &input.serialize().unwrap());

    let (built, keys) = frames_and_others_block();
    let input = guest_reth::RethInputPublic { block: built.block, chain_config: chain_config(RULES_TIME), public_keys: keys };
    pinned("public-input-mixed.hex", &input.serialize().unwrap());
}

// ---- the same blocks as the zkVM's inputs ----

/// The block as `debug_getRawBlock` returns it (0x and the block's RLP in hex) and its witness as `debug_executionWitness` does: what `prover/make-input` reads.
fn write_raw(dir: &std::path::Path, name: &str, built: &Built) {
    let rlp = alloy_rlp::encode(&built.block);
    std::fs::write(dir.join(format!("{name}.block")), format!("0x{}\n", alloy_primitives::hex::encode(rlp))).unwrap();
    std::fs::write(dir.join(format!("{name}.witness.json")), serde_json::to_vec(&built.witness).unwrap()).unwrap();
}

/// Writes the blocks of these tests as inputs of the guest's ELF, and the settings its genesis needs, into the folder `FRAMES_ZISK_OUT`.
/// `tests/frames_zisk.sh` (not run by default; it needs ZisK) builds the ELF for that genesis and runs each input in the emulator.
#[test]
#[ignore = "writes files for the zkVM run; needs FRAMES_ZISK_OUT"]
fn write_the_blocks_as_zisk_inputs() {
    let dir = std::path::PathBuf::from(std::env::var("FRAMES_ZISK_OUT").expect("FRAMES_ZISK_OUT"));
    std::fs::create_dir_all(&dir).unwrap();
    let config = chain_config(RULES_TIME);
    let extra = serde_json::json!({ "ostiaMlDsa": config.extra_fields["ostiaMlDsa"], "ostiaFrames": config.extra_fields["ostiaFrames"] });
    std::fs::write(dir.join("config-extra.json"), serde_json::to_vec_pretty(&extra).unwrap()).unwrap();

    let v = valid_block(Level::L65);
    let built = build(&v.expected, BLOCK_TIME);
    std::fs::write(dir.join("valid.bin"), zisk_input(built.block.clone(), vec![None], built.witness.clone(), &chain_config(RULES_TIME))).unwrap();
    std::fs::write(dir.join("valid.hash"), format!("{:x}", built.block.header.hash_slow())).unwrap();
    write_raw(&dir, "valid", &built);

    // One bit of the signature changed: refused as ClaimFailed.
    let mut t = good();
    let last = t.frames[0].data.len() - 1;
    t.frames[0].data[last] ^= 1;
    let mut bad = valid_block(Level::L65);
    bad.expected.txs = vec![frame_tx(&t)];
    let b = build(&bad.expected, BLOCK_TIME);
    std::fs::write(dir.join("bad-claim.bin"), zisk_input(b.block.clone(), vec![None], b.witness.clone(), &chain_config(RULES_TIME))).unwrap();
    write_raw(&dir, "bad-claim", &b);

    // The same valid transaction in a block before the rule set's time: refused as NotActive.
    let early = build(&v.expected, PARENT_TIME + 5);
    std::fs::write(dir.join("bad-not-active.bin"), zisk_input(early.block.clone(), vec![None], early.witness.clone(), &chain_config(RULES_TIME))).unwrap();
    write_raw(&dir, "bad-not-active", &early);

    // A block of types 0 to 4, after the rule set's time.
    let (stock, keys) = stock_block();
    let s = build(&stock, BLOCK_TIME);
    std::fs::write(dir.join("stock.bin"), zisk_input(s.block.clone(), keys, s.witness.clone(), &chain_config(RULES_TIME))).unwrap();
    std::fs::write(dir.join("stock.hash"), format!("{:x}", s.block.header.hash_slow())).unwrap();
    write_raw(&dir, "stock", &s);
}

// ---- what the frame instructions cost in the zkVM ----

/// A nonce written into a test passes through `black_box`, so that a test's sequence number is not read as a cryptographic nonce (as `nz` in the node's tests).
fn nz(value: u64) -> u64 {
    std::hint::black_box(value)
}

/// The cases that run in a loop, each at two figures of gas: `body` over and over until the gas forwarded to the loop is gone.
const LOOPS: [&str; 7] = ["plain", "txparam", "frameparam", "framedataload", "framedatacopy", "approve", "hasclaim"];
/// The cases that run straight through, with no loop, each at two lengths: one instruction (with the fewest pushes it allows) repeated, in a transaction of 9 frames.
const RUNS: [&str; 5] = ["run-txparam", "run-frameparam", "run-framedataload", "run-framedatacopy", "run-add"];
/// What the proof frames of the `hasclaim` case claim: one key, and messages that are `CLAIM_MSG` with the frame's number as the last byte. The loop asks for the
/// message with a last byte of 0, which none of them has, so the lookup compares words that differ in their last byte only.
const CLAIM_KEY: [u8; 32] = [1; 32];
const CLAIM_MSG: [u8; 32] = [2; 32];
/// The gas forwarded to a straight run, far above what it uses.
const RUN_GAS: u64 = 600_000;

fn cost_loop(op: &str, helper: Address, verifier: Address) -> Vec<u8> {
    let body = match op {
        "plain" => Asm::new().p1(1).p1(1).op(0x01).op(POP),
        "txparam" => Asm::new().p1(0).op(TXPARAM).op(POP),
        "frameparam" => Asm::new().p1(1).p1(0).op(FRAMEPARAM).op(POP),
        "framedataload" => Asm::new().p1(0).p1(0).op(FRAMEDATALOAD).op(POP),
        "framedatacopy" => Asm::new().p1(0).p1(0).p1(0).p1(0).op(FRAMEDATACOPY),
        // `APPROVE` ends its call: the loop calls a contract that runs it (the approval is refused there, since the contract is not the frame's target).
        "approve" => Asm::new().p1(0).p1(0).p1(0).p1(0).p1(0).addr(helper).op(GAS).op(CALL).op(POP),
        "hasclaim" => {
            let mut v = [0u8; 32];
            v[12..].copy_from_slice(verifier.as_slice());
            let mut asked = CLAIM_MSG;
            asked[31] = 0;
            Asm::new().p32(&asked).p32(&CLAIM_KEY).p32(&v).op(HASCLAIM).op(POP)
        }
        _ => unreachable!("{op}"),
    };
    let mut code = vec![0x5b]; // JUMPDEST
    code.extend(body.code());
    code.extend(Asm::new().p1(0).op(0x56).code()); // PUSH1 0 JUMP
    code
}

/// `n` repeats of one instruction, each result the operand of the next, so that the run needs no more pushes than the instruction takes: `TXPARAM` of 9 in a
/// transaction of 9 frames is 9; `FRAMEPARAM` of frame 0's flags (3) is 3, the param of the next; `FRAMEDATALOAD` of the empty data of frame 0 is 0, the index
/// of the next. `FRAMEDATACOPY` leaves nothing and takes four. `ADD` of zero is the stock instruction for comparison.
fn cost_run(op: &str, n: usize) -> Vec<u8> {
    let (head, unit) = match op {
        "run-txparam" => (Asm::new().p1(9), Asm::new().op(TXPARAM)),
        "run-frameparam" => (Asm::new().p1(3), Asm::new().op(0x5f).op(FRAMEPARAM)),
        "run-framedataload" => (Asm::new().op(0x5f), Asm::new().op(0x5f).op(FRAMEDATALOAD)),
        "run-framedatacopy" => (Asm::new(), Asm::new().op(0x5f).op(0x5f).op(0x5f).op(0x5f).op(FRAMEDATACOPY)),
        "run-add" => (Asm::new().op(0x5f), Asm::new().op(0x5f).op(0x01)),
        _ => unreachable!("{op}"),
    };
    let mut code = head.code();
    for _ in 0..n {
        code.extend(unit.0.iter());
    }
    code.push(STOP);
    code
}

/// A cost block: a transaction of `frames` frames, the sender's VERIFY frame in it calls the code of `op` (a loop given `size` gas, or a run of `size` repeats) and
/// then approves; the other frames are calls that stop at once. For `hasclaim` they are proof frames to a verifier whose code is `STOP`, all with the same
/// verifier and key and each with its own message (`CLAIM_MSG` ending in the frame's number), and the VERIFY frame is the last. Returns the block and the gas the VERIFY frame used.
fn cost_block(op: &str, frames: usize, size: u64) -> (Built, u64) {
    let (sender, looper, helper, idle, verifier) = (addr(SENDER), addr(0x71), addr(0x72), addr(0x73), addr(0x74));
    let run = RUNS.contains(&op);
    let (code, gas) = if run { (cost_run(op, size as usize), RUN_GAS) } else { (cost_loop(op, helper, verifier), size) };
    let mut gas_word = [0u8; 32];
    gas_word[24..].copy_from_slice(&gas.to_be_bytes());
    let mut sender_code = Asm::new().p1(0).p1(0).p1(0).p1(0).p1(0).addr(looper).p32(&gas_word).op(CALL).op(POP).code();
    sender_code.extend(approve_all());
    let mut pre = State::new();
    pre.insert(sender, Acct { nonce: nz(1), balance: eth(10u128.pow(20)), code: sender_code, ..Default::default() });
    pre.insert(looper, Acct { nonce: nz(1), code, ..Default::default() });
    pre.insert(helper, Acct { nonce: nz(1), code: Asm::new().p1(0).p1(0).p1(0).op(APPROVE).code(), ..Default::default() });
    pre.insert(idle, Acct { nonce: nz(1), ..Default::default() });
    pre.insert(verifier, Acct { nonce: nz(1), code: vec![STOP], ..Default::default() });

    let verify = F::new(Mode::Verify, 3, None, gas + 200_000, &[]);
    let (verify_at, frame_list) = if op == "hasclaim" {
        let mut list: Vec<F> = (1..frames)
            .map(|i| {
                let mut msg = CLAIM_MSG;
                msg[31] = i as u8;
                let mut data = CLAIM_KEY.to_vec();
                data.extend_from_slice(&msg);
                F::new(Mode::Proof, 0, Some(verifier), 3_000, &data)
            })
            .collect();
        list.push(verify);
        (frames - 1, list)
    } else {
        let mut list = vec![verify];
        list.extend((1..frames).map(|_| F::call(idle, 3_000)));
        (0, list)
    };
    let tx = Tx::new(sender, nz(1), frame_list);

    let mut chain = Chain::new();
    for (a, acct) in &pre {
        chain.account(*a, acct.nonce, acct.balance.to::<u128>(), &acct.code);
    }
    let out = chain.run(&tx).expect("a valid transaction");
    let entries: Vec<_> = out.receipt.frames.iter().map(|f| (if f.status == 1 { Status::Success } else { Status::Failure }, f.gas_used, vec![0xc0])).collect();
    assert!(entries.iter().all(|e| e.0 == Status::Success), "every frame succeeds");
    let used = out.receipt.frames[verify_at].gas_used;
    // A loop uses all the gas it is given; a run that does not stop on a halt (which would use all of it) uses less.
    assert!(if run { used < RUN_GAS } else { used >= gas }, "the case ran as written: {op} used {used}");

    let mut post = pre.clone();
    let paid = U256::from(out.gas_used) * U256::from(BASE_FEE + 2);
    let s = post.get_mut(&sender).unwrap();
    s.nonce = nz(2);
    s.balance -= paid;
    post.insert(COINBASE, Acct { balance: U256::from(out.gas_used) * U256::from(2), ..Default::default() });
    let expected = Expected { pre, post, txs: vec![frame_tx(&tx)], receipts: vec![payload(out.gas_used, sender, &entries)], logs: vec![], gas_used: out.gas_used };
    (build(&expected, BLOCK_TIME), used)
}

/// The blocks of `tests/frames_zisk.sh`'s cost case, each at two sizes, so that the emulator's cost of the difference is the cost of the gas of the difference:
/// the loops of each instruction (and a plain loop for comparison) at 1 and at 64 frames, run at two figures of gas; the straight runs at 9 frames, of two
/// lengths. `cost.tsv` lists name, case, frames, the gas the VERIFY frame used.
#[test]
#[ignore = "writes files for the zkVM run; needs FRAMES_ZISK_OUT"]
fn write_the_cost_blocks_as_zisk_inputs() {
    let dir = std::path::PathBuf::from(std::env::var("FRAMES_ZISK_OUT").expect("FRAMES_ZISK_OUT"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut cases = vec![];
    for op in LOOPS {
        for frames in [1usize, 64] {
            cases.extend([(op, frames, 200_000u64), (op, frames, 600_000)]);
        }
    }
    for op in RUNS {
        cases.extend([(op, 9usize, 1_000u64), (op, 9, 4_000)]);
    }
    let mut list = String::new();
    for (op, frames, size) in cases {
        let (built, used) = cost_block(op, frames, size);
        let want = built.block.header.hash_slow();
        let config = chain_config(RULES_TIME);
        assert_eq!(validate(built.block.clone(), vec![None], built.witness.clone(), &config).expect("a valid block"), want);
        let name = format!("cost-{op}-{frames}-{size}");
        std::fs::write(dir.join(format!("{name}.bin")), zisk_input(built.block, vec![None], built.witness, &config)).unwrap();
        list.push_str(&format!("{name}\t{op}\t{frames}\t{used}\n"));
    }
    std::fs::write(dir.join("cost.tsv"), list).unwrap();
}
