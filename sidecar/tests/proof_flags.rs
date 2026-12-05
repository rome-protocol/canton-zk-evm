// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The program's proof flags: what stops it before it listens, and what it starts.

mod common;
mod proofs_common;

use proofs_common::Scratch;
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const KEY: &str = "0000000000000000000000000000000000000000000000000000000000000001";

fn base() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_zk-sidecar"));
    c.args([
        "--program-vk",
        KEY,
        "--root-c",
        KEY,
        "--zisk-release",
        "1.4.0",
    ]);
    c
}

/// Runs it with an extension address that is not valid, so that it stops there when it gets that far.
fn run(extra: &[&str]) -> (Option<i32>, String) {
    let out = base()
        .args(["--listen", "256.0.0.1:1"])
        .args(extra)
        .output()
        .unwrap();
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// A bearer written at run time for the test.
fn bearer_file(dir: &Scratch) -> String {
    let made = format!("{:?}-{}", Instant::now(), std::process::id());
    let text = common::hex(&Sha256::digest(made.as_bytes()));
    let path = dir.join("bearer");
    std::fs::write(&path, format!("{text}\n")).unwrap();
    path.to_string_lossy().into_owned()
}

#[test]
fn without_a_proof_flag_it_runs_as_before() {
    let (code, err) = run(&[]);
    assert_eq!(code, Some(2));
    assert!(err.contains("cannot listen"), "{err}");
}

#[test]
fn a_public_or_unspecified_put_address_stops_it_before_it_listens() {
    let dir = Scratch::new();
    let (store, token) = (dir.join("store"), bearer_file(&dir));
    let store = store.to_string_lossy().into_owned();
    for addr in [
        "0.0.0.0:9000",
        "[::]:9000",
        "8.8.8.8:9000",
        "example.com:9000",
    ] {
        let (code, err) = run(&[
            "--proof-store",
            &store,
            "--proof-store-cap",
            "1048576",
            "--proof-put-listen",
            addr,
            "--proof-put-token-file",
            &token,
        ]);
        assert_eq!(code, Some(2), "{addr}");
        assert!(err.contains("--proof-put-listen"), "{addr}: {err}");
    }
    assert!(!dir.join("store").exists(), "nothing was opened");
}

#[test]
fn the_put_address_may_not_be_the_extension_endpoint() {
    let dir = Scratch::new();
    let (store, token) = (dir.join("store"), bearer_file(&dir));
    let store = store.to_string_lossy().into_owned();
    let out = base()
        .args([
            "--listen",
            "127.0.0.1:18085",
            "--proof-store",
            &store,
            "--proof-store-cap",
            "1048576",
        ])
        .args([
            "--proof-put-listen",
            "127.0.0.1:18085",
            "--proof-put-token-file",
            &token,
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("extension endpoint"));
}

#[test]
fn a_source_that_is_not_https_stops_it_before_it_listens() {
    for source in [
        "http://a.example/{sha}",
        "ftp://a.example/{sha}",
        "a.example/{sha}",
        "https://a.example/none",
    ] {
        let (code, err) = run(&["--proof-source", source]);
        assert_eq!(code, Some(2), "{source}");
        assert!(err.contains("--proof-source"), "{source}: {err}");
    }
}

#[test]
fn the_proof_flags_need_each_other() {
    let dir = Scratch::new();
    let store = dir.join("store").to_string_lossy().into_owned();
    let (code, err) = run(&["--proof-store", &store, "--proof-store-cap", "1048576"]);
    assert_eq!(code, Some(2));
    assert!(
        err.contains("--proof-put-listen or at least one --proof-source"),
        "{err}"
    );
    let (code, err) = run(&["--proof-put-listen", "127.0.0.1:9"]);
    assert_eq!(code, Some(2));
    assert!(err.contains("--proof-store"), "{err}");
    let (code, err) = run(&["--serve-proofs"]);
    assert_eq!(code, Some(2));
    assert!(err.contains("--proof-store"), "{err}");
}

#[test]
fn a_short_or_missing_bearer_file_stops_it() {
    let dir = Scratch::new();
    let store = dir.join("store").to_string_lossy().into_owned();
    let short = dir.join("short");
    std::fs::write(&short, "abc\n").unwrap();
    for file in [
        short.to_string_lossy().into_owned(),
        dir.join("absent").to_string_lossy().into_owned(),
    ] {
        let out = base()
            .args([
                "--listen",
                "127.0.0.1:0",
                "--proof-store",
                &store,
                "--proof-store-cap",
                "1048576",
            ])
            .args([
                "--proof-put-listen",
                "127.0.0.1:0",
                "--proof-put-token-file",
                &file,
            ])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{file}");
    }
}

/// Waits for a line of stderr that holds `needle`, then stops the program.
fn expect_line(mut child: Child, needle: &str) -> String {
    let stderr = child.stderr.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut seen = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(30);
    let found = loop {
        let Some(left) = deadline.checked_duration_since(Instant::now()) else {
            break None;
        };
        match rx.recv_timeout(left) {
            Ok(line) if line.contains(needle) => break Some(line),
            Ok(line) => seen.push(line),
            Err(_) => break None,
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    found.unwrap_or_else(|| panic!("no line with {needle:?}; saw {seen:?}"))
}

#[test]
fn with_a_store_and_a_source_but_no_put_address_nothing_else_listens() {
    let dir = Scratch::new();
    let store = dir.join("store").to_string_lossy().into_owned();
    let child = base()
        .args([
            "--listen",
            "127.0.0.1:0",
            "--proof-store",
            &store,
            "--proof-store-cap",
            "1048576",
        ])
        .args(["--proof-source", "https://a.example/{sha}"])
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    expect_line(child, "proofs: no put listener");
}

#[test]
fn with_a_put_address_it_listens_there_and_says_so() {
    let dir = Scratch::new();
    let (store, token) = (
        dir.join("store").to_string_lossy().into_owned(),
        bearer_file(&dir),
    );
    let child = base()
        .args([
            "--listen",
            "127.0.0.1:0",
            "--proof-store",
            &store,
            "--proof-store-cap",
            "1048576",
        ])
        .args([
            "--proof-put-listen",
            "127.0.0.1:0",
            "--proof-put-token-file",
            &token,
        ])
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let line = expect_line(child, "proofs: put listener on");
    assert!(line.ends_with("127.0.0.1:0"), "{line}");
}

#[test]
fn a_tuning_flag_given_alone_stops_it_before_it_listens() {
    for flags in [
        ["--proof-fetch-budget-ms", "100"],
        ["--proof-retention-after-checkpoint", "1h"],
        ["--proof-put-rate-per-minute", "5"],
    ] {
        let (code, err) = run(&flags);
        assert_eq!(code, Some(2), "{flags:?}");
        assert!(err.contains("need --proof-store"), "{flags:?}: {err}");
        assert!(!err.contains("cannot listen"), "{flags:?}: {err}");
    }
}
