// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! `zk-sidecar --program-vk <64 hex digits> --root-c <64 hex digits> --zisk-release 1.3.1|1.3.2|1.4.0 [--listen 127.0.0.1:8085]`
//! or `zk-sidecar --key <programVK>:<rootC>:<release>[@<from>..<until>] [--key ...] [--listen 127.0.0.1:8085]`
//!
//! The release is the ZisK release the chain's proofs are made with, and it is required: there is
//! no default. `--key` may be given up to eight times and may not be mixed with the three single-key
//! flags. A `--key` may name the blocks it is valid for (`@<from>..<until>`, either side may be
//! empty), which is how a program switch at block N is configured: the old key `..N` and the new
//! one `N..`. The release of a key is `1.4.0` (PLONK), `1.4.0-stark` or `1.4.0-fold+<foldRoot>`.
//!
//! The proof store and its routes (all optional; with none of them `verify3` finds no proof):
//! `--proof-store <dir> --proof-store-cap <bytes>`, `--proof-put-listen <private ip:port>
//! --proof-put-token-file <path> [--serve-proofs] [--proof-put-rate-per-minute 60]`, and
//! `--proof-source <https url with {sha} and optionally {sha2}>` (repeated, in order),
//! `--proof-fetch-budget-ms 3000`, `--proof-retention-after-checkpoint 24h`.
//!
//! `zk-sidecar proof-facts <file> --key <programVK>:<rootC>:<release>[@<from>..<until>] [--key ...]`
//! prints `ok <programVK> <rootC> <blockHash>` or `no <reason>` for a proof file, with the same
//! code the service checks with, and exits 0 for `ok`, 1 for `no` and 2 for a wrong command line.

use std::sync::Arc;
use std::time::Duration;
use zk_sidecar::put::ProofSettings;
use zk_sidecar::{http, unhex, Config, Key, Kind, Release, KNOWN_RELEASES};

const USAGE: &str = "usage: zk-sidecar --program-vk <64 lowercase hex digits> --root-c <64 lowercase hex digits> --zisk-release <1.3.1, 1.3.2 or 1.4.0> [--listen <address:port, default 127.0.0.1:8085>]
   or: zk-sidecar --key <programVK>:<rootC>:<release>[@<from>..<until>] [--key ... up to 8 in all] [--listen <address:port>]
   (a release is 1.4.0, 1.4.0-stark or 1.4.0-fold+<foldRoot>; 1.3.1 and 1.3.2 are PLONK only)
   proof store (optional): [--proof-store <dir> --proof-store-cap <bytes>] [--proof-put-listen <private ip:port> --proof-put-token-file <path> [--serve-proofs] [--proof-put-rate-per-minute <n, default 60>]] [--proof-source <https url with {sha}> ...] [--proof-fetch-budget-ms <default 3000>] [--proof-retention-after-checkpoint <default 24h>]
   or: zk-sidecar proof-facts <proof file> --key <programVK>:<rootC>:<release>[@<from>..<until>] [--key ...]";

fn key(value: Option<String>) -> Result<[u8; 32], String> {
    value
        .as_deref()
        .and_then(|v| unhex(v.strip_prefix("0x").unwrap_or(v)))
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| USAGE.to_string())
}

/// `proof-facts <file> --key ...`: what the proof file states, under the listed keys.
fn proof_facts(mut args: impl Iterator<Item = String>) -> Result<i32, String> {
    let (mut file, mut keys) = (None, Vec::new());
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--key" => keys.push(Key::parse(&args.next().ok_or(USAGE)?)?),
            flag if flag.starts_with("--") => return Err(USAGE.to_string()),
            _ if file.is_none() => file = Some(arg),
            _ => return Err(USAGE.to_string()),
        }
    }
    let file = file.ok_or(USAGE)?;
    let bytes = std::fs::read(&file).map_err(|e| format!("cannot read {file}: {e}"))?;
    let answer = zk_sidecar::proof_facts(&Config::with_keys(keys)?, &bytes);
    println!("{answer}");
    Ok(i32::from(!answer.starts_with("ok ")))
}

fn run() -> Result<(), String> {
    let (mut program_vk, mut root_c, mut listen) = (None, None, "127.0.0.1:8085".to_string());
    let mut release: Option<Release> = None;
    let mut keys = Vec::new();
    let mut proofs = ProofSettings::default();
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().map(String::as_str) == Some("proof-facts") {
        args.next();
        std::process::exit(proof_facts(args)?);
    }
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--program-vk" => program_vk = args.next(),
            "--root-c" => root_c = args.next(),
            "--zisk-release" => {
                let given = args.next().ok_or(USAGE)?;
                release = Some(Release::parse(&given).ok_or_else(|| {
                    format!("{given} is not a ZisK release this sidecar knows ({KNOWN_RELEASES})")
                })?);
            }
            "--key" => keys.push(Key::parse(&args.next().ok_or(USAGE)?)?),
            "--listen" => listen = args.next().ok_or(USAGE)?,
            other => {
                if !proofs.flag(other, &mut args)? {
                    return Err(USAGE.to_string());
                }
            }
        }
    }
    let cfg = if keys.is_empty() {
        let release = release.ok_or_else(|| {
            format!("--zisk-release is required ({KNOWN_RELEASES}); there is no default release")
        })?;
        Config::for_release(key(program_vk)?, key(root_c)?, release)
    } else {
        if program_vk.is_some() || root_c.is_some() || release.is_some() {
            return Err(
                "--key cannot be mixed with --program-vk, --root-c or --zisk-release".to_string(),
            );
        }
        Config::with_keys(keys)?
    };
    proofs.validate(&listen)?;
    let server =
        tiny_http::Server::http(&listen).map_err(|e| format!("cannot listen on {listen}: {e}"))?;
    let started = if proofs.any() {
        Some(proofs.start(&listen)?)
    } else {
        None
    };
    match cfg.keys()[..] {
        [one] => eprintln!("listening on {listen}, ZisK {}", one.release.name()),
        _ => {
            let listed: Vec<String> = cfg
                .keys()
                .iter()
                .map(|k| {
                    let blocks = match (k.first_block, k.until_block) {
                        (0, None) => String::new(),
                        (f, u) => format!(
                            ", blocks {f}..{}",
                            u.map(|u| u.to_string()).unwrap_or_default()
                        ),
                    };
                    let kind = match k.kind {
                        Kind::Plonk => "",
                        Kind::Stark => " STARK",
                        Kind::Fold { .. } => " fold",
                    };
                    format!(
                        "{} (ZisK {}{kind}{blocks})",
                        zk_sidecar::hex(&k.program_vk),
                        k.release.name()
                    )
                })
                .collect();
            eprintln!("listening on {listen}, keys: {}", listed.join(", "));
        }
    }
    match started {
        None => http::serve(server, cfg),
        Some(started) => {
            match (started.put, proofs.put_listen()) {
                (Some((put_server, routes)), Some(addr)) => {
                    eprintln!("proofs: put listener on {addr}");
                    std::thread::spawn(move || zk_sidecar::put::serve(put_server, routes));
                }
                _ => eprintln!("proofs: no put listener"),
            }
            let store = Arc::clone(started.source.store());
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(60));
                store.sweep();
            });
            http::serve_with(server, cfg, started.source);
        }
    }
    Ok(())
}

fn main() {
    if let Err(message) = run() {
        eprintln!("{message}");
        std::process::exit(2);
    }
}
