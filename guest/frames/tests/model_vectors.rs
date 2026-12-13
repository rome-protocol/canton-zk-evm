// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Replays vectors/frames-model.json, which the Lean model of rule set 1 writes (`formal/OstiaFramesProved/Vectors.lean`, from `Model.lean`), through the crate: every row of the approval table,
//! the frame loop driven as the model's adapter drives it, the anchors, the fee budget and the settlement, the preimage of the signature hash, and the check of both verifiers (with a test keccak
//! and a test ML-DSA check, which the Lean tool defines the same way). `PINS` records the file's SHA-256 (`FRAMES_MODEL_VECTORS_SHA256`), which `tests/static.sh` checks.
mod common;
use common::*;
use ostia_frames::*;
use ostia_frames_proved::preimage;
use ostia_frames_proved::verifier::{self, Crypto};
use serde_json::Value;

fn doc() -> Value {
    serde_json::from_str(include_str!("../vectors/frames-model.json")).unwrap()
}

fn addr_n(n: u64) -> Address {
    let mut a = [0u8; 20];
    a[12..].copy_from_slice(&n.to_be_bytes());
    a
}

fn num_of(a: &Address) -> u64 {
    u64::from_be_bytes(a[12..].try_into().unwrap())
}

fn n(v: &Value) -> u64 {
    v.as_u64().unwrap()
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn u256(v: &Value) -> U256 {
    U256::from_be_bytes(&word(s(v)))
}

fn mode_of(m: u64) -> Mode {
    match m {
        0 => Mode::Default,
        1 => Mode::Verify,
        2 => Mode::Sender,
        _ => Mode::Proof,
    }
}

#[test]
fn approve_rows() {
    let doc = doc();
    let rows = doc["approve"].as_array().unwrap();
    assert_eq!(rows.len(), 1920);
    for row in rows {
        let r = row.as_array().unwrap();
        let cur = Approval {
            sender_approved: n(&r[2]) == 1,
            payer: if n(&r[3]) == 1 { Some(addr_n(3)) } else { None },
        };
        let resolved = if n(&r[5]) == 1 { addr_n(1) } else { addr_n(2) };
        let input = ApproveInput {
            scope: U256::from_u64(n(&r[0])),
            address: if n(&r[4]) == 1 { resolved } else { addr_n(9) },
            frame_flags: n(&r[1]) as u8,
            resolved_target: resolved,
            sender: addr_n(1),
            payer_balance: U256::from_u64(if n(&r[6]) == 1 { 100 } else { 99 }),
            sender_dead: n(&r[7]) == 1,
            max_cost: U256::from_u64(100),
        };
        match (approve(&cur, &input), &r[8]) {
            (ApproveOutcome::Revert, Value::String(want)) => assert_eq!(want, "r", "{row}"),
            (
                ApproveOutcome::Grant {
                    next,
                    extra_gas,
                    increment_sender_nonce,
                    collect_max_cost,
                },
                Value::Array(g),
            ) => {
                assert_eq!(next.sender_approved, n(&g[0]) == 1, "{row}");
                let payer = match next.payer {
                    None => 0,
                    Some(p) if p == addr_n(3) => 1,
                    Some(p) if p == resolved => 2,
                    Some(_) => 9,
                };
                assert_eq!(payer, n(&g[1]), "{row}");
                assert_eq!(extra_gas, n(&g[2]), "{row}");
                assert_eq!(increment_sender_nonce, n(&g[3]) == 1, "{row}");
                assert_eq!(collect_max_cost, n(&g[4]) == 1, "{row}");
            }
            (_, want) => panic!(
                "{row}: the crate and the model disagree on grant or revert: the model says {want}"
            ),
        }
    }
}

/// What the adapter keeps beside the loop, which reverts with it (the model's `World`).
#[derive(Clone, Copy)]
struct World {
    nonce: u64,
    creates: u64,
    collected: Option<(u64, u64)>,
}

fn status_code(s: Status) -> u64 {
    match s {
        Status::Failure => 0,
        Status::Success => 1,
        Status::Skipped => 2,
    }
}

fn loop_case(c: &Value) {
    let name = s(&c["name"]);
    let sender = addr_n(1);
    let mut tx = FrameTx::new(U256::from_u64(CHAIN_ID), n(&c["start"]), sender);
    let frames = c["frames"].as_array().unwrap();
    for (i, f) in frames.iter().enumerate() {
        let target = if n(&f[2]) == 0 {
            None
        } else {
            Some(addr_n(n(&f[2])))
        };
        tx.frames[i] = Frame {
            mode: mode_of(n(&f[0])),
            flags: n(&f[1]) as u8,
            target,
            exec_limit: n(&f[3]),
            state_limit: 0,
            value: U256::ZERO,
            data: &[],
        };
    }
    tx.n_frames = frames.len();
    let max_cost = n(&c["maxCost"]);
    let mut lp = FrameLoop::new();
    let mut w = World {
        nonce: n(&c["start"]),
        creates: 0,
        collected: None,
    };
    let mut checkpoint = w;
    let trace = c["trace"].as_array().unwrap();
    let reps = c["reps"].as_array().unwrap();
    let mut done_with_error = false;
    for (i, rep) in reps.iter().enumerate() {
        let want = trace[i].as_array().unwrap();
        let begin = match lp.begin_frame(&tx, i) {
            Err(e) => {
                assert_eq!(want[0], "err", "{name} frame {i}: {e:?}");
                assert_eq!(s(&want[1]), format!("{e:?}"), "{name} frame {i}");
                done_with_error = true;
                break;
            }
            Ok(b) => b,
        };
        let (begin_code, open) = match begin {
            Begin::Skip => (0, false),
            Begin::Run { open_batch } => (if open_batch { 2 } else { 1 }, open_batch),
        };
        let mut end_code = 0;
        if begin_code != 0 {
            let entry_world = w;
            if open {
                checkpoint = w;
            }
            let mut held = vec![(lp.approval(), w)];
            let flags = tx.frames[i].flags;
            let resolved = tx.frames[i].target.unwrap_or(sender);
            for ev in rep["evs"].as_array().unwrap() {
                match s(&ev[0]) {
                    "a" => {
                        let input = ApproveInput {
                            scope: U256::from_u64(n(&ev[1])),
                            address: addr_n(n(&ev[2])),
                            frame_flags: flags,
                            resolved_target: resolved,
                            sender,
                            payer_balance: U256::from_u64(n(&ev[3])),
                            sender_dead: n(&ev[4]) == 1,
                            max_cost: U256::from_u64(max_cost),
                        };
                        if let ApproveOutcome::Grant {
                            next,
                            extra_gas,
                            increment_sender_nonce,
                            collect_max_cost,
                        } = approve(&lp.approval(), &input)
                        {
                            if extra_gas == 0 || n(&ev[5]) == 1 {
                                lp.set_approval(next);
                                if increment_sender_nonce {
                                    w.nonce += 1;
                                }
                                if collect_max_cost {
                                    w.collected = Some((num_of(&resolved), max_cost));
                                }
                                held.push((next, w));
                            }
                        }
                    }
                    "c" => {
                        w.nonce += 1;
                        w.creates += 1;
                        held.push((lp.approval(), w));
                    }
                    _ => {
                        if let Some((a, w2)) = held.get(n(&ev[1]) as usize) {
                            lp.set_approval(*a);
                            w = *w2;
                        }
                    }
                }
            }
            let ok = n(&rep["ok"]) == 1;
            let result = if ok {
                FrameResult::Success
            } else {
                FrameResult::Failure
            };
            match lp.end_frame(&tx, i, result, n(&rep["gas"])) {
                Err(e) => {
                    assert_eq!(want[0], "err", "{name} frame {i}: {e:?}");
                    assert_eq!(s(&want[1]), format!("{e:?}"), "{name} frame {i}");
                    done_with_error = true;
                    break;
                }
                Ok(End::Continue) => {
                    if !ok {
                        w = entry_world;
                    }
                }
                Ok(End::Unroll { first_frame }) => {
                    w = checkpoint;
                    end_code = first_frame as u64 + 1;
                }
            }
        }
        assert_eq!(want[0], "ok", "{name} frame {i}");
        assert_eq!(begin_code, n(&want[1]), "{name} frame {i}: begin");
        assert_eq!(end_code, n(&want[2]), "{name} frame {i}: end");
        let st = want[3].as_array().unwrap();
        let a = lp.approval();
        assert_eq!(
            a.sender_approved,
            n(&st[0]) == 1,
            "{name} frame {i}: approved"
        );
        assert_eq!(
            a.payer.map(|p| num_of(&p)).unwrap_or(0),
            n(&st[1]),
            "{name} frame {i}: payer"
        );
        assert_eq!(w.nonce, n(&st[2]), "{name} frame {i}: nonce");
        assert_eq!(w.creates, n(&st[3]), "{name} frame {i}: creates");
        assert_eq!(
            w.collected.map(|(p, _)| p).unwrap_or(0),
            n(&st[4]),
            "{name} frame {i}: collected"
        );
        assert_eq!(
            status_code(lp.status(i).unwrap()),
            n(&st[5]),
            "{name} frame {i}: status"
        );
        assert_eq!(lp.gas_used(i).unwrap(), n(&st[6]), "{name} frame {i}: gas");
    }
    if !done_with_error {
        let fin = trace[reps.len()].as_array().unwrap();
        match lp.finish() {
            Ok(p) => {
                assert_eq!(fin[0], "payer", "{name}");
                assert_eq!(num_of(&p), n(&fin[1]), "{name}");
            }
            Err(e) => {
                assert_eq!(fin[0], "err", "{name}");
                assert_eq!(s(&fin[1]), format!("{e:?}"), "{name}");
            }
        }
    }
}

#[test]
fn loop_cases() {
    let doc = doc();
    let cases = doc["loop"].as_array().unwrap();
    assert!(cases.len() >= 200);
    for c in cases {
        loop_case(c);
    }
}

/// The frames of a case written with their data, which the transaction borrows.
struct Built {
    datas: Vec<Vec<u8>>,
}

fn frame_parts(c: &Value) -> Built {
    Built {
        datas: c["frames"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| unhex(s(&f[6])))
            .collect(),
    }
}

fn tx_of_case<'a>(c: &Value, b: &'a Built) -> FrameTx<'a> {
    let nonce = c.get("nonce").and_then(Value::as_u64).unwrap_or_default();
    let mut tx = FrameTx::new(U256::ZERO, nonce, [0u8; 20]);
    if c.get("chainId").is_some() {
        tx.chain_id = u256(&c["chainId"]);
        tx.nonce = n(&c["nonce"]);
        tx.sender = unhex(s(&c["sender"])).try_into().unwrap();
    } else {
        tx.sender = addr_n(n(&c["sender"]));
    }
    let frames = c["frames"].as_array().unwrap();
    for (i, f) in frames.iter().enumerate() {
        let target = if s(&f[2]).is_empty() {
            None
        } else {
            Some(unhex(s(&f[2])).try_into().unwrap())
        };
        tx.frames[i] = Frame {
            mode: mode_of(n(&f[0])),
            flags: n(&f[1]) as u8,
            target,
            exec_limit: n(&f[3]),
            state_limit: n(&f[4]),
            value: u256(&f[5]),
            data: &b.datas[i],
        };
    }
    tx.n_frames = frames.len();
    tx.max_fee = u256(&c["maxFee"]);
    tx.max_priority_fee_per_gas = u256(&c["prio"]);
    tx
}

