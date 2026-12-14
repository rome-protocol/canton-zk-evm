// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The vector files of `ostia-frames` replayed through the node: the transactions' hashes, the receipts' bytes, and every proof frame's claim at both ML-DSA levels through
//! the node's frame handler (a claim that holds lets the transaction go on to fail at its VERIFY frame, whose sender has no code; a claim that does not hold is
//! refused first).
mod common;

use alloy_consensus::Eip2718EncodableReceipt;
use alloy_primitives::{Address, Bloom, Bytes, Log, B256};
use alloy_rlp::Decodable;
use common::*;
use evm2::evm::AccountInfo;
use ostia_node::{FrameGasUsed, FramePayload, FrameReceipt, FrameReceiptItem, FrameTransaction, OstiaReceipt};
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
        let mut got = Vec::new();
        OstiaReceipt::Frame(FrameReceipt::new(payload)).eip2718_encode_with_bloom(&Bloom::ZERO, &mut got);
        assert_eq!(got, unhex(row["expect"].as_str().unwrap()), "{}", row["name"]);
    }
}

/// The factory of a vector file's own settings (its prices and its verifier gas), with the first rule set at `T`.
fn factory_of(settings: &Value) -> ostia_node::FrameEvmFactory {
    let get = |k: &str| settings[k].as_u64().unwrap();
    let mldsa = ostia_mldsa::Settings { time: 0, base44: get("base44"), base65: get("base65"), per_word: get("perWord"), l87: Some(ostia_mldsa::Level87 { time87: 0, base87: get("base87") }) };
    let mut entries = [ostia_frames::RuleEntry { rev: 0, time: 0, gas: [None; 3] }; ostia_frames::MAX_RULE_SETS];
    entries[0] = ostia_frames::RuleEntry { rev: 1, time: T, gas: [Some(get("mldsa65Gas")), Some(get("mldsa87Gas")), None] };
    ostia_node::FrameEvmFactory::new(Some(mldsa)).with_frames(Some(ostia_frames::Settings { len: 1, entries }))
}

/// The factory of `claims-slh128s.json`'s head: its ML-DSA prices, its SLH-DSA figures, and a rule set 2 from `T` that holds the three rows with the head's gas.
fn slh_factory_of(settings: &Value) -> ostia_node::FrameEvmFactory {
    let get = |k: &str| settings["mldsa"][k].as_u64().unwrap();
    let mldsa = ostia_mldsa::Settings { time: 0, base44: get("base44"), base65: get("base65"), per_word: get("perWord"), l87: Some(ostia_mldsa::Level87 { time87: 0, base87: get("base87") }) };
    let slh = |k: &str| settings["ostiaSlhDsa"][k].as_u64().unwrap();
    let slhdsa = ostia_slhdsa::Settings { time: slh("time"), base128s: slh("base128s"), base192s: slh("base192s"), base256s: slh("base256s"), per_word: slh("perWord") };
    let gas = |k: &str| Some(settings["verifiers"][k].as_u64().unwrap());
    let mut entries = [ostia_frames::RuleEntry { rev: 0, time: 0, gas: [None; 3] }; ostia_frames::MAX_RULE_SETS];
    entries[0] = ostia_frames::RuleEntry { rev: 2, time: T, gas: [gas("0x7713"), gas("0x7714"), gas("0x7715")] };
    ostia_node::FrameEvmFactory::from_schedule(Some(ostia_frames::MlDsaSchedule::single(mldsa)), Some(slhdsa)).with_frames(Some(ostia_frames::Settings { len: 1, entries }))
}

