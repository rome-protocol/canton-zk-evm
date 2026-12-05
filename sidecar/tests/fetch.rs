// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The fetch from the sources: the templates, the order, the budget, the size cap, and `verify3`
//! through a real HTTP client against servers on this machine.

mod common;
mod proofs_common;

use proofs_common::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use zk_sidecar::fetch::{Fetcher, Template, Transport};
use zk_sidecar::store::StoreSource;
use zk_sidecar::verify3;

const NONE: Duration = Duration::ZERO;

#[test]
fn only_https_sources_with_a_hash_in_the_path_are_taken() {
    for ok in [
        "https://a.example/leaf/{sha2}/{sha}",
        "https://a.example:8443/{sha}",
        "https://a.example/get?h={sha}",
        "https://a.example/{sha}/{sha}",
    ] {
        assert!(Template::parse(ok).is_ok(), "{ok}");
    }
    let creds = ["https://user", ":pw@a.example/{sha}"].concat();
    for (bad, why) in [
        ("http://a.example/{sha}", "only https://"),
        ("HTTPS://a.example/{sha}", "only https://"),
        ("ftp://a.example/{sha}", "only https://"),
        ("a.example/{sha}", "only https://"),
        ("//a.example/{sha}", "only https://"),
        ("file:///{sha}", "only https://"),
        ("https://", "no host"),
        ("https:///{sha}", "no host"),
        (
            &["https://user", ":pw@a.example/{sha}"].concat(),
            "credentials",
        ),
        ("https://{sha}.a.example/x", "not the host"),
        ("https://a.example{sha}", "not the host"),
        ("https://a.example/", "no {sha}"),
        ("https://a.example/{sha2}", "no {sha}"),
        ("https://a.example/{hash}", "only placeholders"),
        ("https://a.example/{sha", "only placeholders"),
        ("https://a.example/sha}", "only placeholders"),
        ("https://a.example/{sha} x", "white space"),
        ("https://a.example/{sha}#frag", "fragment"),
        ("", "only https://"),
    ] {
        let err = Template::parse(bad).unwrap_err();
        assert!(err.contains(why), "{bad:?}: {err}");
    }
}

#[test]
fn the_url_has_the_hash_and_its_first_two_digits() {
    let t = Template::parse("https://a.example/leaf/{sha2}/{sha}").unwrap();
    let digest = sha(b"x");
    let name = common::hex(&digest);
    assert_eq!(
        t.url(&digest),
        format!("https://a.example/leaf/{}/{name}", &name[..2])
    );
}

/// A transport that answers from a script and keeps what it was asked.
struct Script {
    answers: Mutex<Vec<(Result<Vec<u8>, String>, Duration)>>,
    asked: Arc<Mutex<Vec<(String, Duration)>>>,
}

impl Transport for Script {
    fn get(&self, url: &str, timeout: Duration, _: usize) -> Result<Vec<u8>, String> {
        self.asked.lock().unwrap().push((url.to_string(), timeout));
        let (answer, takes) = self.answers.lock().unwrap().remove(0);
        std::thread::sleep(takes);
        answer
    }
}

fn scripted(
    urls: &[&str],
    answers: Vec<(Result<Vec<u8>, String>, Duration)>,
    budget: Duration,
) -> (Fetcher, Arc<Mutex<Vec<(String, Duration)>>>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let transport = Script {
        answers: Mutex::new(answers),
        asked: Arc::clone(&asked),
    };
    let sources = urls.iter().map(|u| Template::parse(u).unwrap()).collect();
    (Fetcher::new(sources, budget, Box::new(transport)), asked)
}

#[test]
fn the_sources_are_tried_in_order_and_the_first_hit_ends_it() {
    let bytes = payload(300, 1);
    let (f, asked) = scripted(
        &[
            "https://one.example/{sha}",
            "https://two.example/{sha}",
            "https://three.example/{sha}",
        ],
        vec![
            (Err("404".into()), NONE),
            (Ok(bytes.clone()), NONE),
            (Ok(bytes.clone()), NONE),
        ],
        Duration::from_secs(3),
    );
    assert_eq!(f.fetch(&sha(&bytes)), Some(bytes));
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 2, "the third was not asked");
    assert!(
        asked[0].0.starts_with("https://one.example/")
            && asked[1].0.starts_with("https://two.example/")
    );
}

