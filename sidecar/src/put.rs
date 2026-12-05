// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The put route and the read route of the proof store, on a listener of their own.
//!
//! `PUT /api/v1/proof/<sha256>` with `Authorization: Bearer <token>` and the raw proof as body:
//! the builder's push. `GET /api/v1/proof/<sha256>` (only with `--serve-proofs`) answers the
//! stored bytes, read-only, for a confirmer that pulls from this one. The listener is not the
//! extension-service endpoint (`--listen`, which Canton calls): it has no `verify`, `verify2`,
//! `verify3` or `legs`, and the extension endpoint has no proof route. It is bound only where
//! `--proof-put-listen` says, which must be a private address ([`check_put_listen`]), and with no
//! such flag there is no such listener.
//!
//! Answers of a put, in the order the checks are made: 404 and 405 for another route, 401 for no
//! token or a wrong one, 429 past the rate limit (counted per valid token, so a stranger cannot
//! use it up), 413 for a body over 1 MiB, 400 for a bad hash in the path, an empty body or a body
//! that does not hash to the path (nothing is stored), 507 when the store is full of uncovered
//! proofs, 200 when the proof was already held and 201 when it is stored now.

use std::collections::VecDeque;
use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::fetch::{Fetcher, Template, DEFAULT_BUDGET};
use crate::store::{PutError, Store, StoreConfig, StoreSource, Stored, DEFAULT_RETENTION};
use crate::{unhex, MAX_PROOF_BYTES};

/// The path of a proof, with its hash after it.
const PREFIX: &str = "/api/v1/proof/";

/// The default of `--proof-put-rate-per-minute`.
pub const DEFAULT_RATE: u32 = 60;

/// The shortest bearer token the listener starts with.
const MIN_BEARER_LEN: usize = 16;

/// What a route answers.
#[derive(Debug, PartialEq, Eq)]
pub struct Reply {
    /// The HTTP status.
    pub status: u16,
    /// The body: text, or the proof's bytes for a read.
    pub body: Vec<u8>,
    /// Whether the body is a proof, and not text.
    pub binary: bool,
}

fn text(status: u16, message: &str) -> Reply {
    Reply {
        status,
        body: message.as_bytes().to_vec(),
        binary: false,
    }
}

/// The routes of the put listener over one store.
pub struct PutRoutes {
    store: Arc<Store>,
    bearer_digest: [u8; 32],
    serve_proofs: bool,
    rate: usize,
    window: Duration,
    hits: Mutex<VecDeque<Instant>>,
}

impl PutRoutes {
    /// The routes for `token`, with at most `rate_per_minute` puts a minute, and the read route
    /// on when `serve_proofs`.
    pub fn new(
        store: Arc<Store>,
        bearer: &[u8],
        rate_per_minute: u32,
        serve_proofs: bool,
    ) -> PutRoutes {
        PutRoutes {
            store,
            bearer_digest: Sha256::digest(bearer).into(),
            serve_proofs,
            rate: rate_per_minute as usize,
            window: Duration::from_secs(60),
            hits: Mutex::new(VecDeque::new()),
        }
    }

    /// Whether the header carries the token. The two sides are hashed first, so the comparison is
    /// over equal lengths and takes the same time whatever the token is.
    fn authorised(&self, authorization: Option<&str>) -> bool {
        let given = authorization
            .and_then(|h| h.split_once(' '))
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
            .map_or("", |(_, token)| token.trim());
        let digest: [u8; 32] = Sha256::digest(given.as_bytes()).into();
        digest
            .iter()
            .zip(&self.bearer_digest)
            .fold(0u8, |diff, (a, b)| diff | (a ^ b))
            == 0
    }

