// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! A put through the put listener's route and a fetch through the `StoreSource` of the same proof,
//! at the same time and one after the other in both orders. Whatever the order, the store ends
//! with one file of the proof with the right bytes, `verify3` answers right, and no half-written
//! file is left or seen.

mod common;
mod proofs_common;

use common::hex;
use proofs_common::*;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Barrier, Mutex};
use std::time::Duration;
use zk_sidecar::fetch::{Fetcher, Template, Transport};
use zk_sidecar::store::{Store, StoreConfig, StoreSource};
use zk_sidecar::{http, ProofSource};

const BEARER: &[u8] = b"a-bearer-made-up-for-the-tests";
const AUTH: &str = "Bearer a-bearer-made-up-for-the-tests";

/// A source that answers every URL with `bytes`, and counts how often it was asked.
struct Counting {
    bytes: Vec<u8>,
    asked: Arc<AtomicUsize>,
}

impl Transport for Counting {
    fn get(&self, _: &str, _: Duration, _: usize) -> Result<Vec<u8>, String> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        Ok(self.bytes.clone())
    }
}

/// A source that says it has been asked and then waits to be let go, so that a test can put
/// something into the store while the fetch is in flight.
struct Gated {
    bytes: Vec<u8>,
    entered: Mutex<Sender<()>>,
    release: Mutex<Receiver<()>>,
}

impl Transport for Gated {
    fn get(&self, _: &str, _: Duration, _: usize) -> Result<Vec<u8>, String> {
        self.entered.lock().unwrap().send(()).unwrap();
        self.release.lock().unwrap().recv().unwrap();
        Ok(self.bytes.clone())
    }
}

fn fetcher(transport: impl Transport + 'static) -> Fetcher {
    Fetcher::new(
        vec![Template::parse("https://source.example/{sha}").unwrap()],
        Duration::from_secs(20),
        Box::new(transport),
    )
}

/// The answer to a `verify3` call as the program gives it: through the route, which is also what
/// tells the store which block an `ok` proof proved.
fn answer(cfg: &zk_sidecar::Config, source: &dyn ProofSource, line: &str) -> String {
    let (status, body) = http::route_with(
        cfg,
        source,
        "POST",
        "/api/v1/external-call",
        Some("verify3"),
        line.as_bytes(),
    );
    assert_eq!(status, 200);
    String::from_utf8(common::unhex(&body)).unwrap()
}

fn put_path(digest: &[u8; 32]) -> String {
    format!("/api/v1/proof/{}", hex(digest))
}

/// A put through the route, on a real socket. The status.
fn route_put(addr: &str, digest: &[u8; 32], bytes: &[u8]) -> u16 {
    request(
        addr,
        "PUT",
        &put_path(digest),
        &[("Authorization", AUTH)],
        bytes,
    )
    .0
}

/// What is on disk in `dir`: the names of the files.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The store ends with exactly one file of the proof, whole, under its name, and nothing else of
/// the proof's but its record; nothing is held twice or counted twice; and a store opened afresh
/// on the folder holds the same.
fn assert_one_correct_file(dir: &Path, store: &Store, bytes: &[u8], digest: &[u8; 32]) {
    let proof_name = format!("{}.proof", hex(digest));
    let on_disk = names(dir);
    assert!(
        on_disk.contains(&proof_name),
        "no file of the proof: {on_disk:?}"
    );
    for name in &on_disk {
        assert!(
            *name == proof_name || *name == format!("{}.meta", hex(digest)),
            "a stray file {name:?} in {on_disk:?}"
        );
    }
    assert_eq!(
        std::fs::read(dir.join(&proof_name)).unwrap(),
        bytes,
        "the file is not the proof"
    );
    let stats = store.stats();
    assert_eq!((stats.held, stats.used), (1, bytes.len() as u64));
    assert_eq!(store.get(digest).as_deref(), Some(bytes));
    let (clock, _) = manual_clock(1_000_000);
    let (alarm, told) = counting_alarm();
    let again = Store::open_with(
        StoreConfig {
            dir: dir.to_path_buf(),
            cap_bytes: 100 << 20,
            retention: Duration::from_secs(3600),
        },
        clock,
        alarm,
    )
    .unwrap();
    assert_eq!(again.get(digest).as_deref(), Some(bytes));
    assert_eq!(again.stats().held, 1);
    assert!(
        told.lock().unwrap().is_empty(),
        "{:?}",
        told.lock().unwrap()
    );
}