fn err_name(c: &Value, i: usize) -> String {
    s(&c[i]).to_string()
}

#[test]
fn fee_cases() {
    let doc = doc();
    for c in doc["fees"].as_array().unwrap() {
        let name = s(&c["name"]);
        let b = frame_parts(c);
        let tx = tx_of_case(c, &b);
        let a = anchors(&tx, &rules()).unwrap();
        let want = c["anchors"].as_array().unwrap();
        assert_eq!(
            (
                a.intrinsic,
                a.calldata_floor,
                a.standard_gas_limit,
                a.max_gas
            ),
            (n(&want[0]), n(&want[1]), n(&want[2]), n(&want[3])),
            "{name}: anchors"
        );
        let base = u256(&c["base"]);
        let wf = c["fees"].as_array().unwrap();
        let f = match fees(&tx, &a, &base) {
            Err(e) => {
                assert_eq!(s(&wf[0]), "err", "{name}: {e:?}");
                assert_eq!(err_name(&c["fees"], 1), format!("{e:?}"), "{name}");
                continue;
            }
            Ok(f) => f,
        };
        assert_eq!(s(&wf[0]), "ok", "{name}");
        assert_eq!(f.required_max_fee, u256(&wf[1]), "{name}: required");
        assert_eq!(f.max_priority_fee, u256(&wf[2]), "{name}: priority");
        assert_eq!(f.max_cost, u256(&wf[3]), "{name}: max cost");
        assert_eq!(f.gas_price, u256(&wf[4]), "{name}: gas price");
        let used: Vec<FrameUsed> = c["used"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| FrameUsed {
                status: Status::Success,
                gas_used: n(g),
            })
            .collect();
        let ws = c["settle"].as_array().unwrap();
        match settle(&tx, &a, &f, &used, n(&c["refund"]), &base) {
            Err(e) => {
                assert_eq!(s(&ws[0]), "err", "{name}: {e:?}");
                assert_eq!(err_name(&c["settle"], 1), format!("{e:?}"), "{name}");
            }
            Ok(st) => {
                assert_eq!(s(&ws[0]), "ok", "{name}");
                assert_eq!(
                    (
                        st.tx_unused_gas,
                        st.gas_used_before_refund,
                        st.applied_refund,
                        st.gas_used
                    ),
                    (n(&ws[1]), n(&ws[2]), n(&ws[3]), n(&ws[4])),
                    "{name}: settlement gas"
                );
                assert_eq!(st.base_fee_paid, u256(&ws[5]), "{name}: base fee paid");
                assert_eq!(
                    st.priority_fee_paid,
                    u256(&ws[6]),
                    "{name}: priority fee paid"
                );
                assert_eq!(st.payer_refund, u256(&ws[7]), "{name}: refund");
            }
        }
    }
}

