// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The block's RLP under the guest's own envelope, against Ethereum's own: a block of transactions of types 0 to 4 has the same bytes with both, in
//! both directions, and each transaction has the same bytes on its own (EIP-2718 and in the block's list). Nobody had encoded and compared such a
//! block before this test; the one derive that makes them equal (`#[envelope(flatten)]`) is the reason the guest may read stock blocks unchanged.

use alloy_consensus::{
    Block, BlockBody, EthereumTxEnvelope, Header, SignableTransaction, TxEip1559, TxEip2930, TxEip4844, TxEip7702, TxLegacy,
};
use alloy_eips::{
    eip2930::{AccessList, AccessListItem},
    eip7702::{Authorization, SignedAuthorization},
    eip4895::{Withdrawal, Withdrawals},
    Decodable2718, Encodable2718,
};
use alloy_primitives::{Address, Bytes, Signature, TxKind, B256, U256};
use alloy_rlp::{Decodable, Encodable};
use guest_reth::frame::{OstiaBlock, OstiaTx};
use k256::ecdsa::SigningKey;
use reth_ethereum_primitives::TransactionSigned;

fn sign_hash(k: &SigningKey, hash: B256) -> Signature {
    let (sig, rec) = k.sign_prehash_recoverable(hash.as_slice()).unwrap();
    Signature::from_signature_and_parity(sig, rec.is_y_odd())
}

/// One transaction of each of the types 0 to 4 (and the legacy kind with no chain id, which is also type 0), signed by one key.
fn one_of_each() -> Vec<TransactionSigned> {
    let k = SigningKey::from_slice(&[0x42u8; 32]).unwrap();
    let to = Address::repeat_byte(0x99);
    let access = AccessList(vec![AccessListItem { address: Address::repeat_byte(0x11), storage_keys: vec![B256::repeat_byte(0x22)] }]);
    let mut out: Vec<TransactionSigned> = vec![];

    let t = TxLegacy { chain_id: Some(7), nonce: 0, gas_price: 20, gas_limit: 21_000, to: TxKind::Call(to), value: U256::from(1), input: Bytes::new() };
    out.push(EthereumTxEnvelope::Legacy(t.clone().into_signed(sign_hash(&k, t.signature_hash()))));
    let t = TxLegacy { chain_id: None, nonce: 1, gas_price: 21, gas_limit: 21_000, to: TxKind::Create, value: U256::ZERO, input: Bytes::from(vec![0x60, 0x00]) };
    out.push(EthereumTxEnvelope::Legacy(t.clone().into_signed(sign_hash(&k, t.signature_hash()))));
    let t = TxEip2930 { chain_id: 7, nonce: 2, gas_price: 22, gas_limit: 50_000, to: TxKind::Call(to), value: U256::from(2), access_list: access.clone(), input: Bytes::from(vec![1, 2, 3]) };
    out.push(EthereumTxEnvelope::Eip2930(t.clone().into_signed(sign_hash(&k, t.signature_hash()))));
    let t = TxEip1559 {
        chain_id: 7,
        nonce: 3,
        gas_limit: 50_000,
        max_fee_per_gas: 100,
        max_priority_fee_per_gas: 2,
        to: TxKind::Call(to),
        value: U256::from(3),
        access_list: access.clone(),
        input: Bytes::new(),
    };
    out.push(EthereumTxEnvelope::Eip1559(t.clone().into_signed(sign_hash(&k, t.signature_hash()))));
    let t = TxEip4844 {
        chain_id: 7,
        nonce: 4,
        gas_limit: 50_000,
        max_fee_per_gas: 100,
        max_priority_fee_per_gas: 2,
        to,
        value: U256::from(4),
        access_list: access.clone(),
        blob_versioned_hashes: vec![B256::repeat_byte(0x01)],
        max_fee_per_blob_gas: 9,
        input: Bytes::new(),
    };
    out.push(EthereumTxEnvelope::Eip4844(t.clone().into_signed(sign_hash(&k, t.signature_hash()))));
    let auth = Authorization { chain_id: U256::from(7), address: Address::repeat_byte(0x33), nonce: 5 };
    let signed_auth = SignedAuthorization::new_unchecked(auth, 1, U256::from(11), U256::from(12));
    let t = TxEip7702 {
        chain_id: 7,
        nonce: 5,
        gas_limit: 80_000,
        max_fee_per_gas: 100,
        max_priority_fee_per_gas: 2,
        to,
        value: U256::from(5),
        access_list: access,
        authorization_list: vec![signed_auth],
        input: Bytes::new(),
    };
    out.push(EthereumTxEnvelope::Eip7702(t.clone().into_signed(sign_hash(&k, t.signature_hash()))));
    out
}

