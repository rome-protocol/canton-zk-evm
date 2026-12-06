// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Canton's HTTP contract for an external-call service: `GET /api/v1/version` answers JSON, and
//! `POST /api/v1/external-call` takes the function in the `X-Daml-External-Function-Id` header and
//! the hex of the input line as its body, and answers the hex of the answer line. `verify2`,
//! `verify3` and `verifyFold` are the exceptions on the way in: their body is the input line itself (already hex
//! text), not the hex of it.

use crate::fold::covered_hashes;
use crate::{
    hex, legs, unhex, verify, verify2, verify3, verify_fold, Config, NoSource, ProofSource,
};
use std::io::Read;
use std::sync::Arc;

/// The most a request body may hold (as hex). A block with a few thousand transactions fits.
const MAX_BODY: u64 = 64 << 20;

/// What to answer: the status and the body. `verify3` finds nothing: see `route_with`.
pub fn route(
    cfg: &Config,
    method: &str,
    path: &str,
    function: Option<&str>,
    body: &[u8],
) -> (u16, String) {
    route_with(cfg, &NoSource, method, path, function, body)
}

/// What to answer: the status and the body, with `source` where `verify3` finds its proofs.
pub fn route_with(
    cfg: &Config,
    source: &dyn ProofSource,
    method: &str,
    path: &str,
    function: Option<&str>,
    body: &[u8],
) -> (u16, String) {
    match (method, path) {
        ("GET", "/api/v1/version") => (
            200,
            format!(
                r#"{{"application":"canton-zk-evm-sidecar","version":"{}"}}"#,
                env!("CARGO_PKG_VERSION")
            ),
        ),
        ("POST", "/api/v1/external-call")
            if matches!(function, Some("verify2" | "verify3" | "verifyFold")) =>
        {
            match std::str::from_utf8(body) {
                Ok(line) if function == Some("verify3") => {
                    let answer = verify3(cfg, source, line);
                    note_verified(source, line, &answer);
                    (200, hex(answer.as_bytes()))
                }
                Ok(line) if function == Some("verifyFold") => {
                    let answer = verify_fold(cfg, line);
                    let covered = covered_hashes(line, &answer);
                    if !covered.is_empty() {
                        source.covered(&covered);
                    }
                    (200, hex(answer.as_bytes()))
                }
                Ok(line) => (200, hex(verify2(cfg, line).as_bytes())),
                Err(_) => (400, "the body is not text".into()),
            }
        }
        ("POST", "/api/v1/external-call") => {
            let line = std::str::from_utf8(body)
                .ok()
                .and_then(unhex)
                .and_then(|b| String::from_utf8(b).ok());
            match (function, line) {
                (_, None) => (
                    400,
                    "the body is not the lowercase hex of a line of text".into(),
                ),
                (Some("verify"), Some(line)) => (200, hex(verify(cfg, &line).as_bytes())),
                (Some("legs"), Some(line)) => (200, hex(legs(&line).as_bytes())),
                _ => (
                    400,
                    "the function is not verify, verify2, verify3, verifyFold or legs".into(),
                ),
            }
        }
        (_, "/api/v1/version" | "/api/v1/external-call") => (405, "method not allowed".into()),
        _ => (404, "not found".into()),
    }
}

/// Tells `source` which block a proof proved, when `verify3` answered `ok` for it: the answer's
/// block hash and the proof hash that opens the line's body. The answer is already made and is
/// not read again.
fn note_verified(source: &dyn ProofSource, line: &str, answer: &str) {
    let hash = |s: Option<&str>| s.and_then(unhex).and_then(|b| <[u8; 32]>::try_from(b).ok());
    let mut fields = answer.split(' ');
    if fields.next() != Some("ok") {
        return;
    }
    let block = hash(fields.nth(2));
    // `H` (64 characters) and then `B`, which opens with the proof's SHA-256.
    let sha = hash(line.get(64..128));
    if let (Some(sha), Some(block)) = (sha, block) {
        source.verified(&sha, &block);
    }
}

/// Answers requests, each on its own thread, for as long as the server runs. `verify3` finds no
/// proof: see `serve_with`.
pub fn serve(server: tiny_http::Server, cfg: Config) {
    serve_with(server, cfg, Arc::new(NoSource));
}

/// Answers requests, each on its own thread, for as long as the server runs, with `source` where
/// `verify3` finds its proofs.
pub fn serve_with(
    server: tiny_http::Server,
    cfg: Config,
    source: Arc<dyn ProofSource + Send + Sync>,
) {
    let cfg = Arc::new(cfg);
    for mut request in server.incoming_requests() {
        let cfg = Arc::clone(&cfg);
        let source = Arc::clone(&source);
        std::thread::spawn(move || {
            let function = request
                .headers()
                .iter()
                .find(|h| h.field.equiv("X-Daml-External-Function-Id"))
                .map(|h| h.value.to_string());
            let mut body = Vec::new();
            let read = request
                .as_reader()
                .take(MAX_BODY + 1)
                .read_to_end(&mut body);
            let (status, text) = match read {
                Ok(_) if body.len() as u64 <= MAX_BODY => route_with(
                    &cfg,
                    source.as_ref(),
                    request.method().as_str(),
                    request.url(),
                    function.as_deref(),
                    &body,
                ),
                _ => (400, "the body could not be read or is too large".into()),
            };
            let type_ = if text.starts_with('{') {
                "application/json"
            } else {
                "text/plain"
            };
            let header =
                tiny_http::Header::from_bytes(&b"Content-Type"[..], type_.as_bytes()).unwrap();
            let _ = request.respond(
                tiny_http::Response::from_string(text)
                    .with_status_code(status)
                    .with_header(header),
            );
        });
    }
}
