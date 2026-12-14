// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The activation of frame transactions is read from the genesis' `ostiaFrames`, beside `ostiaMlDsa`: absent means never, a valid list is the node's rule sets, and every
//! `ostia_frames::ConfigError` stops the node at its start with a message that names the field.
mod common;

use alloy_primitives::{Address, U256};
use common::*;
use ostia_node::{chain_spec_settings, FrameEvmFactory};
use alloy_genesis::Genesis;
use reth_chainspec::ChainSpec;
use serde_json::{json, Value};

fn mldsa() -> Value {
    json!({"time": 0, "base44": 39168, "base65": 65720, "perWord": 42, "time87": 0, "base87": 112000})
}

fn rule_set(rev: u64, time: u64) -> Value {
    json!({"rev": rev, "time": time, "mldsa65Gas": 66200, "mldsa87Gas": 112600})
}

/// A chain spec whose config has the given extra fields.
fn spec(extra: Value) -> ChainSpec {
    let mut config = json!({
        "chainId": 770101, "homesteadBlock": 0, "eip150Block": 0, "eip155Block": 0, "eip158Block": 0, "byzantiumBlock": 0, "constantinopleBlock": 0,
        "petersburgBlock": 0, "istanbulBlock": 0, "berlinBlock": 0, "londonBlock": 0, "mergeNetsplitBlock": 0, "shanghaiTime": 0, "cancunTime": 0,
        "pragueTime": 0, "osakaTime": 0, "terminalTotalDifficulty": 0, "terminalTotalDifficultyPassed": true
    });
    for (k, v) in extra.as_object().unwrap() {
        config[k] = v.clone();
    }
    let genesis: Genesis = serde_json::from_value(json!({
        "config": config, "nonce": "0x0", "timestamp": "0x0", "extraData": "0x", "gasLimit": "0x1c9c380", "difficulty": "0x0",
        "mixHash": "0x0000000000000000000000000000000000000000000000000000000000000000", "coinbase": "0x0000000000000000000000000000000000000000",
        "baseFeePerGas": "0x3b9aca00", "alloc": {}
    }))
    .unwrap();
    ChainSpec::from(genesis)
}

fn refusal(extra: Value) -> String {
    format!("{:#}", chain_spec_settings(&spec(extra)).expect_err("the node refuses to start"))
}

#[test]
fn a_genesis_with_no_ostia_frames_has_no_frame_rules() {
    let settings = chain_spec_settings(&spec(json!({"ostiaMlDsa": mldsa()}))).unwrap();
    assert!(settings.frames.is_none());
    assert!(settings.mldsa.is_some());
    let settings = chain_spec_settings(&spec(json!({}))).unwrap();
    assert!(settings.frames.is_none() && settings.mldsa.is_none());
}

#[test]
fn a_valid_ostia_frames_is_read_beside_ostia_mldsa() {
    let settings = chain_spec_settings(&spec(json!({"ostiaMlDsa": mldsa(), "ostiaFrames": [rule_set(1, 1000)]}))).unwrap();
    let frames = settings.frames.expect("the rule sets");
    assert_eq!(frames.len, 1);
    assert_eq!((frames.entries[0].rev, frames.entries[0].time, frames.entries[0].gas), (1, 1000, [Some(66_200), Some(112_600), None]));
}

#[test]
fn a_rev_2_ostia_frames_holds_the_rows_it_lists() {
    let rev_2 = json!({"rev": 2, "time": 1000, "verifiers": {"0x7713": 66_200}});
    let settings = chain_spec_settings(&spec(json!({"ostiaMlDsa": mldsa(), "ostiaFrames": [rev_2]}))).unwrap();
    let entry = settings.frames.expect("the rule sets").entries[0];
    assert_eq!((entry.rev, entry.time, entry.gas), (2, 1000, [Some(66_200), None, None]));
    // A row the config lists that is no row of the table stops the node at its start, by name.
    let unknown = json!({"rev": 2, "time": 1000, "verifiers": {"0x7716": 66_200}});
    assert!(refusal(json!({"ostiaMlDsa": mldsa(), "ostiaFrames": [unknown]})).contains("UnknownVerifier"));
}