fn header() -> Header {
    Header {
        number: 100,
        gas_limit: 30_000_000,
        timestamp: 1_700_000_022,
        base_fee_per_gas: Some(7),
        withdrawals_root: Some(B256::repeat_byte(0x05)),
        blob_gas_used: Some(131_072),
        excess_blob_gas: Some(0),
        parent_beacon_block_root: Some(B256::ZERO),
        requests_hash: Some(B256::repeat_byte(0x06)),
        ..Default::default()
    }
}

fn withdrawals() -> Withdrawals {
    Withdrawals::new(vec![Withdrawal { index: 1, validator_index: 2, address: Address::repeat_byte(0x44), amount: 3 }])
}

fn stock_block(txs: Vec<TransactionSigned>, withdrawals: Option<Withdrawals>) -> Block<TransactionSigned, Header> {
    Block { header: header(), body: BlockBody { transactions: txs, ommers: vec![Header { number: 99, ..Default::default() }], withdrawals } }
}

fn encoded<T: Encodable>(t: &T) -> Vec<u8> {
    let mut out = Vec::new();
    t.encode(&mut out);
    assert_eq!(out.len(), t.length());
    out
}

/// A block of these transactions, with ommers and with and without withdrawals, encodes to the same bytes under both envelopes, and each
/// decodes the other's bytes.
#[test]
fn a_block_of_types_0_to_4_has_the_same_rlp_under_the_guests_envelope_as_under_ethereums() {
    let all = one_of_each();
    let mut cases: Vec<Vec<TransactionSigned>> = vec![vec![], all.clone()];
    for t in &all {
        cases.push(vec![t.clone()]);
    }
    cases.push(vec![all[5].clone(), all[0].clone(), all[3].clone(), all[3].clone()]);
    for txs in cases {
        for w in [None, Some(withdrawals())] {
            let stock = stock_block(txs.clone(), w);
            let stock_bytes = encoded(&stock);

            let ours: OstiaBlock = OstiaBlock {
                header: stock.header.clone(),
                body: BlockBody {
                    transactions: stock.body.transactions.iter().cloned().map(OstiaTx::Eth).collect(),
                    ommers: stock.body.ommers.clone(),
                    withdrawals: stock.body.withdrawals.clone(),
                },
            };
            assert_eq!(encoded(&ours), stock_bytes, "the guest's block encodes to Ethereum's bytes ({} transactions)", txs.len());

            // The guest reads Ethereum's bytes, and each transaction is Ethereum's own variant.
            let read = OstiaBlock::decode(&mut stock_bytes.as_slice()).unwrap();
            assert_eq!(read, ours);
            assert!(read.body.transactions.iter().all(|t| matches!(t, OstiaTx::Eth(_))));
            // Ethereum reads the guest's bytes.
            let back = Block::<TransactionSigned, Header>::decode(&mut encoded(&ours).as_slice()).unwrap();
            assert_eq!(back, stock);
        }
    }
}

#[test]
fn each_transaction_of_types_0_to_4_has_the_same_bytes_alone_under_both_envelopes() {
    for t in one_of_each() {
        let ours = OstiaTx::Eth(t.clone());
        assert_eq!(ours.encoded_2718(), t.encoded_2718());
        assert_eq!(ours.encode_2718_len(), t.encode_2718_len());
        assert_eq!(encoded(&ours), encoded(&t), "as an item of a block's list");
        assert_eq!(OstiaTx::decode_2718(&mut t.encoded_2718().as_slice()).unwrap(), ours);
        assert_eq!(OstiaTx::decode(&mut encoded(&t).as_slice()).unwrap(), ours);
    }
}

/// A frame transaction is read exactly where it is and a stock envelope refuses it: the two kinds of block differ in their bytes only by the type `0x06` items.
#[test]
fn a_block_with_a_type_0x06_item_is_not_a_block_of_ethereums_envelope() {
    let all = one_of_each();
    let mut ours = OstiaBlock {
        header: header(),
        body: BlockBody { transactions: all.iter().cloned().map(OstiaTx::Eth).collect(), ommers: vec![], withdrawals: Some(withdrawals()) },
    };
    ours.body.transactions.insert(1, OstiaTx::Frame(guest_reth::frame::FrameTransaction::new(Bytes::from(vec![0x06, 0xc1, 0x01]))));
    let bytes = encoded(&ours);
    assert_eq!(OstiaBlock::decode(&mut bytes.as_slice()).unwrap(), ours);
    assert!(Block::<TransactionSigned, Header>::decode(&mut bytes.as_slice()).is_err());
}