    /// Counts a put at `now` and says whether it is within the rate.
    fn within_rate(&self, now: Instant) -> bool {
        let mut hits = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        while hits
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= self.window)
        {
            hits.pop_front();
        }
        if hits.len() >= self.rate {
            return false;
        }
        hits.push_back(now);
        true
    }

    /// Answers a request. `body` is read only after the token and the rate are checked, and at
    /// most 1 MiB and a byte of it.
    pub fn handle(
        &self,
        method: &str,
        url: &str,
        authorization: Option<&str>,
        content_length: Option<u64>,
        body: &mut dyn Read,
        now: Instant,
    ) -> Reply {
        let path = url.split(['?', '#']).next().unwrap_or("");
        let Some(name) = path.strip_prefix(PREFIX) else {
            return text(404, "not found");
        };
        match method {
            "PUT" => {}
            "GET" if self.serve_proofs => return self.read(name),
            "GET" => return text(404, "not found"),
            _ => return text(405, "method not allowed"),
        }
        if !self.authorised(authorization) {
            return text(401, "unauthorised");
        }
        if !self.within_rate(now) {
            return text(429, "too many puts");
        }
        if content_length.is_some_and(|n| n > MAX_PROOF_BYTES as u64) {
            return text(413, "the body is over 1 MiB");
        }
        let Some(sha) = parse_sha(name) else {
            return text(400, "the hash in the path is not 64 lowercase hex digits");
        };
        let mut bytes = Vec::new();
        if body
            .take(MAX_PROOF_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .is_err()
        {
            return text(400, "the body could not be read");
        }
        match self.store.put(&sha, &bytes) {
            Ok(Stored::New) => text(201, "stored"),
            Ok(Stored::Held) => text(200, "already held"),
            Err(PutError::BadSize) if bytes.len() > MAX_PROOF_BYTES => {
                text(413, "the body is over 1 MiB")
            }
            Err(PutError::BadSize) => text(400, "the body is empty"),
            Err(PutError::HashMismatch) => text(400, "the body does not hash to the path"),
            Err(PutError::Full) => text(507, "the store is full of uncovered proofs"),
            Err(PutError::Io(_)) => text(500, "the proof could not be stored"),
        }
    }

    fn read(&self, name: &str) -> Reply {
        let Some(sha) = parse_sha(name) else {
            return text(400, "the hash in the path is not 64 lowercase hex digits");
        };
        match self.store.get(&sha) {
            Some(body) => Reply {
                status: 200,
                body,
                binary: true,
            },
            None => text(404, "not found"),
        }
    }
}

fn parse_sha(name: &str) -> Option<[u8; 32]> {
    unhex(name)?.try_into().ok()
}

/// Answers requests on `server`, each on its own thread, for as long as the server runs.
pub fn serve(server: tiny_http::Server, routes: Arc<PutRoutes>) {
    for mut request in server.incoming_requests() {
        let routes = Arc::clone(&routes);
        std::thread::spawn(move || {
            let authorization = request
                .headers()
                .iter()
                .find(|h| h.field.equiv("Authorization"))
                .map(|h| h.value.to_string());
            let length = request.body_length().map(|n| n as u64);
            let (method, url) = (
                request.method().as_str().to_string(),
                request.url().to_string(),
            );
            let reply = routes.handle(
                &method,
                &url,
                authorization.as_deref(),
                length,
                request.as_reader(),
                Instant::now(),
            );
            let type_ = if reply.binary {
                "application/octet-stream"
            } else {
                "text/plain"
            };
            let header =
                tiny_http::Header::from_bytes(&b"Content-Type"[..], type_.as_bytes()).unwrap();
            let _ = request.respond(
                tiny_http::Response::from_data(reply.body)
                    .with_status_code(reply.status)
                    .with_header(header),
            );
        });
    }
}

/// Whether an address is one a private network uses: loopback, the private ranges, link-local,
/// the shared range of carrier-grade NAT (100.64.0.0/10), and the IPv6 unique-local range.
fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            !v4.is_unspecified()
                && (v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || (o[0] == 100 && (o[1] & 0xc0) == 0x40))
        }
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => is_private(IpAddr::V4(v4)),
            None => {
                !v6.is_unspecified()
                    && (v6.is_loopback()
                        || (v6.segments()[0] & 0xfe00) == 0xfc00
                        || (v6.segments()[0] & 0xffc0) == 0xfe80)
            }
        },
    }
}

/// Reads `--proof-put-listen`: an IP address and a port, which must be a private address (never
/// `0.0.0.0` or `::`, which take every interface) and not the extension endpoint's own.
pub fn check_put_listen(value: &str, extension: &str) -> Result<SocketAddr, String> {
    let addr: SocketAddr = value
        .parse()
        .map_err(|_| format!("--proof-put-listen {value:?} is not <ip address>:<port>"))?;
    if !is_private(addr.ip()) {
        return Err(format!(
            "--proof-put-listen {value:?} is not a private address (loopback, 10/8, 172.16/12, 192.168/16, 100.64/10, link-local, fc00::/7); the put listener is never public"
        ));
    }
    if let Ok(ext) = extension.parse::<SocketAddr>() {
        let same_host = ext.ip() == addr.ip() || ext.ip() == IpAddr::V4(Ipv4Addr::UNSPECIFIED);
        // Port 0 is "any free port": two of them are two ports.
        if same_host && ext.port() == addr.port() && addr.port() != 0 {
            return Err(format!(
                "--proof-put-listen {value:?} is the extension endpoint (--listen): the put listener is a listener of its own"
            ));
        }
    }
    Ok(addr)
}