#[test]
fn the_factory_of_a_chain_serves_the_frame_rules_from_the_genesis_time() {
    let chain = spec(json!({"ostiaMlDsa": mldsa(), "ostiaFrames": [rule_set(1, T)]}));
    let factory = FrameEvmFactory::from_chain_spec(&chain).unwrap();
    let key = key65(1);
    // From the time of the first rule set a frame transaction runs and the claim-only verifier addresses are in the precompile set; before it, neither.
    for (time, active) in [(T - 1, false), (T, true), (T + 1, true)] {
        let mut evm = evm_at_with(&factory, time, &world65(&key, &[]));
        assert_eq!(evm.precompiles().contains(&Address::new(ostia_frames::MLDSA65_VERIFIER)), active, "time {time}");
        let result = run(&mut evm, signed(&key, vec![verify(), call(APP, 100_000)], 1));
        match (active, result) {
            (true, Ok(r)) => assert_eq!(statuses(&r.ext), [1, 1, 1]),
            (false, Err(evm2::registry::HandlerError::UnsupportedTransactionType(6))) => {}
            (_, other) => panic!("time {time}: {:?}", other.map(|r| statuses(&r.ext))),
        }
    }
}

#[test]
fn the_factory_of_a_chain_without_ostia_frames_refuses_the_type_always() {
    let chain = spec(json!({"ostiaMlDsa": mldsa()}));
    let factory = FrameEvmFactory::from_chain_spec(&chain).unwrap();
    let key = key65(1);
    let mut evm = evm_at_with(&factory, u64::MAX, &world65(&key, &[]));
    assert!(!evm.precompiles().contains(&Address::new(ostia_frames::MLDSA65_VERIFIER)));
    let err = run(&mut evm, signed(&key, vec![verify(), call(APP, 100_000)], 1)).expect_err("never");
    assert!(matches!(err, evm2::registry::HandlerError::UnsupportedTransactionType(6)), "{err:?}");
    let _ = U256::ZERO;
}

#[test]
fn every_config_error_of_ostia_frames_stops_the_node_and_names_the_field() {
    // (what the genesis has, the error the core crate gives)
    let named = |error: &str, row: ostia_frames::Address| format!("{error}({row:?})");
    let (not_served_65, not_served_87) = (named("PrecompileNotServed", ostia_frames::MLDSA65_VERIFIER), named("PrecompileNotServed", ostia_frames::MLDSA87_VERIFIER));
    let (below_65, below_87) = (named("VerifierGasBelowCost", ostia_frames::MLDSA65_VERIFIER), named("VerifierGasBelowCost", ostia_frames::MLDSA87_VERIFIER));
    let cases: Vec<(&str, Value, Value, &str)> = vec![
        ("not an array", mldsa(), json!({"rev": 1}), "NotAnArray"),
        ("an entry that is not an object", mldsa(), json!([5]), "NotAnObject"),
        ("a missing key", mldsa(), json!([{"rev": 1, "time": 1000, "mldsa65Gas": 66200}]), "MissingKey(\"mldsa87Gas\")"),
        ("an unknown key", mldsa(), json!([{"rev": 1, "time": 1000, "mldsa65Gas": 66200, "mldsa87Gas": 112600, "extra": 1}]), "UnknownKey"),
        ("a value that is not a number", mldsa(), json!([{"rev": 1, "time": "1000", "mldsa65Gas": 66200, "mldsa87Gas": 112600}]), "BadValue(\"time\")"),
        ("more rule sets than the node holds", mldsa(), json!([rule_set(1, 10), rule_set(2, 20), rule_set(3, 30), rule_set(4, 40), rule_set(5, 50)]), "TooManyRuleSets"),
        ("a revision the node does not know", mldsa(), json!([rule_set(3, 1000)]), "UnknownRev(3)"),
        ("revisions that do not rise", mldsa(), json!([rule_set(1, 1000), rule_set(1, 2000)]), "RevNotIncreasing"),
        // TimeNotIncreasing is not reachable with entries that are all rev 1: the revision check comes first (guest/frames/tests/activation.rs reads a rev 2 after a rev 1).
        ("no ostiaMlDsa", Value::Null, json!([rule_set(1, 1000)]), "NeedsMlDsa"),
        ("an ostiaMlDsa with no ML-DSA-87", json!({"time": 0, "base44": 39168, "base65": 65720, "perWord": 42}), json!([rule_set(1, 1000)]), "NeedsMlDsa"),
        ("a start before ostiaMlDsa.time", json!({"time": 5000, "base44": 39168, "base65": 65720, "perWord": 42, "time87": 5000, "base87": 112000}), json!([rule_set(1, 1000)]), not_served_65.as_str()),
        ("a start before time87", json!({"time": 0, "base44": 39168, "base65": 65720, "perWord": 42, "time87": 5000, "base87": 112000}), json!([rule_set(1, 1000)]), not_served_87.as_str()),
        ("an ML-DSA-65 gas below its cost", mldsa(), json!([{"rev": 1, "time": 1000, "mldsa65Gas": 1, "mldsa87Gas": 112600}]), below_65.as_str()),
        ("an ML-DSA-87 gas below its cost", mldsa(), json!([{"rev": 1, "time": 1000, "mldsa65Gas": 66200, "mldsa87Gas": 1}]), below_87.as_str()),
    ];
    for (what, mldsa, frames, want) in cases {
        let mut extra = json!({"ostiaFrames": frames});
        if !mldsa.is_null() {
            extra["ostiaMlDsa"] = mldsa;
        }
        let message = refusal(extra);
        assert!(message.contains("ostiaFrames"), "{what}: the message names the field: {message}");
        assert!(message.contains(want), "{what}: the message names the error {want}: {message}");
    }
}

