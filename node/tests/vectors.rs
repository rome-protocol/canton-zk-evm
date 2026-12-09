// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The vector files of `ostia-frames` replayed through the node: the transactions' hashes, the receipts' bytes, and every proof frame's claim at both ML-DSA levels through
//! the node's frame handler (a claim that holds lets the transaction go on to fail at its VERIFY frame, whose sender has no code; a claim that does not hold is
//! refused first).
mod common;

use alloy_primitives::{Address, Bytes, Log, B256};
use alloy_rlp::Decodable;
use common::*;
use evm2::evm::AccountInfo;
use ostia_node::{FrameGasUsed, FramePayload, FrameReceipt, FrameReceiptItem, FrameTransaction};
use serde_json::Value;

fn unhex(s: &str) -> Vec<u8> {
    let s = s.strip_prefix("0x").unwrap_or(s);
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

fn doc(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn the_vector_files_transaction_hashes() {
    let frames = doc(include_str!("../../guest/frames/vectors/frames.json"));
    let rows = frames["hash"].as_array().unwrap();
    assert!(rows.len() >= 8);
    for row in rows {
        let tx = FrameTransaction::from_envelope_bytes(Bytes::from(unhex(row["tx"].as_str().unwrap()))).unwrap();
        assert_eq!(tx.sig_hash(), B256::from_slice(&unhex(row["sigHash"].as_str().unwrap())), "{} sigHash", row["name"]);
        assert_eq!(tx.tx_hash(), B256::from_slice(&unhex(row["txHash"].as_str().unwrap())), "{} txHash", row["name"]);
    }
}

#[test]
fn the_vector_files_receipts_are_the_bytes_of_the_nodes_receipt() {
    let frames = doc(include_str!("../../guest/frames/vectors/frames.json"));
    let rows = frames["receipts"].as_array().unwrap();
    assert!(rows.len() >= 4);
    for row in rows {
        let frame_receipts = row["frames"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                let f = f.as_array().unwrap();
                let logs = unhex(f[2].as_str().unwrap());
                FrameReceiptItem {
                    status: f[0].as_u64().unwrap() as u8,
                    gas_used: FrameGasUsed { execution: f[1].as_u64().unwrap(), state: 0 },
                    logs: Vec::<Log>::decode(&mut logs.as_slice()).unwrap(),
                }
            })
            .collect();
        let payload = FramePayload {
            cumulative_gas_used: row["cumulativeGasUsed"].as_u64().unwrap(),
            payer: Address::from_slice(&unhex(row["payer"].as_str().unwrap())),
            frame_receipts,
        };
        assert_eq!(FrameReceipt::new(payload).encoded_2718(), unhex(row["expect"].as_str().unwrap()), "{}", row["name"]);
    }
}

/// The claims of one file through the handler. The vectors' sender has no code.
fn replay_claims(text: &str, at_least: usize) {
    let claims = doc(text);
    let rows = claims["claims"].as_array().unwrap();
    assert!(rows.len() >= at_least);
    for row in rows {
        let name = row["name"].as_str().unwrap();
        let tx = FrameTransaction::from_envelope_bytes(Bytes::from(unhex(row["tx"].as_str().unwrap()))).unwrap();
        // The sender is at the transaction's own nonce: the start check comes before any frame, and the claim is what is under test.
        let sender = AccountInfo { balance: alloy_primitives::U256::from(1_000_000_000_000_000_000u128), nonce: tx.with_fields(|t| t.nonce), ..Default::default() };
        let mut evm = evm_at(T, &[(SENDER, sender), (COINBASE, eoa(0))]);
        assert_eq!(tx.sig_hash(), B256::from_slice(&unhex(row["sigHash"].as_str().unwrap())), "{name}");
        let err = evm
            .transact(&alloy_consensus::transaction::Recovered::new_unchecked(ostia_node::exec::OstiaEnvelope::Frame(tx), SENDER))
            .map(|_| ())
            .expect_err(&format!("{name}: the sender has no code, so its VERIFY frame cannot approve"));
        let text = rule_text(err);
        match row["expect"].as_str().unwrap() {
            "Holds" => assert!(text.contains("VerifyFailed"), "{name}: the claim holds, so the transaction goes on to its VERIFY frame, got {text}"),
            // A target that is not a protocol verifier is a contract verifier here, and the vectors' targets hold no code, so the pure context refuses it.
            "Fails" | "ContractVerifier" => assert!(text.contains("ClaimFailed"), "{name}: got {text}"),
            other => panic!("{name}: unknown expectation {other}"),
        }
    }
}

#[test]
fn every_ml_dsa_65_claim_of_the_vector_file() {
    replay_claims(include_str!("../../guest/frames/vectors/claims65.json"), 20);
}

#[test]
fn every_ml_dsa_87_claim_of_the_vector_file() {
    replay_claims(include_str!("../../guest/frames/vectors/claims87.json"), 20);
}
