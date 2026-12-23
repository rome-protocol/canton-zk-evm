// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Replays vectors/frames.json and vectors/claims65.json (written by the vector tool from its own
//! construction) through the crate. The node's and the guest's adapters replay the same files.
mod common;
use common::*;
use ostia_frames::*;
use serde_json::Value;

fn frames() -> Value {
    serde_json::from_str(include_str!("../vectors/frames.json")).unwrap()
}

fn claims() -> Value {
    serde_json::from_str(include_str!("../vectors/claims65.json")).unwrap()
}

fn claims87() -> Value {
    serde_json::from_str(include_str!("../vectors/claims87.json")).unwrap()
}

fn claims_slh128s() -> Value {
    serde_json::from_str(include_str!("../vectors/claims-slh128s.json")).unwrap()
}

fn bytes(v: &Value) -> Vec<u8> {
    unhex(v.as_str().unwrap())
}

fn u256(v: &Value) -> U256 {
    U256::from_be_bytes(&word(v.as_str().unwrap()))
}

fn rules_of(doc: &Value) -> Rules {
    let s = &doc["settings"];
    Rules {
        entry: RuleEntry {
            rev: 1,
            time: s["time"].as_u64().unwrap(),
            gas: [
                Some(s["mldsa65Gas"].as_u64().unwrap()),
                Some(s["mldsa87Gas"].as_u64().unwrap()),
                None,
            ],
        },
        mldsa: ostia_mldsa::Settings {
            time: s["time"].as_u64().unwrap(),
            base44: s["base44"].as_u64().unwrap(),
            base65: s["base65"].as_u64().unwrap(),
            per_word: s["perWord"].as_u64().unwrap(),
            l87: Some(ostia_mldsa::Level87 {
                time87: s["time87"].as_u64().unwrap(),
                base87: s["base87"].as_u64().unwrap(),
            }),
        },
        slhdsa: None,
    }
}

/// The rules `claims-slh128s.json` was made for: rule set 2 holding all three rows, with the ML-DSA prices, the SLH-DSA figures and the verifiers' gas of its head.
fn slh_rules_of(doc: &Value) -> Rules {
    let s = &doc["settings"];
    let slh = |k: &str| s["ostiaSlhDsa"][k].as_u64().unwrap();
    let gas = |k: &str| Some(s["verifiers"][k].as_u64().unwrap());
    Rules {
        entry: RuleEntry {
            rev: 2,
            time: slh("time"),
            gas: [gas("0x7713"), gas("0x7714"), gas("0x7715")],
        },
        slhdsa: Some(ostia_slhdsa::Settings {
            time: slh("time"),
            base128s: slh("base128s"),
            base192s: slh("base192s"),
            base256s: slh("base256s"),
            per_word: slh("perWord"),
        }),
        ..rules_of(&serde_json::json!({ "settings": s["mldsa"] }))
    }
}

fn name(c: &Value) -> String {
    c["name"].as_str().unwrap().to_string()
}

fn anchors_json(a: &Anchors) -> (u64, u64, u64, u64) {
    (
        a.intrinsic,
        a.calldata_floor,
        a.standard_gas_limit,
        a.max_gas,
    )
}

fn want_anchors(v: &Value) -> (u64, u64, u64, u64) {
    let g = |k: &str| {
        v[k].as_str()
            .map(|s| s.parse::<u64>().unwrap())
            .or(v[k].as_u64())
            .unwrap()
    };
    (g("intrinsic"), g("floor"), g("standard"), g("maxGas"))
}

#[test]
fn hash_cases() {
    let doc = frames();
    for c in doc["hash"].as_array().unwrap() {
        let raw = bytes(&c["tx"]);
        let tx = decode(&raw).unwrap();
        assert_eq!(encoded(&tx), raw, "{}", name(c));
        let sig = sig_hash(&tx, keccak).unwrap();
        assert_eq!(sig, word(c["sigHash"].as_str().unwrap()), "{}", name(c));
        assert_eq!(
            tx_hash(&tx, keccak).unwrap(),
            word(c["txHash"].as_str().unwrap()),
            "{}",
            name(c)
        );
        let digests: Vec<Word> = c["proofDigests"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| word(d.as_str().unwrap()))
            .collect();
        assert_eq!(
            tx_hash_from_digests(&sig, &digests, keccak),
            word(c["txHash"].as_str().unwrap()),
            "{}",
            name(c)
        );
    }
}