/// A length of time as `90`, `90s`, `15m`, `24h` or `2d`.
pub fn parse_duration(text: &str) -> Option<Duration> {
    let (digits, unit) = match text.char_indices().find(|(_, c)| !c.is_ascii_digit()) {
        Some((i, _)) => text.split_at(i),
        None => (text, "s"),
    };
    let n: u64 = digits.parse().ok()?;
    let secs = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86400,
        _ => return None,
    };
    n.checked_mul(secs).map(Duration::from_secs)
}

/// The proof flags of the command line, as given.
#[derive(Clone, Debug)]
pub struct ProofSettings {
    put_listen: Option<String>,
    store: Option<PathBuf>,
    cap: Option<u64>,
    token_file: Option<PathBuf>,
    budget: Duration,
    retention: Duration,
    sources: Vec<String>,
    serve_proofs: bool,
    rate: u32,
    /// Which of the three tuning flags were given, so that one given alone, or for a part that
    /// is not running, is refused and not ignored.
    given_rate: bool,
    given_budget: bool,
    given_retention: bool,
}

impl Default for ProofSettings {
    fn default() -> ProofSettings {
        ProofSettings {
            put_listen: None,
            store: None,
            cap: None,
            token_file: None,
            budget: DEFAULT_BUDGET,
            retention: DEFAULT_RETENTION,
            sources: Vec::new(),
            serve_proofs: false,
            rate: DEFAULT_RATE,
            given_rate: false,
            given_budget: false,
            given_retention: false,
        }
    }
}

/// What the settings start: the source for `verify3`, and the put listener when there is one.
pub struct Proofs {
    /// What `verify3` reads proofs from.
    pub source: Arc<StoreSource>,
    /// The put listener's server and routes, or none.
    pub put: Option<(tiny_http::Server, Arc<PutRoutes>)>,
}