#[test]
fn preimage_cases() {
    let doc = doc();
    for c in doc["preimage"].as_array().unwrap() {
        let name = s(&c["name"]);
        let b = frame_parts(c);
        let mut tx = tx_of_case(c, &b);
        let blob = unhex(s(&c["blob"]));
        tx.blob_raw = &blob;
        let parts = preimage::build(&tx, true).unwrap();
        let mut bytes = Vec::new();
        for p in &parts.pieces[..parts.count] {
            bytes.extend_from_slice(&p.head.b[..p.head.n]);
            bytes.extend_from_slice(p.data);
        }
        assert_eq!(hex(&bytes), s(&c["preimage"]), "{name}");
    }
}

/// The test keccak and the test ML-DSA check of the verifier cases (`Vectors.lean` defines them the same way).
struct Test;

impl Crypto for Test {
    fn keccak(&self, d: &[u8]) -> Word {
        let mut w = [0u8; 32];
        let k = d.len().min(32);
        w[..k].copy_from_slice(&d[..k]);
        w
    }

    fn verify(&self, precompile: u8, _pk: &[u8], sig: &[u8], msg: &Word) -> bool {
        let level = if precompile == 0x14 { 1 } else { 0 };
        (sig.first().copied().unwrap_or(0) as u32 + msg[0] as u32 + level).is_multiple_of(2)
    }
}