#[test]
fn decode_cases() {
    let doc = frames();
    let mut n = 0;
    for c in doc["decode"].as_array().unwrap() {
        let raw = bytes(&c["tx"]);
        let got = decode(&raw).err().map(|e| format!("{e:?}"));
        assert_eq!(got.as_deref(), c["error"].as_str(), "{}", name(c));
        n += 1;
    }
    assert!(n >= 40);
}

#[test]
fn static_cases() {
    let doc = frames();
    let r = rules_of(&doc);
    for c in doc["static"].as_array().unwrap() {
        let raw = bytes(&c["tx"]);
        let tx = decode(&raw).unwrap_or_else(|e| panic!("{}: {e:?}", name(c)));
        let got = static_checks(&tx, &r);
        match c["expect"]["error"].as_str() {
            Some(e) => assert_eq!(format!("{:?}", got.err().unwrap()), e, "{}", name(c)),
            None => assert_eq!(
                anchors_json(&got.unwrap_or_else(|e| panic!("{}: {e:?}", name(c)))),
                want_anchors(&c["expect"]["anchors"]),
                "{}",
                name(c)
            ),
        }
    }
}

#[test]
fn fee_cases() {
    let doc = frames();
    let r = rules_of(&doc);
    for c in doc["fees"].as_array().unwrap() {
        let raw = bytes(&c["tx"]);
        let tx = decode(&raw).unwrap();
        let a = static_checks(&tx, &r).unwrap();
        let got = fees(&tx, &a, &u256(&c["baseFee"]));
        let e = &c["expect"];
        match e["error"].as_str() {
            Some(err) => assert_eq!(format!("{:?}", got.err().unwrap()), err, "{}", name(c)),
            None => {
                let f = got.unwrap();
                assert_eq!(
                    f.required_max_fee,
                    u256(&e["requiredMaxFee"]),
                    "{}",
                    name(c)
                );
                assert_eq!(
                    f.max_priority_fee,
                    u256(&e["maxPriorityFee"]),
                    "{}",
                    name(c)
                );
                assert_eq!(f.max_cost, u256(&e["maxCost"]), "{}", name(c));
                assert_eq!(f.gas_price, u256(&e["gasPrice"]), "{}", name(c));
            }
        }
    }
}

#[test]
fn settle_cases() {
    let doc = frames();
    let r = rules_of(&doc);
    for c in doc["settle"].as_array().unwrap() {
        let raw = bytes(&c["tx"]);
        let tx = decode(&raw).unwrap();
        let a = static_checks(&tx, &r).unwrap();
        let base = u256(&c["baseFee"]);
        let f = fees(&tx, &a, &base).unwrap();
        let used: Vec<FrameUsed> = c["used"]
            .as_array()
            .unwrap()
            .iter()
            .map(|u| FrameUsed {
                status: Status::Success,
                gas_used: u.as_u64().unwrap(),
            })
            .collect();
        let s = settle(
            &tx,
            &a,
            &f,
            &used,
            c["refundCounter"].as_u64().unwrap(),
            &base,
        )
        .unwrap();
        let e = &c["expect"];
        let n = |k: &str| e[k].as_u64().unwrap();
        assert_eq!(s.tx_unused_gas, n("txUnusedGas"), "{}", name(c));
        assert_eq!(
            s.gas_used_before_refund,
            n("gasUsedBeforeRefund"),
            "{}",
            name(c)
        );
        assert_eq!(s.applied_refund, n("appliedRefund"), "{}", name(c));
        assert_eq!(s.gas_used, n("gasUsed"), "{}", name(c));
        assert_eq!(s.base_fee_paid, u256(&e["baseFeePaid"]), "{}", name(c));
        assert_eq!(
            s.priority_fee_paid,
            u256(&e["priorityFeePaid"]),
            "{}",
            name(c)
        );
        assert_eq!(s.payer_refund, u256(&e["payerRefund"]), "{}", name(c));
    }
}

