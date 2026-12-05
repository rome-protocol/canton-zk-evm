// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Shared by the proof store's test files: a scratch folder, a listener, a plain HTTP source and
//! the `verify3` setup of `tests/stark.rs`. A test file that uses it also has `mod common;`.
#![allow(dead_code)]

use crate::common::*;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zk_sidecar::put::{self, PutRoutes};
use zk_sidecar::store::{Alarm, Clock, Store, StoreConfig};
use zk_sidecar::{Config, Key, Release};

pub const PVK: [u8; 32] = [0xaa; 32];
pub const ROOT: [u8; 32] = [0xbb; 32];
pub const NOT_AVAILABLE: &str = "no the proof is not available";
pub const MIB: usize = 1 << 20;

/// A folder that is removed when it goes out of scope.
pub struct Scratch(pub PathBuf);

static COUNTER: AtomicU64 = AtomicU64::new(0);

impl Scratch {
    pub fn new() -> Scratch {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("zk-sidecar-test-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn sha(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// `n` bytes that differ with `seed`.
pub fn payload(n: usize, seed: u8) -> Vec<u8> {
    (0..n)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
        .collect()
}

/// A clock the test sets.
pub fn manual_clock(start: u64) -> (Clock, Arc<AtomicU64>) {
    let now = Arc::new(AtomicU64::new(start));
    let seen = Arc::clone(&now);
    (Arc::new(move || seen.load(Ordering::SeqCst)), now)
}

/// An alarm that counts its calls and keeps what it was told.
pub fn counting_alarm() -> (Alarm, Arc<Mutex<Vec<String>>>) {
    let told = Arc::new(Mutex::new(Vec::new()));
    let keep = Arc::clone(&told);
    (
        Arc::new(move |m| keep.lock().unwrap().push(m.to_string())),
        told,
    )
}

/// A store in `dir` with the cap, a manual clock and a counting alarm.
pub fn store_in(
    dir: &Path,
    cap: u64,
    retention_secs: u64,
) -> (Arc<Store>, Arc<AtomicU64>, Arc<Mutex<Vec<String>>>) {
    let (clock, now) = manual_clock(1_000_000);
    let (alarm, told) = counting_alarm();
    let store = Store::open_with(
        StoreConfig {
            dir: dir.to_path_buf(),
            cap_bytes: cap,
            retention: Duration::from_secs(retention_secs),
        },
        clock,
        alarm,
    )
    .unwrap();
    (Arc::new(store), now, told)
}

/// A put listener on a free loopback port; returns its address.
pub fn put_listener(store: Arc<Store>, bearer: &[u8], rate: u32, serve_proofs: bool) -> String {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let addr = server.server_addr().to_ip().unwrap().to_string();
    let routes = Arc::new(PutRoutes::new(store, bearer, rate, serve_proofs));
    std::thread::spawn(move || put::serve(server, routes));
    addr
}

/// One request over a socket, with extra headers; returns the status and the body.
pub fn request(
    addr: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> (u16, Vec<u8>) {
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    stream.write_all(format!("{head}\r\n").as_bytes()).unwrap();
    // The server may answer and close before it has read a body it refuses.
    let _ = stream.write_all(body);
    let mut reply = Vec::new();
    let _ = stream.read_to_end(&mut reply);
    let split = reply
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("an HTTP answer");
    let status = std::str::from_utf8(&reply[..split])
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    (status, reply[split + 4..].to_vec())
}

/// A plain HTTP server on this machine whose answers `handler` decides from the path. Returns the
/// base URL, `http://127.0.0.1:<port>`.
pub fn source_server<F>(handler: F) -> String
where
    F: Fn(&str) -> (u16, Vec<u8>, Duration, Option<String>) + Send + Sync + 'static,
{
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let addr = server.server_addr().to_ip().unwrap().to_string();
    let handler = Arc::new(handler);
    std::thread::spawn(move || {
        for request in server.incoming_requests() {
            let handler = Arc::clone(&handler);
            std::thread::spawn(move || {
                let (status, body, delay, location) = handler(request.url());
                std::thread::sleep(delay);
                let mut response = tiny_http::Response::from_data(body).with_status_code(status);
                if let Some(l) = location {
                    response = response.with_header(
                        tiny_http::Header::from_bytes(&b"Location"[..], l.as_bytes()).unwrap(),
                    );
                }
                let _ = request.respond(response);
            });
        }
    });
    format!("http://{addr}")
}

/// A key list with the STARK range from block `n`, the stand-in check and a PLONK check that
/// accepts anything, as `tests/stark.rs`'s `switch`.
pub fn switch(n: u64) -> Config {
    Config::with_keys(vec![
        Key::new(PVK, ROOT, Release::V1_4_0).before_block(n),
        Key::stark(PVK, ROOT).from_block(n),
    ])
    .unwrap()
    .with_proof_check(accept_any)
    .with_stark_check(stand_in_stark_check)
}

/// The stand-in proof of the real block, its hash and the `verify3` line for it.
pub fn stand_in_of_block() -> (RethBlock, Vec<u8>, [u8; 32], String) {
    let b = reth_block();
    let proof = stand_in_proof(&PVK, &ROOT, &b.hash);
    let digest = sha(&proof);
    let line = verify3_line(&digest, &b.header, &b.txs);
    (b, proof, digest, line)
}

/// The text `verify3` answers for the real block under `switch`.
pub fn ok_line(b: &RethBlock) -> String {
    format!(
        "ok {} {} {} {} {} {} {} {} {} {}",
        hex(&PVK),
        hex(&ROOT),
        hex(&b.hash),
        hex(&b.parent),
        b.number,
        hex(&b.state_root),
        b.timestamp,
        b.gas_limit,
        b.gas_used,
        b.tx_count
    )
}
