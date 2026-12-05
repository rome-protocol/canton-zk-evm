// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The put route and the read route, and the listener they are on.

mod common;
mod proofs_common;

use common::hex;
use proofs_common::*;
use std::io::Cursor;
use std::sync::Arc;
use std::time::{Duration, Instant};
use zk_sidecar::put::{check_put_listen, parse_duration, ProofSettings, PutRoutes, Reply};
use zk_sidecar::store::Store;
use zk_sidecar::{http, Config, NoSource};

const BEARER: &[u8] = b"a-bearer-made-up-for-the-tests";
const AUTH: &str = "Bearer a-bearer-made-up-for-the-tests";

fn routes(dir: &Scratch, cap: u64, rate: u32, serve: bool) -> (PutRoutes, Arc<Store>) {
    let (store, ..) = store_in(dir.path(), cap, 3600);
    (
        PutRoutes::new(Arc::clone(&store), BEARER, rate, serve),
        store,
    )
}

fn put(r: &PutRoutes, bytes: &[u8], name: &str, auth: Option<&str>) -> Reply {
    r.handle(
        "PUT",
        &format!("/api/v1/proof/{name}"),
        auth,
        Some(bytes.len() as u64),
        &mut Cursor::new(bytes.to_vec()),
        Instant::now(),
    )
}

#[test]
fn a_put_is_201_then_200_and_the_proof_is_stored() {
    let dir = Scratch::new();
    let (r, store) = routes(&dir, 10_000, 60, false);
    let bytes = payload(500, 1);
    let name = hex(&sha(&bytes));
    assert_eq!(put(&r, &bytes, &name, Some(AUTH)).status, 201);
    assert_eq!(put(&r, &bytes, &name, Some(AUTH)).status, 200);
    assert_eq!(store.get(&sha(&bytes)), Some(bytes));
}

