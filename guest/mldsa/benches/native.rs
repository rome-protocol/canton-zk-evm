// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Native time of `run` on valid inputs at 0 B, 32 B, 1 KB and 100 KB of message, the three levels.
//! `cargo bench --bench native` (no harness; prints one line per case: mean and best time per call).
use ostia_mldsa::{run, Level87, Settings, ADDR_MLDSA44, ADDR_MLDSA65, ADDR_MLDSA87};
use serde_json::Value;
use std::hint::black_box;
use std::time::{Duration, Instant};

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

fn main() {
    let doc: Value = serde_json::from_str(include_str!("../vectors/mldsa.json")).unwrap();
    let st = &doc["settings"];
    let s = Settings {
        time: 0,
        base44: st["base44"].as_u64().unwrap(),
        base65: st["base65"].as_u64().unwrap(),
        per_word: st["perWord"].as_u64().unwrap(),
        l87: Some(Level87 {
            time87: 0,
            base87: st["base87"].as_u64().unwrap(),
        }),
    };
    println!(
        "{:<10} {:>12} {:>14} {:>14} {:>8}",
        "level", "message", "mean", "best", "calls"
    );
    for (addr, name, fixed) in [
        (ADDR_MLDSA44, "ML-DSA-44", 3732usize),
        (ADDR_MLDSA65, "ML-DSA-65", 5261),
        (ADDR_MLDSA87, "ML-DSA-87", 7219),
    ] {
        for message in [0usize, 32, 1024, 102_400] {
            let want = format!("0x{addr:02x}");
            let v = doc["vectors"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| {
                    v["addr"] == want
                        && v["output"].as_str().unwrap().ends_with('1')
                        && v["input"].as_str().unwrap().len() == 2 * (fixed + message)
                })
                .expect("a valid vector of this size in the file");
            let input = unhex(v["input"].as_str().unwrap());
            assert_eq!(run(addr, &s, &input, u64::MAX).unwrap().1[31], 1);
            // warm up, then call for at least one second and at least 20 times
            for _ in 0..3 {
                black_box(run(addr, &s, black_box(&input), u64::MAX).unwrap());
            }
            let (mut calls, mut best, start) = (0u32, Duration::MAX, Instant::now());
            while calls < 20 || start.elapsed() < Duration::from_secs(1) {
                let t = Instant::now();
                black_box(run(addr, &s, black_box(&input), u64::MAX).unwrap());
                best = best.min(t.elapsed());
                calls += 1;
            }
            let mean = start.elapsed() / calls;
            println!(
                "{name:<10} {:>10} B {:>11.3} ms {:>11.3} ms {calls:>8}",
                message,
                mean.as_secs_f64() * 1e3,
                best.as_secs_f64() * 1e3
            );
        }
    }
}
