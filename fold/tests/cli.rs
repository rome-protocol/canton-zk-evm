// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The `zk-fold` command (`SPEC.md` section 11): the program as built, which hashes with BLAKE3,
//! and the same commands given another family through the seam.

mod common;

use std::process::Command;

use common::*;
use zk_fold::cli::run;
use zk_fold::family::FIXED;
use zk_fold::*;

fn program(args: &[&str], stdin: &str) -> (bool, String, String) {
    use std::io::Write;
    let mut child = Command::new(env!("CARGO_BIN_EXE_zk-fold"))
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // A command that answers without reading its input may close it first.
    let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
    let out = child.wait_with_output().unwrap();
    (
        out.status.success(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

fn with(family: &dyn Family, args: &[&str], stdin: &str) -> Result<String, String> {
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    run(family, &args, &mut stdin.as_bytes())
}

fn hashes_text(hs: &[[u8; 32]]) -> String {
    hs.iter().map(|h| format!("{}\n", hex(h))).collect()
}

#[test]
fn the_program_hashes_with_blake3_and_gives_the_reference_s_values() {
    let hs = window(3);
    let text = hashes_text(&hs);
    let (ok, out, _) = program(&["family"], "");
    assert!(ok);
    assert_eq!(out, "blake3\n");
    let vk = hex(&key_bytes(&PVK));
    let root = hex(&key_bytes(&ROOT));
    let (ok, out, err) = program(&["outputs", vk.as_str(), root.as_str()], &text);
    assert!(ok, "{err}");
    let got: Vec<u64> = out.split_whitespace().map(|x| x.parse().unwrap()).collect();
    assert_eq!(got, window_outputs(FIXED, &hs, &PVK, &ROOT).unwrap());
    let (ok, out, err) = program(&["free-inputs", "balanced"], &text);
    assert!(ok, "{err}");
    let acc = prefixes(FIXED, &hs);
    let csv = |w: &Words| w.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
    assert_eq!(
        out,
        format!(
            "1 leaf:1 leaf:2 {} {}\n2 fold:1 leaf:3 0,0,0,0 {}\n",
            csv(&acc[0]),
            csv(&acc[1]),
            csv(&acc[2])
        )
    );
}

#[test]
fn the_commands_that_do_not_hash_answer() {
    let h = leaf(1);
    let h_hex = hex(&h);
    let (ok, out, _) = program(&["slots", h_hex.as_str()], "");
    assert!(ok);
    let slots: Vec<u64> = out.split_whitespace().map(|x| x.parse().unwrap()).collect();
    assert_eq!(slots, leaf_slots(&h));
    let root = format!("0x{}", hex(&key_bytes(&ROOT)));
    let (ok, out, _) = program(&["key", root.as_str()], "");
    assert!(ok);
    assert_eq!(
        out,
        format!("{} {} {} {}\n", ROOT[0], ROOT[1], ROOT[2], ROOT[3])
    );
    let (ok, out, _) = program(&["plan", "balanced", "5"], "");
    assert!(ok);
    assert_eq!(
        out,
        "1 leaf:1 leaf:2 1 2\n2 leaf:3 leaf:4 3 4\n3 fold:1 fold:2 1 4\n4 fold:3 leaf:5 1 5\n"
    );
}

#[test]
fn bad_input_is_refused() {
    for args in [
        vec![],
        vec!["plan", "tree", "4"],
        vec!["plan", "chain", "x"],
        vec!["slots"],
        vec!["nothing"],
    ] {
        let (ok, _, err) = program(&args, "");
        assert!(!ok, "{args:?}");
        assert!(err.starts_with("usage:"), "{args:?}: {err}");
    }
    let (ok, _, err) = program(&["plan", "chain", "1"], "");
    assert!(!ok);
    assert_eq!(err.trim(), "a window holds at least two blocks");
    let (ok, _, err) = program(&["slots", "12"], "");
    assert!(!ok);
    assert!(err.starts_with("not 32 bytes of hex"), "{err}");
    let p = format!("{:016x}{}", P, "0".repeat(48));
    let (ok, _, err) = program(&["key", p.as_str()], "");
    assert!(!ok);
    assert!(err.starts_with("a word of the key is not below p"), "{err}");
}

#[test]
fn given_a_family_the_commands_give_the_reference_s_values() {
    for family in [&StandIn as &dyn Family, FIXED] {
        let hs = window(5);
        let text = hashes_text(&hs);
        assert_eq!(
            with(family, &["family"], ""),
            Ok(format!("{}\n", family.name()))
        );
        let vk = hex(&key_bytes(&PVK));
        let root = hex(&key_bytes(&ROOT));
        let out = with(family, &["outputs", vk.as_str(), root.as_str()], &text).unwrap();
        let got: Vec<u64> = out.split_whitespace().map(|x| x.parse().unwrap()).collect();
        assert_eq!(got, window_outputs(family, &hs, &PVK, &ROOT).unwrap());
        let acc = prefixes(family, &hs);
        let out = with(family, &["free-inputs", "chain"], &text).unwrap();
        let rows: Vec<&str> = out.lines().collect();
        assert_eq!(rows.len(), 4);
        let csv = |w: &Words| w.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
        assert_eq!(
            rows[0],
            format!("1 leaf:1 leaf:2 {} {}", csv(&acc[0]), csv(&acc[1]))
        );
        assert_eq!(rows[3], format!("4 fold:3 leaf:5 0,0,0,0 {}", csv(&acc[4])));
        assert_eq!(
            with(
                family,
                &["outputs", vk.as_str(), root.as_str()],
                &hashes_text(&hs[..1])
            ),
            Err("a window holds at least two blocks".into())
        );
    }
}