/// Starts the route over a store in a fresh folder, with the read route on.
fn setup(dir: &Scratch, cap: u64) -> (Arc<Store>, String) {
    let (store, ..) = store_in(dir.path(), cap, 3600);
    let addr = put_listener(Arc::clone(&store), BEARER, 60, true);
    (store, addr)
}

#[test]
fn a_put_while_the_fetch_is_in_flight() {
    let (b, proof, digest, line) = stand_in_of_block();
    let dir = Scratch::new();
    let (store, addr) = setup(&dir, 10_000);
    let (entered_tx, entered_rx) = channel();
    let (release_tx, release_rx) = channel();
    let source = StoreSource::new(
        Arc::clone(&store),
        Some(fetcher(Gated {
            bytes: proof.clone(),
            entered: Mutex::new(entered_tx),
            release: Mutex::new(release_rx),
        })),
    );
    let cfg = switch(b.number);
    let first = std::thread::scope(|scope| {
        let check = scope.spawn(|| answer(&cfg, &source, &line));
        // The fetch is at the source and has not stored anything.
        entered_rx.recv_timeout(Duration::from_secs(20)).unwrap();
        assert!(!store.holds(&digest));
        // The put lands first, through the route.
        assert_eq!(route_put(&addr, &digest, &proof), 201);
        // Now the source answers, and the fetch finds the proof held.
        release_tx.send(()).unwrap();
        check.join().unwrap()
    });
    assert_eq!(first, ok_line(&b));
    assert_one_correct_file(dir.path(), &store, &proof, &digest);
    assert_eq!(store.proofs_of(&b.hash), vec![digest]);
    // The proof now answers from the store alone, and the route reads it back.
    let alone = StoreSource::new(Arc::clone(&store), None);
    assert_eq!(answer(&cfg, &alone, &line), ok_line(&b));
    let (status, body) = request(&addr, "GET", &put_path(&digest), &[], &[]);
    assert_eq!((status, body), (200, proof));
}

#[test]
fn a_fetch_that_has_stored_the_proof_and_then_a_put() {
    let (b, proof, digest, line) = stand_in_of_block();
    let dir = Scratch::new();
    let (store, addr) = setup(&dir, 10_000);
    let asked = Arc::new(AtomicUsize::new(0));
    let source = StoreSource::new(
        Arc::clone(&store),
        Some(fetcher(Counting {
            bytes: proof.clone(),
            asked: Arc::clone(&asked),
        })),
    );
    assert_eq!(answer(&switch(b.number), &source, &line), ok_line(&b));
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    // The builder's push arrives after: the proof is already held.
    assert_eq!(route_put(&addr, &digest, &proof), 200);
    assert_one_correct_file(dir.path(), &store, &proof, &digest);
    assert_eq!(store.proofs_of(&b.hash), vec![digest]);
}

#[test]
fn a_put_and_then_a_fetch_that_never_goes_to_the_source() {
    let (b, proof, digest, line) = stand_in_of_block();
    let dir = Scratch::new();
    let (store, addr) = setup(&dir, 10_000);
    assert_eq!(route_put(&addr, &digest, &proof), 201);
    let asked = Arc::new(AtomicUsize::new(0));
    let source = StoreSource::new(
        Arc::clone(&store),
        Some(fetcher(Counting {
            bytes: proof.clone(),
            asked: Arc::clone(&asked),
        })),
    );
    assert_eq!(answer(&switch(b.number), &source, &line), ok_line(&b));
    assert_eq!(asked.load(Ordering::SeqCst), 0, "the store answered");
    assert_one_correct_file(dir.path(), &store, &proof, &digest);
    assert_eq!(store.proofs_of(&b.hash), vec![digest]);
}