#[test]
fn approve_rows() {
    let doc = frames();
    let rows = doc["approve"].as_array().unwrap();
    assert_eq!(rows.len(), 1920);
    for row in rows {
        let row = row.as_str().unwrap();
        let (lhs, rhs) = row.split_once(" => ").unwrap();
        let f: Vec<u64> = lhs.split(',').map(|x| x.parse().unwrap()).collect();
        let (sa, payer, scope, flags, rs, addr_ok, bal, dead) = (
            f[0] == 1,
            f[1] == 1,
            f[2],
            f[3] as u8,
            f[4] == 1,
            f[5] == 1,
            f[6],
            f[7] == 1,
        );
        let resolved = if rs { SENDER } else { APP };
        let cur = Approval {
            sender_approved: sa,
            payer: payer.then_some([0x44; 20]),
        };
        let i = ApproveInput {
            scope: U256::from_u64(scope),
            address: if addr_ok { resolved } else { [0x55; 20] },
            frame_flags: flags,
            resolved_target: resolved,
            sender: SENDER,
            payer_balance: U256::from_u64(bal),
            sender_dead: dead,
            max_cost: U256::from_u64(100),
        };
        let got = match approve(&cur, &i) {
            ApproveOutcome::Revert => "revert".to_string(),
            ApproveOutcome::Grant {
                next,
                extra_gas,
                increment_sender_nonce,
                collect_max_cost,
            } => format!(
                "grant:{},{},{},{},{}",
                next.sender_approved as u8,
                next.payer.is_some() as u8,
                extra_gas,
                increment_sender_nonce as u8,
                collect_max_cost as u8
            ),
        };
        assert_eq!(got, rhs, "{row}");
        // A granted payer is the resolved target.
        if let ApproveOutcome::Grant { next, .. } = approve(&cur, &i) {
            if next.payer != cur.payer {
                assert_eq!(next.payer, Some(resolved));
            }
        }
    }
}

