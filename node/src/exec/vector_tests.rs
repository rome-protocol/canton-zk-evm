// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The core crate's vector files through the six opcodes of the node: each opcode runs as a contract's instruction in the node's EVM, over the running transaction of the
//! file, and gives what the file says (a value, or a halt); `APPROVE` runs its 1,920 rows against the state the row describes.

use alloy_primitives::{Address, Bytes};
use evm2::{
    bytecode::Bytecode,
    env::BlockEnv,
    evm::{AccountInfo, InMemoryDB},
    interpreter::{Message, MessageKind},
    Evm, ExecutionConfig, SpecId, Version,
};
use ostia_frames::{Approval, FrameLoop, FrameResult};
use serde_json::Value;

use super::{ops, ActiveTx, OstiaTypes};
use crate::{frame_factory::FrameEvmFactory, frame_tx::keccak_parts};

const FRAMES: &str = include_str!("../../../guest/frames/vectors/frames.json");
const CLAIMS65: &str = include_str!("../../../guest/frames/vectors/claims65.json");

const SENDER: Address = Address::new([0x11; 20]);
const APP: Address = Address::new([0x33; 20]);
const OTHER: Address = Address::new([0x44; 20]);

fn unhex(s: &str) -> Vec<u8> {
    let s = s.strip_prefix("0x").unwrap_or(s);
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

fn doc(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn new_evm(accounts: &[(Address, AccountInfo)]) -> Evm<'static, OstiaTypes> {
    use reth_evm_ethereum::EvmFactory;
    let factory = FrameEvmFactory::new(None);
    let mut db = InMemoryDB::default();
    for (address, info) in accounts {
        db.insert_account_info(address, info.clone());
    }
    let mut version = Version::new(SpecId::OSAKA);
    version.chain_id = 770_101;
    let config = ExecutionConfig::<OstiaTypes>::for_spec_and_version(SpecId::OSAKA, version);
    Evm::<OstiaTypes>::new_with_execution_config(config, SpecId::OSAKA, BlockEnv::<OstiaTypes>::default(), factory.tx_registry(SpecId::OSAKA), db, factory.precompiles(SpecId::OSAKA))
}

/// The running transaction of `raw`, with its frame `cur` current, as the handler would have set it.
fn activate(evm: &mut Evm<'_, OstiaTypes>, raw: &[u8], cur: usize) {
    let txd = ostia_frames::decode(raw).unwrap();
    let sig_hash = ostia_frames::sig_hash(&txd, keccak_parts).unwrap();
    let mut active = ActiveTx::new(Bytes::copy_from_slice(raw), sig_hash, ostia_frames::claim_set(&txd, &sig_hash), SENDER, ostia_frames::U256::from_u64(100));
    active.cur = cur;
    active.cur_flags = txd.frames()[cur].flags;
    active.cur_target = Address::from(txd.resolved_target(cur));
    evm.ext_mut().active = Some(Box::new(active));
}

/// Runs `code` as the code of `destination` in a STATICCALL-free CALL with `gas`: the stop, the output and the gas used.
fn probe(evm: &mut Evm<'_, OstiaTypes>, code: &[u8], destination: Address, gas: u64) -> (evm2::interpreter::InstrStop, Bytes, u64) {
    use evm2::interpreter::Host;
    let mut message = Message::<OstiaTypes> {
        kind: MessageKind::Call,
        depth: evm.initial_call_depth(),
        gas_limit: gas,
        destination,
        call_target: destination,
        caller: Address::from(ostia_frames::ENTRY_POINT),
        code: Bytecode::new_legacy(Bytes::copy_from_slice(code)),
        code_address: destination,
        ..Message::<OstiaTypes>::default()
    };
    let result = evm.execute_message(&mut message).unwrap();
    (result.stop, result.output.clone(), gas - result.gas.remaining())
}

fn push8(v: u64) -> Vec<u8> {
    let mut c = vec![0x67];
    c.extend_from_slice(&v.to_be_bytes());
    c
}

/// `... op; PUSH0; MSTORE; PUSH1 32; PUSH0; RETURN`: the opcode's one result, returned.
fn returning_word(mut c: Vec<u8>, op: u8) -> Vec<u8> {
    c.push(op);
    c.extend_from_slice(&[0x5f, 0x52, 0x60, 0x20, 0x5f, 0xf3]);
    c
}

fn word(v: &Value) -> Vec<u8> {
    unhex(v.as_str().unwrap())
}

/// The vector's expected value: `Some(word)` or a halt.
fn expect_word(label: &str, got: (evm2::interpreter::InstrStop, Bytes, u64), want: &Value) {
    if want.is_null() {
        assert!(!got.0.is_success(), "{label}: the opcode halts, got {:?}", got.0);
    } else {
        assert!(got.0.is_success(), "{label}: stopped with {:?}", got.0);
        assert_eq!(got.1.as_ref(), word(want).as_slice(), "{label}");
    }
}

#[test]
fn txparam_rows_of_the_vector_file() {
    let ops_doc = &doc(FRAMES)["opcodes"];
    let raw = unhex(ops_doc["tx"].as_str().unwrap());
    let rows = ops_doc["txparam"].as_array().unwrap();
    assert!(rows.len() >= 20);
    for row in rows {
        let (cur, param) = (row[0].as_u64().unwrap() as usize, row[1].as_u64().unwrap());
        let mut evm = new_evm(&[]);
        activate(&mut evm, &raw, cur);
        let got = probe(&mut evm, &returning_word(push8(param), ostia_frames::OP_TXPARAM), APP, 100_000);
        expect_word(&format!("TXPARAM cur {cur} param {param}"), got, &row[2]);
    }
}

#[test]
fn frameparam_rows_of_the_vector_file_after_three_frames() {
    let ops_doc = &doc(FRAMES)["opcodes"];
    let raw = unhex(ops_doc["tx"].as_str().unwrap());
    let rows = ops_doc["frameparamAfterThreeFrames"].as_array().unwrap();
    assert!(rows.len() >= 20);
    for row in rows {
        let (index, param) = (row[0].as_u64().unwrap(), row[1].as_u64().unwrap());
        let mut evm = new_evm(&[]);
        activate(&mut evm, &raw, 3);
        // Three frames done, as the file says: frame i succeeded having used 10 * (i + 1), and the second approved.
        let txd = ostia_frames::decode(&raw).unwrap();
        let mut lp = FrameLoop::new();
        for i in 0..3 {
            lp.begin_frame(&txd, i).unwrap();
            if i == 1 {
                lp.set_approval(Approval { sender_approved: true, payer: Some(SENDER.0 .0) });
            }
            lp.end_frame(&txd, i, FrameResult::Success, 10 * (i as u64 + 1)).unwrap();
        }
        evm.ext_mut().active.as_mut().unwrap().lp = lp;
        // `index` is the top of the stack: pushed last.
        let mut code = push8(param);
        code.extend(push8(index));
        let got = probe(&mut evm, &returning_word(code, ostia_frames::OP_FRAMEPARAM), APP, 100_000);
        expect_word(&format!("FRAMEPARAM index {index} param {param}"), got, &row[2]);
    }
}

#[test]
fn framedata_rows_of_the_vector_file_through_the_load_and_the_copy() {
    let ops_doc = &doc(FRAMES)["opcodes"];
    let raw = unhex(ops_doc["tx"].as_str().unwrap());
    let rows = ops_doc["framedata"].as_array().unwrap();
    assert!(rows.len() >= 10);
    for row in rows {
        let (cur, index) = (row[0].as_u64().unwrap() as usize, row[1].as_u64().unwrap());
        // FRAMEDATACOPY(0, 0, len, index): the data, or a halt.
        let want = (!row[2].is_null()).then(|| word(&row[2]));
        let len = want.as_ref().map_or(0, |d| d.len()) as u64;
        let mut evm = new_evm(&[]);
        activate(&mut evm, &raw, cur);
        let mut code = push8(index);
        code.extend(push8(len));
        code.extend_from_slice(&[0x5f, 0x5f, ostia_frames::OP_FRAMEDATACOPY]);
        code.extend(push8(len));
        code.extend_from_slice(&[0x5f, 0xf3]);
        let (stop, output, _) = probe(&mut evm, &code, APP, 100_000);
        match &want {
            Some(data) => {
                assert!(stop.is_success(), "FRAMEDATACOPY cur {cur} index {index}: {stop:?}");
                assert_eq!(output.as_ref(), data.as_slice(), "FRAMEDATACOPY cur {cur} index {index}");
            }
            None => assert!(!stop.is_success(), "FRAMEDATACOPY cur {cur} index {index} halts"),
        }
        // FRAMEDATALOAD(0, index): the first word of the data padded with zeros, or a halt.
        let mut evm = new_evm(&[]);
        activate(&mut evm, &raw, cur);
        let mut code = push8(index);
        code.push(0x5f);
        let (stop, output, _) = probe(&mut evm, &returning_word(code, ostia_frames::OP_FRAMEDATALOAD), APP, 100_000);
        match &want {
            Some(data) => {
                assert!(stop.is_success(), "FRAMEDATALOAD cur {cur} index {index}: {stop:?}");
                let mut first = [0u8; 32];
                let n = data.len().min(32);
                first[..n].copy_from_slice(&data[..n]);
                assert_eq!(output.as_ref(), first.as_slice(), "FRAMEDATALOAD cur {cur} index {index}");
            }
            None => assert!(!stop.is_success(), "FRAMEDATALOAD cur {cur} index {index} halts"),
        }
    }
}

#[test]
fn hasclaim_holds_for_each_claim_of_the_vector_file_that_holds_and_for_nothing_else() {
    let claims = doc(CLAIMS65);
    let mut checked = 0;
    for row in claims["claims"].as_array().unwrap() {
        if row["expect"].as_str() != Some("Holds") {
            continue;
        }
        let raw = word(&row["tx"]);
        let txd = ostia_frames::decode(&raw).unwrap();
        let sig_hash = ostia_frames::sig_hash(&txd, keccak_parts).unwrap();
        let frame = txd.frames()[0];
        let key: [u8; 32] = frame.data[..32].try_into().unwrap();
        let msg: [u8; 32] = if frame.data[32..64] == [0u8; 32] { sig_hash } else { frame.data[32..64].try_into().unwrap() };
        let verifier = frame.target.unwrap();
        let mut padded = [0u8; 32];
        padded[12..].copy_from_slice(&verifier);
        // HASCLAIM(verifier (top), key, msg): push msg, key, verifier.
        let code = |key: [u8; 32], msg: [u8; 32]| {
            let mut c = vec![0x7f];
            c.extend_from_slice(&msg);
            c.push(0x7f);
            c.extend_from_slice(&key);
            c.push(0x7f);
            c.extend_from_slice(&padded);
            returning_word(c, ostia_frames::OP_HASCLAIM)
        };
        let mut evm = new_evm(&[]);
        activate(&mut evm, &raw, 1.min(txd.count() - 1));
        let (stop, output, _) = probe(&mut evm, &code(key, msg), APP, 100_000);
        assert!(stop.is_success(), "{}: {stop:?}", row["name"]);
        assert_eq!(output.last(), Some(&1), "{}: the claim holds", row["name"]);
        let mut other = msg;
        other[31] ^= 1;
        let (_, output, _) = probe(&mut evm, &code(key, other), APP, 100_000);
        assert_eq!(output.last(), Some(&0), "{}: a claim of another message does not", row["name"]);
        checked += 1;
    }
    assert!(checked >= 3);
}

/// The 1,920 rows of the vector file's `approve`, through the APPROVE opcode in a contract at the row's address, over the state the row describes: the account the frame
/// targets with the row's balance, the sender dead or not, and the approval context the row starts from. The result is read back from the stop, the context, the sender's
/// nonce, the payer's balance and the gas.
#[test]
fn approve_rows_of_the_vector_file() {
    let rows = doc(FRAMES)["approve"].as_array().unwrap().clone();
    assert_eq!(rows.len(), 1920);
    let raw = unhex(doc(FRAMES)["opcodes"]["tx"].as_str().unwrap());
    let (mut run, mut skipped) = (0, 0);
    for row in &rows {
        let row = row.as_str().unwrap();
        let (lhs, rhs) = row.split_once(" => ").unwrap();
        let f: Vec<u64> = lhs.split(',').map(|x| x.parse().unwrap()).collect();
        let (sa, payer, scope, flags, rs, addr_ok, bal, dead) = (f[0] == 1, f[1] == 1, f[2], f[3] as u8, f[4] == 1, f[5] == 1, f[6], f[7] == 1);
        // The resolved target is the sender in a row where `rs` is set: its balance is then both the payer's and the sender's, and the row must be one the state can hold.
        if rs && dead && bal > 0 {
            skipped += 1;
            continue;
        }
        let resolved = if rs { SENDER } else { APP };
        let sender_info = if dead { AccountInfo::default() } else { AccountInfo { nonce: 1, ..Default::default() } };
        let mut accounts = vec![(resolved, AccountInfo { balance: alloy_primitives::U256::from(bal), nonce: sender_info.nonce, ..Default::default() })];
        if !rs {
            accounts.push((SENDER, sender_info));
        }
        let mut evm = new_evm(&accounts);
        // The transaction's own frame 0 stands for the running frame: its flags and target are set to the row's.
        activate(&mut evm, &raw, 0);
        {
            let a = evm.ext_mut().active.as_deref_mut().unwrap();
            a.cur_flags = flags;
            a.cur_target = resolved;
        }
        ops::write_approval(&mut evm, &Approval { sender_approved: sa, payer: payer.then_some([0x44; 20]) });
        let nonce_before = evm.state_mut().account(&SENDER).unwrap().nonce();
        let balance_before = evm.state_mut().account(&resolved).unwrap().balance();
        let mut code = push8(scope);
        code.extend_from_slice(&[0x5f, 0x5f, ostia_frames::OP_APPROVE]);
        let executing = if addr_ok { resolved } else { OTHER };
        let (stop, _, used) = probe(&mut evm, &code, executing, 200_000);
        let got = if stop.is_revert() {
            "revert".to_string()
        } else {
            assert!(stop.is_success(), "{row}: stopped with {stop:?}");
            let now = ops::read_approval(&mut evm);
            let nonce_after = evm.state_mut().account(&SENDER).unwrap().nonce();
            let balance_after = evm.state_mut().account(&resolved).unwrap().balance();
            // 7 gas of pushes (the 8-byte push, two PUSH0); the rest is the state charge.
            format!(
                "grant:{},{},{},{},{}",
                now.sender_approved as u8,
                now.payer.is_some() as u8,
                used - 7,
                (nonce_after == nonce_before + 1) as u8,
                (balance_before - balance_after == alloy_primitives::U256::from(100)) as u8
            )
        };
        assert_eq!(got, rhs, "{row}");
        run += 1;
    }
    // The rows a state cannot hold (the payer is the sender, which is dead and has a balance) are the 480 that are left out.
    assert_eq!((run, skipped), (1440, 480));
}
