// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The claim vectors of the core crate (`guest/frames/vectors/claims65.json`, `claims87.json` and `claims-slh128s.json`: proof frames with real signatures, valid and spoiled in each way the design lists)
//! through the guest's own frame handler. The node replays the same files (`node/tests/vectors.rs`), so the two engines are held to the same rows. The vectors' sender has no code: a
//! claim that holds takes the transaction on to its VERIFY frame, where the default code cannot approve (`VerifyFailed`), and a claim that does not hold stops at its proof frame
//! (`ClaimFailed`).

mod common;
use alloy_primitives::{hex, Address, Bytes, B256};
use common::*;
use guest_reth::frame::{tx::FrameTransaction, OstiaGuestFactory};
use ostia_frames::{RuleEntry, Settings};
use serde_json::Value;

/// The EVM the file's own `settings` describe: the ML-DSA prices and the rule set's verifier gas that its proof frames were made for.
fn factory_of(doc: &Value) -> OstiaGuestFactory {
    let s = &doc["settings"];
    let n = |k: &str| s[k].as_u64().unwrap_or_else(|| panic!("settings.{k}"));
    let mldsa = ostia_mldsa::Settings {
        time: n("time"),
        base44: n("base44"),
        base65: n("base65"),
        per_word: n("perWord"),
        l87: Some(ostia_mldsa::Level87 { time87: n("time87"), base87: n("base87") }),
    };
    let entry = RuleEntry { rev: 1, time: T, gas: [Some(n("mldsa65Gas")), Some(n("mldsa87Gas")), None] };
    let blank = RuleEntry { rev: 0, time: 0, gas: [None; 3] };
    OstiaGuestFactory::new(Some(mldsa)).with_frames(Some(Settings { len: 1, entries: [entry, blank, blank, blank] }))
}

/// The EVM `claims-slh128s.json`'s head describes: its ML-DSA prices, its SLH-DSA figures, and a rule set 2 from `T` that holds the three rows with the head's gas.
fn slh_factory_of(doc: &Value) -> OstiaGuestFactory {
    let s = &doc["settings"];
    let n = |k: &str| s["mldsa"][k].as_u64().unwrap_or_else(|| panic!("settings.mldsa.{k}"));
    let mldsa = ostia_mldsa::Settings {
        time: n("time"),
        base44: n("base44"),
        base65: n("base65"),
        per_word: n("perWord"),
        l87: Some(ostia_mldsa::Level87 { time87: n("time87"), base87: n("base87") }),
    };
    let slh = |k: &str| s["ostiaSlhDsa"][k].as_u64().unwrap_or_else(|| panic!("settings.ostiaSlhDsa.{k}"));
    let slhdsa = ostia_slhdsa::Settings { time: slh("time"), base128s: slh("base128s"), base192s: slh("base192s"), base256s: slh("base256s"), per_word: slh("perWord") };
    let gas = |k: &str| Some(s["verifiers"][k].as_u64().unwrap_or_else(|| panic!("settings.verifiers.{k}")));
    let entry = RuleEntry { rev: 2, time: T, gas: [gas("0x7713"), gas("0x7714"), gas("0x7715")] };
    let blank = RuleEntry { rev: 0, time: 0, gas: [None; 3] };
    OstiaGuestFactory::from_schedule(Some(ostia_frames::MlDsaSchedule::single(mldsa)), Some(slhdsa)).with_frames(Some(Settings { len: 1, entries: [entry, blank, blank, blank] }))
}

fn replay(text: &str, at_least: usize, build: fn(&Value) -> OstiaGuestFactory) {
    let doc: Value = serde_json::from_str(text).expect("the vector file is JSON");
    let factory = build(&doc);
    let rows = doc["claims"].as_array().expect("claims");
    assert!(rows.len() >= at_least, "{} rows", rows.len());
    let mut holds = 0;
    let mut fails = 0;
    for row in rows {
        let name = row["name"].as_str().unwrap();
        let raw = hex::decode(row["tx"].as_str().unwrap()).unwrap();
        let tx = ostia_frames::decode(&raw).unwrap_or_else(|e| panic!("{name}: the vector does not decode: {e:?}"));
        let sender = Address::new(tx.sender);
        // The sender is at the transaction's own nonce, so that the start check passes and the claim is what is under test.
        let mut chain = Chain::new();
        chain.account(sender, tx.nonce, 10u128.pow(18), &[]);
        let ftx = FrameTransaction::new(Bytes::from(raw.clone()));
        assert_eq!(ftx.sender(), sender, "{name}");
        let want = B256::from_slice(&hex::decode(row["sigHash"].as_str().unwrap()).unwrap());
        let got = ostia_frames::sig_hash(&tx, guest_reth::frame::tx::keccak_parts).unwrap();
        assert_eq!(B256::from(got), want, "{name}: the signature hash");
        // Run it through the handler, as the guest runs a transaction of a block.
        use alloy_evm::EvmFactory;
        let mut evm = factory.create_evm(chain.db.clone(), env_at(T));
        let err = match evm.transact_frame_tx(&ftx, sender, 0) {
            Ok(_) => panic!("{name}: the sender has no code, so its VERIFY frame cannot approve"),
            Err(revm::context_interface::result::EVMError::Transaction(revm::context_interface::result::InvalidTransaction::Str(s))) => s.to_string(),
            Err(e) => panic!("{name}: not a rule's refusal: {e:?}"),
        };
        match row["expect"].as_str().unwrap() {
            "Holds" => {
                holds += 1;
                assert_eq!(err, "VerifyFailed", "{name}: the claim holds, so the transaction goes on to its VERIFY frame");
            }
            // A target that is not a protocol verifier is a contract verifier here, and the vectors' targets hold no code, so the pure context refuses it.
            "Fails" | "ContractVerifier" => {
                fails += 1;
                assert_eq!(err, "ClaimFailed", "{name}");
            }
            other => panic!("{name}: unknown expectation {other}"),
        }
    }
    assert!(holds >= 1 && fails >= 10, "the file has claims that hold and claims that fail: {holds} and {fails}");
}

#[test]
fn every_ml_dsa_65_claim_of_the_vector_file() {
    replay(include_str!("../../../../../frames/vectors/claims65.json"), 20, factory_of);
}

#[test]
fn every_ml_dsa_87_claim_of_the_vector_file() {
    replay(include_str!("../../../../../frames/vectors/claims87.json"), 20, factory_of);
}

#[test]
fn every_slh_dsa_128s_claim_of_the_vector_file() {
    replay(include_str!("../../../../../frames/vectors/claims-slh128s.json"), 20, slh_factory_of);
}