fn slhdsa(time: u64) -> Value {
    json!({"time": time, "base128s": 31113, "base192s": 91255, "base256s": 136595, "perWord": 30})
}

/// A rule set 2 that holds all three rows.
fn rule_set_2_with_slh(time: u64, g: u64) -> Value {
    json!({"rev": 2, "time": time, "verifiers": {"0x7713": 66_200, "0x7714": 112_600, "0x7715": g}})
}

#[test]
fn ostia_slhdsa_is_read_beside_the_others_and_an_invalid_one_stops_the_node_by_name() {
    let settings = chain_spec_settings(&spec(json!({"ostiaSlhDsa": slhdsa(1000)}))).unwrap();
    let s = settings.slhdsa.expect("the settings");
    assert_eq!((s.time, s.base128s, s.base192s, s.base256s, s.per_word), (1000, 31_113, 91_255, 136_595, 30));
    assert!(settings.mldsa.is_none() && settings.frames.is_none());
    assert!(chain_spec_settings(&spec(json!({"ostiaMlDsa": mldsa()}))).unwrap().slhdsa.is_none(), "absent means never");
    for (what, field, want) in [
        ("a missing key", json!({"time": 1000, "base128s": 1, "base192s": 1, "base256s": 1}), "MissingKey(\"perWord\")"),
        ("an unknown key", json!({"time": 1000, "base128s": 1, "base192s": 1, "base256s": 1, "perWord": 1, "extra": 1}), "UnknownKey"),
        ("a value that is not a number", json!({"time": "1000", "base128s": 1, "base192s": 1, "base256s": 1, "perWord": 1}), "BadValue(\"time\")"),
        ("not an object", json!(5), "NotAnObject"),
    ] {
        let message = refusal(json!({"ostiaSlhDsa": field}));
        assert!(message.contains("ostiaSlhDsa") && message.contains(want), "{what}: {message}");
    }
}

#[test]
fn a_rev_2_ostia_frames_that_holds_0x7715_needs_ostia_slhdsa_from_its_time_and_its_floor() {
    let read = |slh: Option<Value>, set: Value| {
        let mut extra = json!({"ostiaMlDsa": mldsa(), "ostiaFrames": [set]});
        if let Some(s) = slh {
            extra["ostiaSlhDsa"] = s;
        }
        chain_spec_settings(&spec(extra))
    };
    let entry = read(Some(slhdsa(1000)), rule_set_2_with_slh(1000, 31_200)).unwrap().frames.expect("the rule sets").entries[0];
    assert_eq!((entry.rev, entry.time, entry.gas), (2, 1000, [Some(66_200), Some(112_600), Some(31_200)]));
    let named = format!("PrecompileNotServed({:?})", ostia_frames::VERIFIERS[2].address);
    for (what, slh) in [("no ostiaSlhDsa", None), ("one second early", Some(slhdsa(1001)))] {
        let message = format!("{:#}", read(slh, rule_set_2_with_slh(1000, 31_200)).expect_err(what));
        assert!(message.contains("ostiaFrames") && message.contains(&named), "{what}: {message}");
    }
    // The floor is 31,113 + 30 + (30 + 6): one gas less is refused by name.
    assert!(read(Some(slhdsa(1000)), rule_set_2_with_slh(1000, 31_179)).is_ok());
    let message = format!("{:#}", read(Some(slhdsa(1000)), rule_set_2_with_slh(1000, 31_178)).expect_err("below the floor"));
    assert!(message.contains(&format!("VerifierGasBelowCost({:?})", ostia_frames::VERIFIERS[2].address)), "{message}");
}