#[test]
fn what_a_source_hands_over_is_checked_against_the_hash_and_the_cap() {
    let bytes = payload(300, 1);
    let over = payload(MIB + 1, 2);
    let (f, asked) = scripted(
        &[
            "https://a.example/{sha}",
            "https://b.example/{sha}",
            "https://c.example/{sha}",
            "https://d.example/{sha}",
        ],
        vec![
            (Ok(payload(300, 9)), NONE),
            (Ok(Vec::new()), NONE),
            (Ok(over.clone()), NONE),
            (Ok(bytes.clone()), NONE),
        ],
        Duration::from_secs(3),
    );
    assert_eq!(f.fetch(&sha(&bytes)), Some(bytes));
    assert_eq!(asked.lock().unwrap().len(), 4);
    // Bytes over the cap are refused even when they are the ones the hash names.
    let (f, _) = scripted(
        &["https://a.example/{sha}"],
        vec![(Ok(over.clone()), NONE)],
        Duration::from_secs(3),
    );
    assert_eq!(f.fetch(&sha(&over)), None);
}

#[test]
fn no_source_and_no_hit_is_none() {
    let (f, _) = scripted(&[], vec![], Duration::from_secs(3));
    assert_eq!(f.fetch(&[1; 32]), None);
    let (f, _) = scripted(
        &["https://a.example/{sha}"],
        vec![(Err("x".into()), NONE)],
        Duration::from_secs(3),
    );
    assert_eq!(f.fetch(&[1; 32]), None);
}

#[test]
fn one_budget_is_shared_by_all_the_sources() {
    let bytes = payload(300, 1);
    let (f, asked) = scripted(
        &[
            "https://a.example/{sha}",
            "https://b.example/{sha}",
            "https://c.example/{sha}",
        ],
        vec![
            (Err("slow".into()), Duration::from_millis(250)),
            (Err("slow".into()), Duration::from_millis(250)),
            (Ok(bytes.clone()), NONE),
        ],
        Duration::from_millis(400),
    );
    assert_eq!(f.fetch(&sha(&bytes)), None, "the third had no time left");
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 2);
    assert!(asked[0].1 <= Duration::from_millis(400));
    assert!(
        asked[1].1 < Duration::from_millis(200),
        "the second was given what was left: {:?}",
        asked[1].1
    );
}

#[cfg(feature = "fetch")]
mod over_the_wire {
    use super::*;
    use zk_sidecar::fetch::UreqTransport;

    fn real(base: &str, path: &str, budget: Duration) -> Fetcher {
        Fetcher::new(
            vec![Template::parse_for_tests(&format!("{base}{path}")).unwrap()],
            budget,
            Box::new(UreqTransport::any_scheme_for_tests()),
        )
    }

    fn served(bytes: Vec<u8>) -> String {
        source_server(move |_| (200, bytes.clone(), NONE, None))
    }

    #[test]
    fn a_hit_a_miss_and_a_redirect() {
        let bytes = payload(5000, 1);
        let name = common::hex(&sha(&bytes));
        let (hit_bytes, hit_name) = (bytes.clone(), name.clone());
        let base = source_server(move |path| match path {
            p if p == format!("/leaf/{}/{hit_name}", &hit_name[..2]) => {
                (200, hit_bytes.clone(), NONE, None)
            }
            "/moved" => (302, Vec::new(), NONE, Some("/elsewhere".into())),
            "/elsewhere" => (200, hit_bytes.clone(), NONE, None),
            _ => (404, b"no".to_vec(), NONE, None),
        });
        let budget = Duration::from_secs(5);
        assert_eq!(
            real(&base, "/leaf/{sha2}/{sha}", budget).fetch(&sha(&bytes)),
            Some(bytes.clone())
        );
        assert_eq!(
            real(&base, "/absent/{sha}", budget).fetch(&sha(&bytes)),
            None
        );
        // The redirect would lead to the bytes; it is not followed.
        let moved = Fetcher::new(
            vec![Template::parse_for_tests(&format!("{base}/moved?h={{sha}}")).unwrap()],
            budget,
            Box::new(UreqTransport::any_scheme_for_tests()),
        );
        assert_eq!(moved.fetch(&sha(&bytes)), None);
        // And the miss falls through to the next source.
        let two = Fetcher::new(
            vec![
                Template::parse_for_tests(&format!("{base}/absent/{{sha}}")).unwrap(),
                Template::parse_for_tests(&format!("{base}/leaf/{{sha2}}/{{sha}}")).unwrap(),
            ],
            budget,
            Box::new(UreqTransport::any_scheme_for_tests()),
        );
        assert_eq!(two.fetch(&sha(&bytes)), Some(bytes));
    }