fn pat(len: usize, seed: usize) -> Vec<u8> {
    (0..len).map(|j| ((7 * j + seed) % 256) as u8).collect()
}

#[test]
fn verifier_cases() {
    let doc = doc();
    for c in doc["verifier"].as_array().unwrap() {
        let name = s(&c["name"]);
        let v = Scheme {
            precompile: n(&c["precompile"]) as u8,
            key_len: n(&c["keyLen"]) as usize,
            sig_len: n(&c["sigLen"]) as usize,
        };
        let (ga, g) = (n(&c["ga"]), n(&c["g"]));
        let want_verify = c["verify"].as_bool().unwrap();
        if let Some(input) = c.get("input") {
            let input = unhex(s(input));
            assert_eq!(
                verifier::verify_claim(&Test, v, &input, ga, g),
                want_verify,
                "{name}"
            );
            continue;
        }
        let key = word(s(&c["key"]));
        let msg = word(s(&c["msg"]));
        let proof = pat(n(&c["len"]) as usize, n(&c["seed"]) as usize);
        assert_eq!(
            verifier::check(&Test, v, &key, &msg, &proof, ga, g),
            c["check"].as_bool().unwrap(),
            "{name}: check"
        );
        let mut input = key.to_vec();
        input.extend_from_slice(&msg);
        input.extend_from_slice(&proof);
        assert_eq!(
            verifier::verify_claim(&Test, v, &input, ga, g),
            want_verify,
            "{name}: verify_claim"
        );
    }
}