#[test]
fn the_factory_of_a_chain_with_ostia_slhdsa_alone_serves_its_precompiles_from_its_time() {
    let factory = FrameEvmFactory::from_chain_spec(&spec(json!({"ostiaSlhDsa": slhdsa(T)}))).unwrap();
    for (time, served) in [(T - 1, false), (T, true), (u64::MAX, true)] {
        let evm = evm_at_with(&factory, time, &[]);
        for b in 0x12..=0x17u8 {
            assert_eq!(evm.precompiles().contains(&Address::with_last_byte(b)), served && b >= 0x15, "{b:#x} at {time}");
        }
    }
}

fn price(time: u64) -> Value {
    json!({"time": time, "base44": 24000, "base65": 37400, "base87": 56800, "perWord": 6})
}

/// `ostiaMlDsa` with the new prices from 1000, which is `time87` and the first rule set's time.
fn mldsa_with_prices() -> Value {
    let mut v = mldsa();
    v["time87"] = json!(1000);
    v["prices"] = json!([price(1000)]);
    v
}

fn rule_set_gas(time: u64, g65: u64, g87: u64) -> Value {
    json!({"rev": 1, "time": time, "mldsa65Gas": g65, "mldsa87Gas": g87})
}

#[test]
fn a_genesis_without_a_price_list_has_the_one_entry_it_always_had() {
    let settings = chain_spec_settings(&spec(json!({"ostiaMlDsa": mldsa()}))).unwrap();
    let schedule = settings.mldsa.unwrap();
    assert!(schedule.prices().is_empty());
    for t in [0, 1000, u64::MAX] {
        assert_eq!(schedule.at(t), *schedule.base());
    }
}

#[test]
fn a_price_list_is_read_with_the_rule_set_and_prices_the_blocks_by_time() {
    let extra = json!({"ostiaMlDsa": mldsa_with_prices(), "ostiaFrames": [rule_set_gas(1000, 38_000, 57_500)]});
    let settings = chain_spec_settings(&spec(extra)).unwrap();
    let schedule = settings.mldsa.unwrap();
    assert_eq!(schedule.at(999).base65, 65_720);
    assert_eq!(schedule.at(1000).base65, 37_400);
    assert_eq!(schedule.at(1000).per_word, 6);
    assert_eq!(schedule.at(1000).l87.unwrap().base87, 56_800);
}

#[test]
fn the_price_list_is_refused_where_it_is_not_valid_and_the_node_does_not_start() {
    let frames = json!([rule_set_gas(1000, 38_000, 57_500)]);
    let with = |mldsa: Value, frames: Value| refusal(json!({"ostiaMlDsa": mldsa, "ostiaFrames": frames}));
    // a price list needs a rule set at its time
    let m = refusal(json!({"ostiaMlDsa": mldsa_with_prices()}));
    assert!(m.contains("PricesNeedRuleSet"), "{m}");
    let m = with(mldsa_with_prices(), json!([rule_set_gas(2000, 38_000, 57_500)]));
    assert!(m.contains("PriceTimeNotRuleSetTime"), "{m}");
    let mut late = mldsa_with_prices();
    late["time87"] = json!(500);
    let m = with(late, frames.clone());
    assert!(m.contains("Time87NotRuleSetTime"), "{m}");
    // the verifier gas is judged against the new prices
    let m = with(mldsa_with_prices(), json!([rule_set_gas(1000, 37_801, 57_500)]));
    assert!(m.contains(&format!("VerifierGasBelowCost({:?})", ostia_frames::MLDSA65_VERIFIER)), "{m}");
    // an entry that is not valid names the field
    let mut bad = mldsa_with_prices();
    bad["prices"] = json!([{"time": 1000, "base44": 1}]);
    let m = with(bad, frames.clone());
    assert!(m.contains("ostiaMlDsa") && m.contains("PriceMissingKey"), "{m}");
    let mut bad = mldsa_with_prices();
    bad["prices"] = json!([price(1000), price(1000)]);
    let m = with(bad, frames);
    assert!(m.contains("ostiaMlDsa") && m.contains("TimeNotIncreasing"), "{m}");
}