    #[test]
    fn an_answer_over_the_cap_is_refused_and_the_cap_itself_is_taken() {
        let exact = payload(MIB, 1);
        let over = payload(MIB + 10, 2);
        let budget = Duration::from_secs(10);
        assert_eq!(
            real(&served(exact.clone()), "/{sha}", budget).fetch(&sha(&exact)),
            Some(exact)
        );
        // The hash is the one of the long bytes, so only the cap can refuse them.
        assert_eq!(
            real(&served(over.clone()), "/{sha}", budget).fetch(&sha(&over)),
            None
        );
    }

    #[test]
    fn a_slow_source_is_cut_at_the_budget() {
        let bytes = payload(500, 1);
        let base = source_server({
            let bytes = bytes.clone();
            move |_| (200, bytes.clone(), Duration::from_secs(5), None)
        });
        let started = Instant::now();
        let got = real(&base, "/{sha}", Duration::from_millis(400)).fetch(&sha(&bytes));
        let took = started.elapsed();
        assert_eq!(got, None);
        assert!(took >= Duration::from_millis(300), "{took:?}");
        assert!(took < Duration::from_millis(2500), "{took:?}");
    }

    #[test]
    fn a_source_that_stops_answering_costs_the_budget_once_for_all_the_sources() {
        let bytes = payload(500, 1);
        let slow = source_server(|_| (200, vec![1], Duration::from_secs(5), None));
        let quick = served(bytes.clone());
        let f = Fetcher::new(
            vec![
                Template::parse_for_tests(&format!("{slow}/{{sha}}")).unwrap(),
                Template::parse_for_tests(&format!("{quick}/{{sha}}")).unwrap(),
            ],
            Duration::from_millis(500),
            Box::new(UreqTransport::any_scheme_for_tests()),
        );
        let started = Instant::now();
        assert_eq!(
            f.fetch(&sha(&bytes)),
            None,
            "the budget was spent on the first"
        );
        assert!(started.elapsed() < Duration::from_millis(2500));
    }

    #[test]
    fn the_program_client_will_not_fetch_over_plain_http() {
        let base = served(payload(10, 1));
        let transport = UreqTransport::https();
        assert!(transport
            .get(&format!("{base}/x"), Duration::from_secs(2), 100)
            .is_err());
        // An https URL to a port nothing listens on fails at once, and not with a panic.
        let started = Instant::now();
        assert!(transport
            .get("https://127.0.0.1:1/x", Duration::from_secs(2), 100)
            .is_err());
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_source_miss_then_a_hit_through_verify3() {
        let (b, proof, digest, line) = stand_in_of_block();
        let available = Arc::new(AtomicBool::new(false));
        let asked = Arc::new(AtomicUsize::new(0));
        let base = source_server({
            let (available, asked, proof) =
                (Arc::clone(&available), Arc::clone(&asked), proof.clone());
            move |_| {
                asked.fetch_add(1, Ordering::SeqCst);
                if available.load(Ordering::SeqCst) {
                    (200, proof.clone(), NONE, None)
                } else {
                    (404, Vec::new(), NONE, None)
                }
            }
        });
        let dir = Scratch::new();
        let (store, ..) = store_in(dir.path(), 10_000, 3600);
        let source = StoreSource::new(
            Arc::clone(&store),
            Some(real(&base, "/{sha}", Duration::from_secs(3))),
        );
        let cfg = switch(b.number);
        assert_eq!(verify3(&cfg, &source, &line), NOT_AVAILABLE);
        assert!(!store.holds(&digest));
        available.store(true, Ordering::SeqCst);
        assert_eq!(verify3(&cfg, &source, &line), ok_line(&b));
        assert!(store.holds(&digest));
        // Now the store has it, and the source is not asked again.
        let before = asked.load(Ordering::SeqCst);
        assert_eq!(verify3(&cfg, &source, &line), ok_line(&b));
        assert_eq!(asked.load(Ordering::SeqCst), before);
    }

    #[test]
    fn a_slow_source_gives_no_the_proof_is_not_available_at_the_budget() {
        let (b, proof, _, line) = stand_in_of_block();
        let base = source_server(move |_| (200, proof.clone(), Duration::from_secs(5), None));
        let dir = Scratch::new();
        let (store, ..) = store_in(dir.path(), 10_000, 3600);
        let source = StoreSource::new(
            store,
            Some(real(&base, "/{sha}", Duration::from_millis(400))),
        );
        let started = Instant::now();
        assert_eq!(verify3(&switch(b.number), &source, &line), NOT_AVAILABLE);
        assert!(
            started.elapsed() < Duration::from_millis(2500),
            "{:?}",
            started.elapsed()
        );
    }
}