/// The claims of one file through the handler, under the settings the file was made for (`build` makes the factory from them). The vectors' sender has no code.
fn replay_claims(text: &str, at_least: usize, build: fn(&Value) -> ostia_node::FrameEvmFactory) {
    let claims = doc(text);
    let factory = build(&claims["settings"]);
    let rows = claims["claims"].as_array().unwrap();
    assert!(rows.len() >= at_least);
    for row in rows {
        let name = row["name"].as_str().unwrap();
        let tx = FrameTransaction::from_envelope_bytes(Bytes::from(unhex(row["tx"].as_str().unwrap()))).unwrap();
        // The sender is at the transaction's own nonce: the start check comes before any frame, and the claim is what is under test.
        let sender = AccountInfo { balance: alloy_primitives::U256::from(1_000_000_000_000_000_000u128), nonce: tx.with_fields(|t| t.nonce), ..Default::default() };
        let mut evm = evm_at_with(&factory, T, &[(SENDER, sender), (COINBASE, eoa(0))]);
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
    replay_claims(include_str!("../../guest/frames/vectors/claims65.json"), 20, factory_of);
}

#[test]
fn every_ml_dsa_87_claim_of_the_vector_file() {
    replay_claims(include_str!("../../guest/frames/vectors/claims87.json"), 20, factory_of);
}

#[test]
fn every_slh_dsa_128s_claim_of_the_vector_file() {
    replay_claims(include_str!("../../guest/frames/vectors/claims-slh128s.json"), 20, slh_factory_of);
}

// ---- decode, static rules, fees and activation of frames.json through the node ----

use alloy_eips::eip2718::{Decodable2718, Encodable2718};
use ostia_node::{FrameTxError, OstiaTx};
use reth_codecs::Compact;

#[test]
fn every_decode_row_of_the_vector_file_through_the_envelope_the_transaction_and_the_database_row() {
    let frames = doc(include_str!("../../guest/frames/vectors/frames.json"));
    let rows = frames["decode"].as_array().unwrap();
    assert!(rows.len() >= 40);
    let (mut good, mut bad) = (0, 0);
    for row in rows {
        let name = row["name"].as_str().unwrap();
        let raw = unhex(row["tx"].as_str().unwrap());
        let by_envelope = OstiaTx::decode_2718_exact(raw.as_slice());
        let by_type = FrameTransaction::from_envelope_bytes(Bytes::from(raw.clone()));
        match row["error"].as_str() {
            // The core crate's own error, by its own name.
            Some(error) => {
                bad += 1;
                match by_type {
                    Err(FrameTxError::Decode(e)) => assert_eq!(format!("{e:?}"), error, "{name}"),
                    other => panic!("{name}: expected the decode error {error}, got {other:?}"),
                }
                assert!(by_envelope.is_err(), "{name}: the envelope refuses it too");
            }
            None => {
                good += 1;
                // A row the core decodes: the node's transaction and envelope hold it, and give the same bytes back, in the EIP-2718 form and in the database row.
                let tx = by_type.unwrap_or_else(|e| panic!("{name}: {e}"));
                let envelope = by_envelope.unwrap_or_else(|e| panic!("{name}: {e}"));
                assert_eq!(tx.as_bytes().as_ref(), raw.as_slice(), "{name}");
                assert_eq!(envelope.encoded_2718(), raw, "{name}");
                let mut row_bytes = Vec::new();
                let len = envelope.to_compact(&mut row_bytes);
                let (back, rest) = OstiaTx::from_compact(&row_bytes, len);
                assert!(rest.is_empty(), "{name}");
                assert_eq!(back.encoded_2718(), raw, "{name}: the database row gives the transaction back");
            }
        }
    }
    assert!(good >= 1 && bad >= 30, "{good} good rows, {bad} refused rows");
}

fn rule_names(frames: &Value) -> Vec<String> {
    ["static", "fees"].iter().flat_map(|k| frames[k].as_array().unwrap().iter().filter_map(|r| r["expect"]["error"].as_str().map(str::to_string))).collect()
}

/// A transaction of the file through the node's handler, with a sender at the transaction's own nonce that can pay: the handler's error, as text, or `None`. A
/// transaction whose hashes cannot be made (the one rule the node's transaction type applies when it is read: `nonce_keys` must be empty) is refused there, by the rule's name.
fn through_the_handler(raw: &[u8], base_fee: alloy_primitives::U256) -> Option<String> {
    let tx = match FrameTransaction::from_envelope_bytes(Bytes::from(raw.to_vec())) {
        Ok(tx) => tx,
        Err(FrameTxError::Hash(rule)) => return Some(format!("{rule:?}")),
        Err(other) => panic!("{other}"),
    };
    let sender = AccountInfo { balance: alloy_primitives::U256::from(1_000_000_000_000_000_000u128), nonce: tx.with_fields(|t| t.nonce), ..Default::default() };
    let mut evm = evm_full(&factory(), T, base_fee, &[(SENDER, sender), (COINBASE, eoa(0))]);
    let envelope = ostia_node::exec::OstiaEnvelope::Frame(tx);
    evm.transact(&alloy_consensus::transaction::Recovered::new_unchecked(envelope, SENDER)).err().map(rule_text)
}

#[test]
fn every_static_row_of_the_vector_file_through_the_handler_names_its_rule() {
    let frames = doc(include_str!("../../guest/frames/vectors/frames.json"));
    let names = rule_names(&frames);
    let rows = frames["static"].as_array().unwrap();
    assert!(rows.len() >= 40);
    let (mut refused, mut passed) = (0, 0);
    for row in rows {
        let name = row["name"].as_str().unwrap();
        let got = through_the_handler(&unhex(row["tx"].as_str().unwrap()), alloy_primitives::U256::from(BASE_FEE));
        match row["expect"]["error"].as_str() {
            Some(error) => {
                refused += 1;
                assert_eq!(got.as_deref(), Some(error), "{name}: the handler refuses it with the rule's name");
            }
            None => {
                passed += 1;
                // The static rules accept it; the transaction may still fail later (its proof is not the one of a real key), but not at a rule of this file.
                assert!(got.as_deref().is_none_or(|text| !names.iter().any(|n| n == text)), "{name}: the static rules accept it, got {got:?}");
            }
        }
    }
    assert!(refused >= 30 && passed >= 3, "{refused} refused, {passed} accepted");
}

#[test]
fn every_fee_row_of_the_vector_file_through_the_handler_names_its_rule() {
    let frames = doc(include_str!("../../guest/frames/vectors/frames.json"));
    let names = rule_names(&frames);
    let rows = frames["fees"].as_array().unwrap();
    assert!(rows.len() >= 9);
    for row in rows {
        let name = row["name"].as_str().unwrap();
        let base_fee = alloy_primitives::U256::from_be_slice(&unhex(row["baseFee"].as_str().unwrap()));
        let got = through_the_handler(&unhex(row["tx"].as_str().unwrap()), base_fee);
        match row["expect"]["error"].as_str() {
            Some(error) => assert_eq!(got.as_deref(), Some(error), "{name}"),
            None => assert!(got.as_deref().is_none_or(|text| !names.iter().any(|n| n == text)), "{name}: the fee rules accept it, got {got:?}"),
        }
    }
}

#[test]
fn every_activation_row_of_the_vector_file_through_the_registry_and_the_precompile_provider() {
    let frames = doc(include_str!("../../guest/frames/vectors/frames.json"));
    let rows = frames["activation"].as_array().unwrap();
    assert!(rows.len() >= 3);
    let key = key65(1);
    let raw = signed(&key, vec![verify(), call(APP, 100_000)], 1);
    for row in rows {
        let name = row["name"].as_str().unwrap();
        let entries = row["entries"].as_array().unwrap();
        let mut settings = ostia_frames::Settings { len: entries.len(), entries: [ostia_frames::RuleEntry { rev: 0, time: 0, gas: [None; 3] }; ostia_frames::MAX_RULE_SETS] };
        for (i, e) in entries.iter().enumerate() {
            settings.entries[i] = ostia_frames::RuleEntry { rev: e[0].as_u64().unwrap() as u32, time: e[1].as_u64().unwrap(), gas: [Some(66_200), Some(112_600), None] };
        }
        let factory = ostia_node::FrameEvmFactory::new(Some(mldsa_settings())).with_frames(Some(settings));
        for at in row["at"].as_array().unwrap() {
            let time = at[0].as_u64().unwrap();
            let active = !at[1].is_null();
            let mut evm = evm_at_with(&factory, time, &world65(&key, &[]));
            // The precompile provider: the claim-only verifier addresses are there exactly when a rule set is.
            for verifier in [ostia_frames::MLDSA65_VERIFIER, ostia_frames::MLDSA87_VERIFIER] {
                assert_eq!(evm.precompiles().contains(&Address::new(verifier)), active, "{name} at {time}");
            }
            // The registry: the type is refused before the first rule set and handled from it.
            let result = run(&mut evm, raw.clone());
            let refused = matches!(result, Err(evm2::registry::HandlerError::UnsupportedTransactionType(6)));
            assert_eq!(refused, !active, "{name} at {time}: {:?}", result.map(|r| statuses(&r.ext)));
        }
    }
}