#[test]
#[allow(clippy::needless_range_loop)]
fn frame_loop_cases() {
    let doc = frames();
    for c in doc["frameLoop"].as_array().unwrap() {
        let spec: Vec<(u64, u64)> = c["frames"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| (f[0].as_u64().unwrap(), f[1].as_u64().unwrap()))
            .collect();
        let results: Vec<(bool, u64)> = c["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| (r[0].as_bool().unwrap(), r[1].as_u64().unwrap()))
            .collect();
        let approves: Vec<usize> = c["approves"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_u64().unwrap() as usize)
            .collect();
        let mut frames_v: Vec<Frame<'_>> = vec![];
        let proof = proof_data(0);
        for (mode, flags) in &spec {
            let mode = [Mode::Default, Mode::Verify, Mode::Sender, Mode::Proof][*mode as usize];
            let mut f = frame(
                mode,
                *flags as u8,
                if mode == Mode::Verify {
                    None
                } else {
                    Some(APP)
                },
                1000,
                &[],
            );
            if mode == Mode::Proof {
                f.data = &proof;
            }
            frames_v.push(f);
        }
        let tx = tx_of(&frames_v);
        let mut lp = FrameLoop::new();
        let (mut begins, mut ends) = (vec![], vec![]);
        let mut error: Option<String> = None;
        for i in 0..spec.len() {
            match lp.begin_frame(&tx, i) {
                Err(e) => {
                    error = Some(format!("{e:?}"));
                    break;
                }
                Ok(Begin::Skip) => {
                    begins.push("skip".to_string());
                    ends.push("-".to_string());
                    continue;
                }
                Ok(Begin::Run { open_batch }) => {
                    begins.push(if open_batch { "run_open" } else { "run" }.to_string())
                }
            }
            if approves.contains(&i) {
                lp.set_approval(Approval {
                    sender_approved: true,
                    payer: Some(SENDER),
                });
            }
            let (ok, g) = results[i];
            match lp.end_frame(
                &tx,
                i,
                if ok {
                    FrameResult::Success
                } else {
                    FrameResult::Failure
                },
                g,
            ) {
                Err(e) => {
                    error = Some(format!("{e:?}"));
                    break;
                }
                Ok(End::Continue) => ends.push("continue".to_string()),
                Ok(End::Unroll { first_frame }) => ends.push(format!("unroll:{first_frame}")),
            }
        }
        let e = &c["expect"];
        match e["error"].as_str() {
            Some(want) => assert_eq!(error.as_deref(), Some(want), "{}", name(c)),
            None => {
                assert_eq!(error, None, "{}", name(c));
                let list = |k: &str| -> Vec<String> {
                    e[k].as_array()
                        .unwrap()
                        .iter()
                        .map(|x| x.as_str().unwrap().to_string())
                        .collect()
                };
                assert_eq!(begins, list("begins"), "{}", name(c));
                assert_eq!(ends, list("ends"), "{}", name(c));
                let st: Vec<String> = (0..spec.len())
                    .map(|i| (lp.status(i).unwrap() as u8).to_string())
                    .collect();
                assert_eq!(st, list("statuses"), "{}", name(c));
                let used: Vec<String> = (0..spec.len())
                    .map(|i| {
                        if spec[i].0 == 3 {
                            "WHOLE".to_string()
                        } else {
                            lp.gas_used(i).unwrap().to_string()
                        }
                    })
                    .collect();
                // The tool writes the reported gas for a frame that ran and 0 for a skipped one.
                let want_used = list("used");
                for i in 0..spec.len() {
                    if want_used[i] != "WHOLE" {
                        assert_eq!(used[i], want_used[i], "{} frame {i}", name(c));
                    } else {
                        assert_eq!(
                            lp.gas_used(i),
                            Some(1000),
                            "{}: a proof frame's whole limit",
                            name(c)
                        );
                    }
                }
                match e["finish"].as_str().unwrap() {
                    "ok" => assert_eq!(lp.finish(), Ok(SENDER), "{}", name(c)),
                    other => assert_eq!(
                        format!("{:?}", lp.finish().err().unwrap()),
                        other,
                        "{}",
                        name(c)
                    ),
                }
            }
        }
    }
}

#[test]
fn claim_cases() {
    let doc = claims();
    let r = rules_of(&doc);
    let cases = doc["claims"].as_array().unwrap();
    assert!(cases.len() >= 15);
    for c in cases {
        let raw = bytes(&c["tx"]);
        let tx = decode(&raw).unwrap();
        let sig = sig_hash(&tx, keccak).unwrap();
        assert_eq!(sig, word(c["sigHash"].as_str().unwrap()), "{}", name(c));
        let want = match c["expect"].as_str().unwrap() {
            "Holds" => ProofEval::Holds,
            "Fails" => ProofEval::Fails,
            _ => ProofEval::ContractVerifier,
        };
        assert_eq!(
            eval_proof_frame(&r, &tx, 0, &sig, keccak),
            want,
            "{}",
            name(c)
        );
    }
}

#[test]
fn claim87_cases() {
    let doc = claims87();
    let r = rules_of(&doc);
    let cases = doc["claims"].as_array().unwrap();
    assert!(cases.len() >= 15);
    let mut held = 0;
    for c in cases {
        let raw = bytes(&c["tx"]);
        let tx = decode(&raw).unwrap();
        let sig = sig_hash(&tx, keccak).unwrap();
        assert_eq!(sig, word(c["sigHash"].as_str().unwrap()), "{}", name(c));
        let want = match c["expect"].as_str().unwrap() {
            "Holds" => ProofEval::Holds,
            "Fails" => ProofEval::Fails,
            _ => ProofEval::ContractVerifier,
        };
        assert_eq!(
            eval_proof_frame(&r, &tx, 0, &sig, keccak),
            want,
            "{}",
            name(c)
        );
        held += usize::from(want == ProofEval::Holds);
    }
    assert!(held >= 3);
}

#[test]
fn claim_slh128s_cases() {
    let doc = claims_slh128s();
    let r = slh_rules_of(&doc);
    // The key's seed is 48 bytes: SK.seed, SK.prf and PK.seed of 16 bytes each.
    assert_eq!(bytes(&doc["seed"]).len(), 48);
    let g = r.entry.gas[2].unwrap();
    assert!(g >= min_verifier_gas(&VERIFIERS[2], &r.mldsa, r.slhdsa.as_ref()));
    let cases = doc["claims"].as_array().unwrap();
    assert!(cases.len() >= 15);
    let mut held = 0;
    for c in cases {
        let raw = bytes(&c["tx"]);
        let tx = decode(&raw).unwrap();
        let sig = sig_hash(&tx, keccak).unwrap();
        assert_eq!(sig, word(c["sigHash"].as_str().unwrap()), "{}", name(c));
        let want = match c["expect"].as_str().unwrap() {
            "Holds" => ProofEval::Holds,
            "Fails" => ProofEval::Fails,
            _ => ProofEval::ContractVerifier,
        };
        assert_eq!(
            eval_proof_frame(&r, &tx, 0, &sig, keccak),
            want,
            "{}",
            name(c)
        );
        if tx.resolved_target(0) == VERIFIERS[2].address {
            // Under a rule set that does not hold `0x7715` the same frame is the adapter's: a contract verifier.
            let mut without = r;
            without.entry.gas[2] = None;
            assert_eq!(
                eval_proof_frame(&without, &tx, 0, &sig, keccak),
                ProofEval::ContractVerifier,
                "{}",
                name(c)
            );
        }
        if want == ProofEval::Holds {
            // `verify_claim` is the same check on `key || msg || proof`, with the frame's gas after the entry access.
            let (key, msg, proof) = resolve_claim(&tx.frames()[0], &sig);
            let input = [key.as_slice(), msg.as_slice(), proof].concat();
            let to = VERIFIERS[2].address;
            assert!(verify_claim(&r, &to, &input, g, keccak), "{}", name(c));
            assert!(!verify_claim(&r, &to, &input, g - 1, keccak), "{}", name(c));
        }
        held += usize::from(want == ProofEval::Holds);
    }
    assert!(held >= 3);
}

/// Each row of the verifier table by what it does: its sizes, its gas and floor, the one address its scheme's claim holds at, and the one precompile with the same check.
#[test]
fn each_verifier_address_has_its_scheme_sizes_gas_and_precompile() {
    let r = slh_rules_of(&claims_slh128s());
    let slh = r.slhdsa.unwrap();
    // Address, a valid claim of its scheme, key and signature lengths, configured gas, floor, precompile.
    #[rustfmt::skip]
    let want = [
        (0x7713u16, claims(), "c16-65-valid", 1_952usize, 3_309usize, 37_800u64, 37_782u64, 0x13u8),
        (0x7714, claims87(), "c16-87-valid", 2_592, 4_627, 57_300, 57_265, 0x14),
        (0x7715, claims_slh128s(), "c16-128s-valid", 32, 7_856, 31_200, 31_179, 0x15),
    ];
    let address = |low: u16| {
        let mut a: Address = [0; 20];
        a[18..].copy_from_slice(&low.to_be_bytes());
        a
    };
    assert_eq!(VERIFIERS.len(), want.len());
    for (row, (low, doc, valid, key_len, sig_len, gas, floor, precompile)) in
        VERIFIERS.into_iter().zip(&want)
    {
        assert_eq!(row.address, address(*low), "{low:#x}");
        assert_eq!(
            (row.scheme.key_len, row.scheme.sig_len),
            (*key_len, *sig_len),
            "{low:#x}"
        );
        assert_eq!(
            protocol_verifier(&r, &row.address),
            Some((row, *gas)),
            "{low:#x}"
        );
        assert_eq!(
            min_verifier_gas(&row, &r.mldsa, r.slhdsa.as_ref()),
            *floor,
            "{low:#x}"
        );

        let case = doc["claims"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == *valid)
            .unwrap();
        let raw = bytes(&case["tx"]);
        let tx = decode(&raw).unwrap();
        let sig = sig_hash(&tx, keccak).unwrap();
        let (key, msg, proof) = resolve_claim(&tx.frames()[0], &sig);
        let input = [key.as_slice(), msg.as_slice(), proof].concat();
        for (other, ..) in &want {
            assert_eq!(
                verify_claim(&r, &address(*other), &input, *gas, keccak),
                other == low,
                "{valid} at {other:#x}"
            );
        }

        // The precompile's input is the public key, the signature and the message: the proof, then the message.
        let run_input = [proof, msg.as_slice()].concat();
        for p in 0x12..=0x17u8 {
            let out = if p <= 0x14 {
                ostia_mldsa::run(p, &r.mldsa, &run_input, u64::MAX).map(|(_, out)| out[31]) == Ok(1)
            } else {
                ostia_slhdsa::run(p, &slh, &run_input, u64::MAX).map(|(_, out)| out[31]) == Ok(1)
            };
            assert_eq!(out, p == *precompile, "{valid} at precompile {p:#x}");
        }
    }
}

#[test]
fn receipt_cases() {
    let doc = frames();
    for c in doc["receipts"].as_array().unwrap() {
        let payer: Address = bytes(&c["payer"]).try_into().unwrap();
        let logs: Vec<Vec<u8>> = c["frames"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| bytes(&f[2]))
            .collect();
        let fr: Vec<FrameReceipt<'_>> = c["frames"]
            .as_array()
            .unwrap()
            .iter()
            .zip(&logs)
            .map(|(f, l)| FrameReceipt {
                status: [Status::Failure, Status::Success, Status::Skipped]
                    [f[0].as_u64().unwrap() as usize],
                gas_used_execution: f[1].as_u64().unwrap(),
                gas_used_state: 0,
                logs_rlp: l,
            })
            .collect();
        let cum: u64 = c["cumulativeGasUsed"]
            .as_str()
            .map(|s| s.parse().unwrap())
            .or(c["cumulativeGasUsed"].as_u64())
            .unwrap();
        let mut out = vec![0u8; receipt_len(cum, &payer, &fr)];
        let n = encode_receipt(cum, &payer, &fr, &mut out).unwrap();
        assert_eq!(&out[..n], bytes(&c["expect"]).as_slice(), "{}", name(c));
    }
}

#[test]
fn activation_cases() {
    let doc = frames();
    let m = mldsa();
    for c in doc["activation"].as_array().unwrap() {
        let list: Vec<(u32, u64)> = c["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| (e[0].as_u64().unwrap() as u32, e[1].as_u64().unwrap()))
            .collect();
        let mut s = Settings {
            len: list.len(),
            entries: [entry(); 4],
        };
        for (i, (rev, time)) in list.iter().enumerate() {
            s.entries[i] = RuleEntry {
                rev: *rev,
                time: *time,
                ..entry()
            };
        }
        for at in c["at"].as_array().unwrap() {
            let t = at[0].as_u64().unwrap();
            let want = at[1].as_u64().map(|v| v as u32);
            assert_eq!(
                rules_at(Some(&s), Some(&m), None, t).map(|r| r.entry.rev),
                want,
                "{} at {t}",
                name(c)
            );
        }
    }
}

#[test]
fn opcode_values() {
    let doc = frames();
    let ops = &doc["opcodes"];
    let raw = bytes(&ops["tx"]);
    let tx = decode(&raw).unwrap();
    let sig = sig_hash(&tx, keccak).unwrap();
    for row in ops["txparam"].as_array().unwrap() {
        let (cur, p) = (row[0].as_u64().unwrap() as usize, row[1].as_u64().unwrap());
        let got = txparam(&tx, cur, &sig, &U256::from_u64(p)).ok();
        let want = (!row[2].is_null()).then(|| u256(&row[2]));
        assert_eq!(got, want, "txparam cur {cur} param {p}");
    }
    // Three frames done (each succeeded having used 10 x (i + 1)); the current frame is 3.
    let mut lp = FrameLoop::new();
    for i in 0..3 {
        lp.begin_frame(&tx, i).unwrap();
        if i == 1 {
            lp.set_approval(Approval {
                sender_approved: true,
                payer: Some(SENDER),
            });
        }
        lp.end_frame(&tx, i, FrameResult::Success, 10 * (i as u64 + 1))
            .unwrap();
    }
    for row in ops["frameparamAfterThreeFrames"].as_array().unwrap() {
        let (idx, p) = (row[0].as_u64().unwrap(), row[1].as_u64().unwrap());
        let got = frameparam(&tx, &lp, 3, &U256::from_u64(idx), &U256::from_u64(p)).ok();
        let want = (!row[2].is_null()).then(|| u256(&row[2]));
        assert_eq!(got, want, "frameparam index {idx} param {p}");
    }
    for row in ops["framedata"].as_array().unwrap() {
        let (cur, idx) = (row[0].as_u64().unwrap() as usize, row[1].as_u64().unwrap());
        let got = framedata(&tx, cur, &U256::from_u64(idx))
            .ok()
            .map(|d| d.to_vec());
        let want = (!row[2].is_null()).then(|| bytes(&row[2]));
        assert_eq!(got, want, "framedata cur {cur} index {idx}");
    }
}