impl ProofSettings {
    /// Takes the flag `flag` and its value from `args` if it is a proof flag. Returns whether it
    /// was one.
    pub fn flag(
        &mut self,
        flag: &str,
        args: &mut impl Iterator<Item = String>,
    ) -> Result<bool, String> {
        let mut value = || args.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag {
            "--proof-put-listen" => self.put_listen = Some(value()?),
            "--proof-store" => self.store = Some(PathBuf::from(value()?)),
            "--proof-store-cap" => {
                let v = value()?;
                let cap: u64 = v
                    .parse()
                    .ok()
                    .filter(|c| *c >= MAX_PROOF_BYTES as u64)
                    .ok_or_else(|| {
                        format!(
                            "--proof-store-cap {v:?} is not a number of bytes of at least 1048576"
                        )
                    })?;
                self.cap = Some(cap);
            }
            "--proof-put-token-file" => self.token_file = Some(PathBuf::from(value()?)),
            "--proof-fetch-budget-ms" => {
                let v = value()?;
                let ms: u64 = v.parse().ok().filter(|m| *m > 0).ok_or_else(|| {
                    format!("--proof-fetch-budget-ms {v:?} is not a number of milliseconds above 0")
                })?;
                self.budget = Duration::from_millis(ms);
                self.given_budget = true;
            }
            "--proof-retention-after-checkpoint" => {
                let v = value()?;
                self.retention = parse_duration(&v).ok_or_else(|| {
                    format!("--proof-retention-after-checkpoint {v:?} is not a length of time such as 24h, 90m or 3600s")
                })?;
                self.given_retention = true;
            }
            "--proof-source" => {
                let v = value()?;
                Template::parse(&v)?;
                self.sources.push(v);
            }
            "--serve-proofs" => self.serve_proofs = true,
            "--proof-put-rate-per-minute" => {
                let v = value()?;
                self.rate = v.parse().ok().filter(|r| *r > 0).ok_or_else(|| {
                    format!("--proof-put-rate-per-minute {v:?} is not a number above 0")
                })?;
                self.given_rate = true;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Whether any proof flag was given. With none, the program runs as before: `verify3` finds
    /// no proof, and there is no store and no put listener.
    pub fn any(&self) -> bool {
        self.put_listen.is_some()
            || self.store.is_some()
            || self.cap.is_some()
            || self.token_file.is_some()
            || !self.sources.is_empty()
            || self.serve_proofs
            || self.given_rate
            || self.given_budget
            || self.given_retention
    }

    /// The listener's address, as given.
    pub fn put_listen(&self) -> Option<&str> {
        self.put_listen.as_deref()
    }

    /// Checks the flags against each other, before anything is opened or bound.
    pub fn validate(&self, extension_listen: &str) -> Result<(), String> {
        if !self.any() {
            return Ok(());
        }
        if self.store.is_none() || self.cap.is_none() {
            return Err("the proof flags need --proof-store and --proof-store-cap".into());
        }
        if self.put_listen.is_none() && self.sources.is_empty() {
            return Err(
                "--proof-store needs --proof-put-listen or at least one --proof-source".into(),
            );
        }
        if self.given_budget && self.sources.is_empty() {
            return Err("--proof-fetch-budget-ms does nothing without --proof-source".into());
        }
        if self.given_rate && self.put_listen.is_none() {
            return Err(
                "--proof-put-rate-per-minute does nothing without --proof-put-listen".into(),
            );
        }
        match &self.put_listen {
            Some(addr) => {
                check_put_listen(addr, extension_listen)?;
                if self.token_file.is_none() {
                    return Err("--proof-put-listen needs --proof-put-token-file".into());
                }
            }
            None => {
                if self.token_file.is_some() {
                    return Err(
                        "--proof-put-token-file does nothing without --proof-put-listen".into(),
                    );
                }
                if self.serve_proofs {
                    return Err(
                        "--serve-proofs is served on the put listener: it needs --proof-put-listen"
                            .into(),
                    );
                }
            }
        }
        Ok(())
    }

    /// Opens the store, reads the token and binds the put listener, as the settings say.
    pub fn start(&self, extension_listen: &str) -> Result<Proofs, String> {
        self.validate(extension_listen)?;
        let (Some(dir), Some(cap)) = (&self.store, self.cap) else {
            return Err("the proof flags need --proof-store and --proof-store-cap".into());
        };
        let sources = self
            .sources
            .iter()
            .map(|s| Template::parse(s))
            .collect::<Result<Vec<_>, _>>()?;
        let fetcher = self.fetcher(sources)?;
        let store = Arc::new(Store::open(StoreConfig {
            dir: dir.clone(),
            cap_bytes: cap,
            retention: self.retention,
        })?);
        let source = Arc::new(StoreSource::new(Arc::clone(&store), fetcher));
        let put = match (&self.put_listen, &self.token_file) {
            (Some(addr), Some(token_file)) => {
                let addr = check_put_listen(addr, extension_listen)?;
                let bearer = read_token(token_file)?;
                let server = tiny_http::Server::http(addr)
                    .map_err(|e| format!("cannot listen on {addr} for proofs: {e}"))?;
                let routes = PutRoutes::new(store, &bearer, self.rate, self.serve_proofs);
                Some((server, Arc::new(routes)))
            }
            _ => None,
        };
        Ok(Proofs { source, put })
    }

    #[cfg(feature = "fetch")]
    fn fetcher(&self, sources: Vec<Template>) -> Result<Option<Fetcher>, String> {
        Ok((!sources.is_empty()).then(|| {
            Fetcher::new(
                sources,
                self.budget,
                Box::new(crate::fetch::UreqTransport::https()),
            )
        }))
    }

    /// Without the `fetch` feature there is no HTTPS client, and a source is refused.
    #[cfg(not(feature = "fetch"))]
    fn fetcher(&self, sources: Vec<Template>) -> Result<Option<Fetcher>, String> {
        if sources.is_empty() {
            Ok(None)
        } else {
            Err("this build has no HTTPS client (the `fetch` feature is off): it cannot take --proof-source".into())
        }
    }
}

/// The bearer token in a file: its text without the line end. At least 16 bytes. A file that
/// other users can read gets a warning.
fn read_token(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let raw =
        std::fs::read(path).map_err(|e| format!("cannot read the token file {path:?}: {e}"))?;
    let bearer = raw.trim_ascii_end();
    if bearer.len() < MIN_BEARER_LEN {
        return Err(format!(
            "the token in {path:?} is shorter than {MIN_BEARER_LEN} bytes"
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o077 != 0) {
            eprintln!(
                "warning: the token file {path:?} can be read by other users; make it mode 0600"
            );
        }
    }
    Ok(bearer.to_vec())
}