#[test]
fn a_put_with_the_wrong_hash_stores_nothing() {
    let dir = Scratch::new();
    let (r, store) = routes(&dir, 10_000, 60, false);
    let (a, b) = (payload(500, 1), payload(500, 2));
    assert_eq!(put(&r, &b, &hex(&sha(&a)), Some(AUTH)).status, 400);
    assert_eq!(put(&r, &[], &hex(&sha(&[])), Some(AUTH)).status, 400);
    for bad in [
        "zz",
        &hex(&sha(&a))[..62],
        &hex(&sha(&a)).to_uppercase(),
        "",
    ] {
        assert_eq!(put(&r, &a, bad, Some(AUTH)).status, 400, "{bad:?}");
    }
    assert_eq!(store.stats().held, 0);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn the_token_is_needed() {
    let dir = Scratch::new();
    let (r, store) = routes(&dir, 10_000, 60, false);
    let bytes = payload(500, 1);
    let name = hex(&sha(&bytes));
    for auth in [
        None,
        Some(""),
        Some("Bearer"),
        Some("Bearer wrong"),
        Some("Bearer a-bearer-made-up-for-the-test"),
        Some("Bearer a-bearer-made-up-for-the-tests-and-more"),
        Some("Basic a-bearer-made-up-for-the-tests"),
        Some("a-bearer-made-up-for-the-tests"),
    ] {
        assert_eq!(put(&r, &bytes, &name, auth).status, 401, "{auth:?}");
    }
    assert_eq!(store.stats().held, 0);
    // The scheme is not case-sensitive.
    assert_eq!(
        put(
            &r,
            &bytes,
            &name,
            Some("bearer a-bearer-made-up-for-the-tests")
        )
        .status,
        201
    );
}

#[test]
fn the_body_is_capped_at_one_mebibyte() {
    let dir = Scratch::new();
    let (r, store) = routes(&dir, 10 << 20, 60, false);
    let exact = payload(MIB, 1);
    assert_eq!(put(&r, &exact, &hex(&sha(&exact)), Some(AUTH)).status, 201);
    let over = payload(MIB + 1, 2);
    // Declared too long: refused before the body is read.
    assert_eq!(put(&r, &over, &hex(&sha(&over)), Some(AUTH)).status, 413);
    // Not declared (a chunked body): read to the cap and a byte, and refused.
    let undeclared = r.handle(
        "PUT",
        &format!("/api/v1/proof/{}", hex(&sha(&over))),
        Some(AUTH),
        None,
        &mut Cursor::new(over.clone()),
        Instant::now(),
    );
    assert_eq!(undeclared.status, 413);
    assert_eq!(store.stats().held, 1);
    // A much longer body is not read past the cap.
    let mut endless = std::io::repeat(7u8);
    let long = r.handle(
        "PUT",
        &format!("/api/v1/proof/{}", "0".repeat(64)),
        Some(AUTH),
        None,
        &mut endless,
        Instant::now(),
    );
    assert_eq!(long.status, 413);
}

#[test]
fn at_most_sixty_puts_a_minute_and_the_window_slides() {
    let dir = Scratch::new();
    let (r, _) = routes(&dir, 10 << 20, 60, false);
    let start = Instant::now();
    let at = |i: usize, t: Instant| {
        let bytes = payload(10, i as u8);
        r.handle(
            "PUT",
            &format!("/api/v1/proof/{}", hex(&sha(&bytes))),
            Some(AUTH),
            Some(10),
            &mut Cursor::new(bytes),
            t,
        )
        .status
    };
    for i in 0..60 {
        assert_eq!(at(i, start), 201, "{i}");
    }
    assert_eq!(at(60, start), 429);
    assert_eq!(at(61, start + Duration::from_secs(59)), 429);
    assert_eq!(
        at(62, start + Duration::from_secs(60)),
        201,
        "the window moved on"
    );
}

#[test]
fn a_stranger_cannot_use_up_the_rate() {
    let dir = Scratch::new();
    let (r, _) = routes(&dir, 10_000, 2, false);
    let bytes = payload(10, 1);
    let name = hex(&sha(&bytes));
    for _ in 0..10 {
        assert_eq!(put(&r, &bytes, &name, Some("Bearer wrong")).status, 401);
    }
    assert_eq!(put(&r, &bytes, &name, Some(AUTH)).status, 201);
}

#[test]
fn a_full_store_answers_507_and_keeps_what_it_has() {
    let dir = Scratch::new();
    let (r, store) = routes(&dir, 150, 60, false);
    let (a, b) = (payload(100, 1), payload(100, 2));
    assert_eq!(put(&r, &a, &hex(&sha(&a)), Some(AUTH)).status, 201);
    assert_eq!(put(&r, &b, &hex(&sha(&b)), Some(AUTH)).status, 507);
    assert!(store.holds(&sha(&a)) && !store.holds(&sha(&b)));
}

#[test]
fn the_read_route_is_off_unless_asked_for_and_then_read_only() {
    let dir = Scratch::new();
    let bytes = payload(500, 1);
    let name = hex(&sha(&bytes));
    let get = |r: &PutRoutes, n: &str| {
        r.handle(
            "GET",
            &format!("/api/v1/proof/{n}"),
            None,
            None,
            &mut Cursor::new(vec![]),
            Instant::now(),
        )
    };
    let (off, store) = routes(&dir, 10_000, 60, false);
    assert_eq!(put(&off, &bytes, &name, Some(AUTH)).status, 201);
    assert_eq!(get(&off, &name).status, 404, "off by default");
    let on = PutRoutes::new(store, BEARER, 60, true);
    let answer = get(&on, &name);
    assert_eq!(
        (answer.status, answer.binary, answer.body),
        (200, true, bytes)
    );
    assert_eq!(get(&on, &hex(&[7; 32])).status, 404);
    assert_eq!(get(&on, "nothex").status, 400);
    for method in ["DELETE", "POST", "HEAD"] {
        let reply = on.handle(
            method,
            &format!("/api/v1/proof/{name}"),
            Some(AUTH),
            None,
            &mut Cursor::new(vec![]),
            Instant::now(),
        );
        assert_eq!(reply.status, 405, "{method}");
    }
}

#[test]
fn another_path_is_not_found_whatever_is_sent() {
    let dir = Scratch::new();
    let (r, _) = routes(&dir, 10_000, 60, true);
    for path in [
        "/",
        "/api/v1/version",
        "/api/v1/external-call",
        "/api/v1/proofs/x",
        "/api/v1/proof",
    ] {
        for method in ["GET", "PUT", "POST"] {
            let reply = r.handle(
                method,
                path,
                Some(AUTH),
                None,
                &mut Cursor::new(vec![]),
                Instant::now(),
            );
            assert_eq!(reply.status, 404, "{method} {path}");
        }
    }
}

#[test]
fn the_listener_works_over_a_socket_and_is_not_the_extension_endpoint() {
    let dir = Scratch::new();
    let (store, ..) = store_in(dir.path(), 10 << 20, 3600);
    let addr = put_listener(Arc::clone(&store), BEARER, 60, true);
    let bytes = payload(5000, 1);
    let name = hex(&sha(&bytes));
    let path = format!("/api/v1/proof/{name}");
    let auth = [("Authorization", AUTH)];
    assert_eq!(request(&addr, "PUT", &path, &auth, &bytes).0, 201);
    assert_eq!(request(&addr, "PUT", &path, &auth, &bytes).0, 200);
    assert_eq!(request(&addr, "PUT", &path, &[], &bytes).0, 401);
    assert_eq!(request(&addr, "GET", &path, &[], b""), (200, bytes.clone()));
    let wrong = format!("/api/v1/proof/{}", hex(&sha(&payload(10, 9))));
    assert_eq!(request(&addr, "PUT", &wrong, &auth, &bytes).0, 400);
    // Over the cap, declared: refused with the body unread.
    let over = payload(MIB + 1, 2);
    assert_eq!(
        request(
            &addr,
            "PUT",
            &format!("/api/v1/proof/{}", hex(&sha(&over))),
            &auth,
            &over
        )
        .0,
        413
    );

    // It does not speak the extension protocol, whatever function is named.
    for f in ["verify", "verify2", "verify3", "legs"] {
        let h = [("X-Daml-External-Function-Id", f), ("Authorization", AUTH)];
        assert_eq!(
            request(&addr, "POST", "/api/v1/external-call", &h, b"00").0,
            404,
            "{f}"
        );
    }
    assert_eq!(request(&addr, "GET", "/api/v1/version", &[], b"").0, 404);

    // And the extension endpoint has no proof route, with or without a token.
    let ext = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let ext_addr = ext.server_addr().to_ip().unwrap().to_string();
    let cfg = Config::for_release([1; 32], [2; 32], zk_sidecar::Release::V1_4_0);
    std::thread::spawn(move || http::serve_with(ext, cfg, Arc::new(NoSource)));
    for method in ["PUT", "GET"] {
        assert_eq!(
            request(&ext_addr, method, &path, &auth, &bytes).0,
            404,
            "{method}"
        );
    }
    assert!(store.holds(&sha(&bytes)));
    assert_eq!(store.stats().held, 1);
}

#[test]
fn the_put_listener_takes_a_private_address_only_and_not_the_extension_endpoint() {
    for ok in [
        "127.0.0.1:9",
        "127.5.5.5:9",
        "10.1.2.3:9",
        "172.16.0.1:9",
        "172.31.255.1:9",
        "192.168.0.1:9",
        "100.64.0.1:9",
        "100.127.255.1:9",
        "169.254.1.1:9",
        "[::1]:9",
        "[fd00::1]:9",
        "[fc00::1]:9",
        "[fe80::1]:9",
        "[::ffff:10.0.0.1]:9",
        "127.0.0.1:0",
    ] {
        assert!(check_put_listen(ok, "127.0.0.1:8085").is_ok(), "{ok}");
    }
    for bad in [
        "0.0.0.0:9",
        "[::]:9",
        "8.8.8.8:9",
        "1.1.1.1:9",
        "172.32.0.1:9",
        "172.15.0.1:9",
        "100.128.0.1:9",
        "100.63.0.1:9",
        "192.169.0.1:9",
        "[2001:db8::1]:9",
        "[::ffff:8.8.8.8]:9",
        "localhost:9",
        "example.com:9",
        "9090",
        "127.0.0.1",
        "",
        "http://127.0.0.1:9",
    ] {
        assert!(check_put_listen(bad, "127.0.0.1:8085").is_err(), "{bad}");
    }
    // The same address and port as the extension endpoint, whether that is named or open.
    assert!(check_put_listen("127.0.0.1:8085", "127.0.0.1:8085").is_err());
    assert!(check_put_listen("127.0.0.1:8085", "0.0.0.0:8085").is_err());
    assert!(check_put_listen("127.0.0.1:8086", "127.0.0.1:8085").is_ok());
    assert!(
        check_put_listen("127.0.0.1:0", "127.0.0.1:0").is_ok(),
        "two free ports are two ports"
    );
    assert!(check_put_listen("127.0.0.2:8085", "127.0.0.1:8085").is_ok());
}

#[test]
fn without_a_flag_there_is_no_listener_and_no_store() {
    let none = ProofSettings::default();
    assert!(!none.any());
    assert_eq!(none.put_listen(), None);
    assert!(none.validate("127.0.0.1:8085").is_ok());
    // Nothing starts without a flag: `start` is never called by the program then.
}

fn settings(flags: &[&str]) -> Result<ProofSettings, String> {
    let mut s = ProofSettings::default();
    let mut args = flags.iter().map(|f| f.to_string());
    while let Some(flag) = args.next() {
        assert!(s.flag(&flag, &mut args)?, "{flag} is a proof flag");
    }
    Ok(s)
}

#[test]
fn the_flags_are_checked_against_each_other() {
    let ext = "127.0.0.1:8085";
    let ok = |f: &[&str]| settings(f).and_then(|s| s.validate(ext));
    let base = ["--proof-store", "d", "--proof-store-cap", "1048576"];
    fn joined<'a>(base: &[&'a str], more: &[&'a str]) -> Vec<&'a str> {
        [base, more].concat()
    }
    let with = |more: &[&'static str]| joined(&base, more);
    assert!(ok(&with(&["--proof-source", "https://a.example/{sha}"])).is_ok());
    assert!(ok(&with(&[
        "--proof-put-listen",
        "10.0.0.5:9",
        "--proof-put-token-file",
        "t"
    ]))
    .is_ok());
    assert!(ok(&with(&[
        "--proof-put-listen",
        "10.0.0.5:9",
        "--proof-put-token-file",
        "t",
        "--serve-proofs"
    ]))
    .is_ok());
    for (flags, says) in [
        (
            with(&[
                "--proof-put-listen",
                "0.0.0.0:9",
                "--proof-put-token-file",
                "t",
            ]),
            "not a private address",
        ),
        (
            with(&[
                "--proof-put-listen",
                "127.0.0.1:8085",
                "--proof-put-token-file",
                "t",
            ]),
            "extension endpoint",
        ),
        (
            with(&["--proof-put-listen", "10.0.0.5:9"]),
            "needs --proof-put-token-file",
        ),
        (
            with(&[
                "--proof-put-token-file",
                "t",
                "--proof-source",
                "https://a.example/{sha}",
            ]),
            "does nothing without",
        ),
        (
            with(&[
                "--serve-proofs",
                "--proof-source",
                "https://a.example/{sha}",
            ]),
            "needs --proof-put-listen",
        ),
        (with(&[]), "at least one --proof-source"),
        (
            vec!["--proof-source", "https://a.example/{sha}"],
            "need --proof-store",
        ),
        (
            vec![
                "--proof-store",
                "d",
                "--proof-source",
                "https://a.example/{sha}",
            ],
            "need --proof-store",
        ),
        (vec!["--serve-proofs"], "need --proof-store"),
    ] {
        let err = ok(&flags).unwrap_err();
        assert!(err.contains(says), "{flags:?}: {err}");
    }
}

#[test]
fn the_values_of_the_flags_are_checked() {
    let err = |f: &[&str]| settings(f).unwrap_err();
    assert!(err(&["--proof-source", "http://a.example/{sha}"]).contains("only https://"));
    assert!(err(&["--proof-source", "https://a.example/x"]).contains("no {sha}"));
    assert!(err(&["--proof-store-cap", "1000"]).contains("at least 1048576"));
    assert!(err(&["--proof-store-cap", "lots"]).contains("number of bytes"));
    assert!(err(&["--proof-fetch-budget-ms", "0"]).contains("above 0"));
    assert!(err(&["--proof-retention-after-checkpoint", "soon"]).contains("length of time"));
    assert!(err(&["--proof-put-rate-per-minute", "0"]).contains("above 0"));
    assert!(err(&["--proof-store"]).contains("needs a value"));
    // A flag that is not a proof flag is left to the caller.
    let mut s = ProofSettings::default();
    assert!(!s.flag("--listen", &mut std::iter::empty()).unwrap());
}

#[test]
fn the_defaults_are_three_seconds_a_day_and_sixty_a_minute() {
    assert_eq!(
        zk_sidecar::fetch::DEFAULT_BUDGET,
        Duration::from_millis(3000)
    );
    assert_eq!(
        zk_sidecar::store::DEFAULT_RETENTION,
        Duration::from_secs(86400)
    );
    assert_eq!(zk_sidecar::put::DEFAULT_RATE, 60);
    assert_eq!(parse_duration("24h"), Some(Duration::from_secs(86400)));
    assert_eq!(parse_duration("90m"), Some(Duration::from_secs(5400)));
    assert_eq!(parse_duration("2d"), Some(Duration::from_secs(172800)));
    assert_eq!(parse_duration("45"), Some(Duration::from_secs(45)));
    assert_eq!(parse_duration("45s"), Some(Duration::from_secs(45)));
    for bad in ["", "h", "1w", "-5h", "1.5h", "5 h"] {
        assert_eq!(parse_duration(bad), None, "{bad:?}");
    }
}

#[test]
fn the_tuning_flags_are_refused_when_what_they_tune_is_not_running() {
    let check = |f: &[&str]| settings(f).and_then(|s| s.validate("127.0.0.1:8085"));
    // Given alone, each counts as a proof flag, so the store flags are needed.
    for flag in [
        ["--proof-fetch-budget-ms", "100"],
        ["--proof-retention-after-checkpoint", "1h"],
        ["--proof-put-rate-per-minute", "5"],
    ] {
        assert!(settings(&flag).unwrap().any(), "{flag:?}");
        let err = check(&flag).unwrap_err();
        assert!(err.contains("need --proof-store"), "{flag:?}: {err}");
    }
    let store = ["--proof-store", "d", "--proof-store-cap", "1048576"];
    let listener = [
        "--proof-put-listen",
        "127.0.0.1:9090",
        "--proof-put-token-file",
        "t",
    ];
    let source = ["--proof-source", "https://a.example/{sha}"];
    let budget = ["--proof-fetch-budget-ms", "100"];
    let rate = ["--proof-put-rate-per-minute", "5"];
    let retention = ["--proof-retention-after-checkpoint", "1h"];
    let all = |parts: &[&[&str]]| -> Vec<String> {
        parts
            .iter()
            .flat_map(|p| p.iter().map(|s| s.to_string()))
            .collect()
    };
    let run = |parts: &[&[&str]]| {
        let flags = all(parts);
        let flags: Vec<&str> = flags.iter().map(String::as_str).collect();
        check(&flags)
    };
    // The budget tunes the sources and the rate tunes the put listener; the retention tunes the
    // store, which is always there.
    let err = run(&[&store, &listener, &budget]).unwrap_err();
    assert!(err.contains("without --proof-source"), "{err}");
    let err = run(&[&store, &source, &rate]).unwrap_err();
    assert!(err.contains("without --proof-put-listen"), "{err}");
    assert!(run(&[&store, &source, &budget, &retention]).is_ok());
    assert!(run(&[&store, &listener, &rate, &retention]).is_ok());
}