/// The two started together, many times, with one side let go a little later in turn, so that
/// both orders and the overlap all happen. A thread reads the folder the whole time and checks
/// every proof file it sees is whole.
#[test]
fn a_put_and_a_fetch_started_together_in_either_order() {
    let (b, proof, digest, line) = stand_in_of_block();
    let cfg = switch(b.number);
    for round in 0..40u32 {
        let dir = Scratch::new();
        let (store, addr) = setup(&dir, 10_000);
        let source = StoreSource::new(
            Arc::clone(&store),
            Some(fetcher(Counting {
                bytes: proof.clone(),
                asked: Arc::default(),
            })),
        );
        let start = Barrier::new(3);
        let stop = AtomicBool::new(false);
        let (status, answer) = std::thread::scope(|scope| {
            let watcher = scope.spawn(|| {
                start.wait();
                while !stop.load(Ordering::SeqCst) {
                    for name in names(dir.path()).iter().filter(|n| n.ends_with(".proof")) {
                        if let Ok(seen) = std::fs::read(dir.join(name)) {
                            assert_eq!(seen, proof, "a proof file that is not whole");
                        }
                    }
                }
            });
            let pusher = scope.spawn(|| {
                start.wait();
                // Odd rounds delay the put, a little more each time.
                if round % 2 == 1 {
                    std::thread::sleep(Duration::from_micros(300 * u64::from(round)));
                }
                route_put(&addr, &digest, &proof)
            });
            let fetcher = scope.spawn(|| {
                start.wait();
                // Even rounds delay the fetch up to 40 ms: a put takes longer than a millisecond
                // (it syncs the file), so the late rounds have the put done before the fetch starts.
                if round % 2 == 0 {
                    std::thread::sleep(Duration::from_micros(1000 * u64::from(round)));
                }
                answer(&cfg, &source, &line)
            });
            let results = (pusher.join().unwrap(), fetcher.join().unwrap());
            stop.store(true, Ordering::SeqCst);
            watcher.join().unwrap();
            results
        });
        // The put made the file, or the fetch did and the put found it held.
        assert!(status == 201 || status == 200, "round {round}: {status}");
        assert_eq!(answer, ok_line(&b), "round {round}");
        assert_one_correct_file(dir.path(), &store, &proof, &digest);
        assert_eq!(store.proofs_of(&b.hash), vec![digest], "round {round}");
    }
}

/// The same race with a proof of the full size, 1 MiB, through `ProofSource::get`, so that a
/// write cut in the middle would be seen by the reader of the folder.
#[test]
fn a_put_and_a_fetch_of_a_full_size_proof_leave_no_torn_file() {
    let bytes = payload(MIB, 9);
    let digest = sha(&bytes);
    for round in 0..10u32 {
        let dir = Scratch::new();
        let (store, addr) = setup(&dir, 10 * MIB as u64);
        let asked = Arc::new(AtomicUsize::new(0));
        let source = StoreSource::new(
            Arc::clone(&store),
            Some(fetcher(Counting {
                bytes: bytes.clone(),
                asked: Arc::clone(&asked),
            })),
        );
        let start = Barrier::new(3);
        let stop = AtomicBool::new(false);
        let (status, got) = std::thread::scope(|scope| {
            let watcher = scope.spawn(|| {
                start.wait();
                while !stop.load(Ordering::SeqCst) {
                    for name in names(dir.path()) {
                        // A `.tmp` file is the write in progress; only a proof file must be whole.
                        if name.ends_with(".proof") {
                            let seen = std::fs::read(dir.join(&name)).unwrap();
                            assert_eq!(seen.len(), bytes.len(), "a torn proof file");
                            assert_eq!(seen, bytes);
                        }
                    }
                }
            });
            let pusher = scope.spawn(|| {
                start.wait();
                route_put(&addr, &digest, &bytes)
            });
            let reader = scope.spawn(|| {
                start.wait();
                std::thread::sleep(Duration::from_micros(300 * u64::from(round)));
                source.get(&digest)
            });
            let results = (pusher.join().unwrap(), reader.join().unwrap());
            stop.store(true, Ordering::SeqCst);
            watcher.join().unwrap();
            results
        });
        assert!(status == 201 || status == 200, "round {round}: {status}");
        assert_eq!(got.as_deref(), Some(&bytes[..]), "round {round}");
        assert_eq!(names(dir.path()), vec![format!("{}.proof", hex(&digest))]);
        assert_one_correct_file(dir.path(), &store, &bytes, &digest);
    }
}

#[test]
fn the_helpers_see_a_stray_file() {
    // A check that cannot fail checks nothing: the folder check does notice a leftover.
    let dir = Scratch::new();
    let (store, ..) = store_in(dir.path(), 10_000, 3600);
    let bytes = payload(100, 1);
    let digest = sha(&bytes);
    store.put(&digest, &bytes).unwrap();
    assert_one_correct_file(dir.path(), &store, &bytes, &digest);
    std::fs::write(dir.join(&format!("{}.tmp", hex(&digest))), b"half").unwrap();
    let broken = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        assert_one_correct_file(dir.path(), &store, &bytes, &digest);
    }));
    assert!(broken.is_err());
}
