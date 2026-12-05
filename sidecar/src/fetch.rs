// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The fetch of a proof by its SHA-256 from the sources in the settings (`--proof-source`).
//!
//! A source is a URL template with `{sha}` (the 64 hex digits of the hash) and, if wanted,
//! `{sha2}` (the first two of them), such as `https://<base>/leaf/{sha2}/{sha}`. The sources are
//! tried in order, and the whole fetch has one budget (`--proof-fetch-budget-ms`, 3 s), so a slow
//! source costs the call the rest of its budget and no more. Only `https://` templates are
//! accepted, an answer is at most [`MAX_PROOF_BYTES`] (1 MiB) and must hash to the SHA-256 asked
//! for, and a redirect is not followed. A source needs no trust: the hash fixes the bytes, so the
//! most a bad source can do is waste the budget.
//!
//! The HTTP client is behind the `fetch` feature (the crate `ureq` with rustls), and is not part
//! of any wasm32 build. Without it the fetch runs over a [`Transport`] the caller supplies.

use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::{hex, MAX_PROOF_BYTES};

/// The default of `--proof-fetch-budget-ms`.
pub const DEFAULT_BUDGET: Duration = Duration::from_millis(3000);

/// One `--proof-source`: an `https://` URL with `{sha}` (and optionally `{sha2}`) in its path or
/// query, never in the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template(String);

impl Template {
    /// Reads a template, and refuses anything that is not an `https://` URL with a host and no
    /// credentials, with `{sha}` after the host, and no other `{...}`.
    pub fn parse(text: &str) -> Result<Template, String> {
        Template::parse_scheme(text, false)
    }

    /// As `parse`, and `http://` too: for the tests, which fetch from a server on this machine.
    #[cfg(feature = "test-proof-check")]
    pub fn parse_for_tests(text: &str) -> Result<Template, String> {
        Template::parse_scheme(text, true)
    }

    fn parse_scheme(text: &str, allow_http: bool) -> Result<Template, String> {
        let bad = |why: &str| format!("--proof-source {text:?}: {why}");
        let rest = match text.strip_prefix("https://") {
            Some(rest) => rest,
            None if allow_http && text.starts_with("http://") => &text["http://".len()..],
            None => return Err(bad("only https:// sources are accepted")),
        };
        if text.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(bad("it has white space or a control character"));
        }
        let (authority, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
        if authority.is_empty() {
            return Err(bad("it has no host"));
        }
        if authority.contains('@') {
            return Err(bad("it has credentials in it"));
        }
        if authority.contains(['{', '}']) {
            return Err(bad("{sha} and {sha2} belong in the path, not the host"));
        }
        if path.contains('#') {
            return Err(bad("it has a fragment"));
        }
        let mut rest = path;
        let mut has_sha = false;
        while let Some(open) = rest.find(['{', '}']) {
            let tail = &rest[open..];
            if let Some(after) = tail.strip_prefix("{sha}") {
                has_sha = true;
                rest = after;
            } else if let Some(after) = tail.strip_prefix("{sha2}") {
                rest = after;
            } else {
                return Err(bad("the only placeholders are {sha} and {sha2}"));
            }
        }
        if !has_sha {
            return Err(bad("it has no {sha}"));
        }
        Ok(Template(text.to_string()))
    }

    /// The URL for the proof with this SHA-256.
    pub fn url(&self, sha: &[u8; 32]) -> String {
        let sha = hex(sha);
        self.0.replace("{sha2}", &sha[..2]).replace("{sha}", &sha)
    }
}

/// What the fetch reads a URL with.
pub trait Transport: Send + Sync {
    /// The body of a `200` answer, or an error for anything else: another status, a redirect, a
    /// body over `cap` bytes, an error on the wire, or no answer within `timeout` in all (from
    /// the start of the call to the last byte).
    fn get(&self, url: &str, timeout: Duration, cap: usize) -> Result<Vec<u8>, String>;
}

/// The sources of the settings, tried in order within one budget.
pub struct Fetcher {
    sources: Vec<Template>,
    budget: Duration,
    transport: Box<dyn Transport>,
}

impl Fetcher {
    /// A fetch over `sources`, with `budget` for the whole of one fetch.
    pub fn new(sources: Vec<Template>, budget: Duration, transport: Box<dyn Transport>) -> Fetcher {
        Fetcher {
            sources,
            budget,
            transport,
        }
    }

    /// The bytes whose SHA-256 is `sha`, from the first source that has them, or `None` when no
    /// source does within the budget. What a source hands over is checked here, so the bytes
    /// returned are always the ones the hash names.
    pub fn fetch(&self, sha: &[u8; 32]) -> Option<Vec<u8>> {
        let start = Instant::now();
        for source in &self.sources {
            let left = self
                .budget
                .checked_sub(start.elapsed())
                .filter(|left| !left.is_zero())?;
            if let Ok(bytes) = self.transport.get(&source.url(sha), left, MAX_PROOF_BYTES) {
                if !bytes.is_empty()
                    && bytes.len() <= MAX_PROOF_BYTES
                    && Sha256::digest(&bytes)[..] == sha[..]
                {
                    return Some(bytes);
                }
            }
        }
        None
    }
}

/// The HTTPS client: `ureq` with rustls and the Mozilla root list. It follows no redirect, takes
/// no proxy from the environment, decodes no content encoding, and counts the timeout over the
/// whole call.
#[cfg(feature = "fetch")]
pub struct UreqTransport {
    agent: ureq::Agent,
}

#[cfg(feature = "fetch")]
impl UreqTransport {
    /// The client for the program: `https://` URLs only.
    pub fn https() -> UreqTransport {
        UreqTransport::with(true)
    }

    /// The client for the tests, which fetch from a server on this machine over plain HTTP.
    #[cfg(feature = "test-proof-check")]
    pub fn any_scheme_for_tests() -> UreqTransport {
        UreqTransport::with(false)
    }

    fn with(https_only: bool) -> UreqTransport {
        let agent = ureq::Agent::config_builder()
            .https_only(https_only)
            .max_redirects(0)
            .http_status_as_error(false)
            .proxy(None)
            .build()
            .new_agent();
        UreqTransport { agent }
    }
}

#[cfg(feature = "fetch")]
impl Transport for UreqTransport {
    fn get(&self, url: &str, timeout: Duration, cap: usize) -> Result<Vec<u8>, String> {
        let mut answer = self
            .agent
            .get(url)
            .config()
            .timeout_global(Some(timeout))
            .build()
            .call()
            .map_err(|e| e.to_string())?;
        if answer.status().as_u16() != 200 {
            return Err(format!("status {}", answer.status().as_u16()));
        }
        answer
            .body_mut()
            .with_config()
            .limit(cap as u64)
            .read_to_vec()
            .map_err(|e| e.to_string())
    }
}
