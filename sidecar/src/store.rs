// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The sidecar's proof store: what it has checked or been given, kept on disk by SHA-256.
//!
//! One file per proof, `<dir>/<sha256>.proof`, written whole and renamed into place, so a reader
//! sees all of a proof or none of it. A small `<sha256>.meta` beside it keeps the block hash the
//! proof was checked for and the time a checkpoint covered it, so both survive a restart. The
//! store has a size cap (`--proof-store-cap`):
//!
//! - **An uncovered proof is never evicted.** A proof is covered once a `verifyFold` answer `ok`
//!   for a window holding its block has been noted ([`Store::mark_covered`], the call `verifyFold` makes). Only
//!   covered proofs are removed: those past the retention margin by [`Store::sweep`], and, when a
//!   put needs the room, the oldest covered ones first.
//! - **At the cap with only uncovered proofs, nothing new is stored.** [`Store::put`] says
//!   [`PutError::Full`] and raises the alarm, and keeps the bytes of the refused proof in a small
//!   holding area in memory ([`OVERFLOW_PROOFS`] proofs, the oldest let go first); [`StoreSource`]
//!   reads it after the store and before any fetch, so the check still runs and a block is never
//!   refused for disk, with or without a `--proof-source`.
//! - The store keeps an index from block hash to proof hash, filled when `verify3` answers `ok`
//!   ([`ProofSource::verified`]). Marking a block covered reads it; no answer does.
//!
//! The store trusts nothing it is given: a put and a read both check the SHA-256 of the bytes
//! against the name.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::fetch::Fetcher;
use crate::{hex, unhex, ProofSource, MAX_PROOF_BYTES};

/// How many proofs the holding area keeps in memory for puts the full store refused (at most
/// 1 MiB each, so under 16 MiB).
pub const OVERFLOW_PROOFS: usize = 16;

/// The default of `--proof-retention-after-checkpoint`: 24 hours.
pub const DEFAULT_RETENTION: Duration = Duration::from_secs(24 * 3600);

/// What the store calls when it cannot do what it should (a full store, a file it cannot write).
pub type Alarm = Arc<dyn Fn(&str) + Send + Sync>;

/// Seconds since the Unix epoch.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// The alarm of the program: one line on stderr, at most once a minute.
pub fn stderr_alarm() -> Alarm {
    let last = Mutex::new(None::<std::time::Instant>);
    Arc::new(move |message| {
        let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
            *last = Some(std::time::Instant::now());
            eprintln!("ALARM proof store: {message}");
        }
    })
}

/// The real clock.
pub fn system_clock() -> Clock {
    Arc::new(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    })
}

/// Where the store lives, how big it may grow, and how long a covered proof stays.
#[derive(Clone, Debug)]
pub struct StoreConfig {
    /// The folder of the files.
    pub dir: PathBuf,
    /// The most bytes of proofs the store holds.
    pub cap_bytes: u64,
    /// How long after a covering checkpoint a proof is kept.
    pub retention: Duration,
}

/// A put that succeeded.
#[derive(Debug, PartialEq, Eq)]
pub enum Stored {
    /// The proof was not held and now is.
    New,
    /// The proof was already held; nothing changed.
    Held,
}

/// A put that did not.
#[derive(Debug, PartialEq, Eq)]
pub enum PutError {
    /// More than 1 MiB, or nothing at all.
    BadSize,
    /// The bytes do not hash to the name.
    HashMismatch,
    /// No room, and nothing covered to make room from. The alarm was raised.
    Full,
    /// The disk refused.
    Io(String),
}

/// What the store holds, for the alarm and for the tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stats {
    /// Proofs held.
    pub held: usize,
    /// Of those, covered by a checkpoint.
    pub covered: usize,
    /// Bytes held.
    pub used: u64,
    /// The cap.
    pub cap: u64,
}

struct Entry {
    size: u64,
    /// The block hash the proof was checked for.
    block: Option<[u8; 32]>,
    /// When a checkpoint was noted to cover it.
    covered_at: Option<u64>,
    /// Order of arrival, to take the oldest first among equals.
    seq: u64,
}

#[derive(Default)]
struct Inner {
    entries: HashMap<[u8; 32], Entry>,
    by_block: HashMap<[u8; 32], Vec<[u8; 32]>>,
    used: u64,
    seq: u64,
    /// Proofs a full store refused, newest last; never on disk.
    overflow: VecDeque<([u8; 32], Vec<u8>)>,
}

/// The store. Safe to share between threads.
pub struct Store {
    cfg: StoreConfig,
    inner: Mutex<Inner>,
    alarm: Alarm,
    clock: Clock,
}

fn proof_path(dir: &Path, sha: &[u8; 32]) -> PathBuf {
    dir.join(format!("{}.proof", hex(sha)))
}

fn meta_path(dir: &Path, sha: &[u8; 32]) -> PathBuf {
    dir.join(format!("{}.meta", hex(sha)))
}

/// `<64 lowercase hex>` before the extension, as bytes.
fn sha_of_name(name: &str, extension: &str) -> Option<[u8; 32]> {
    unhex(name.strip_suffix(extension)?)?.try_into().ok()
}

impl Store {
    /// Opens the store in `cfg.dir` (made if it is not there), with the real clock and the alarm
    /// of the program.
    pub fn open(cfg: StoreConfig) -> Result<Store, String> {
        Store::open_with(cfg, system_clock(), stderr_alarm())
    }

    /// Opens the store with a clock and an alarm of the caller's.
    pub fn open_with(cfg: StoreConfig, clock: Clock, alarm: Alarm) -> Result<Store, String> {
        let dir = &cfg.dir;
        fs::create_dir_all(dir).map_err(|e| format!("cannot use the proof store {dir:?}: {e}"))?;
        let mut found = Vec::new();
        let listing = fs::read_dir(dir).map_err(|e| format!("cannot read {dir:?}: {e}"))?;
        for item in listing.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            let path = item.path();
            if name.ends_with(".tmp") {
                // A put that did not finish.
                let _ = fs::remove_file(&path);
            } else if let Some(sha) = sha_of_name(&name, ".proof") {
                let Ok(meta) = item.metadata() else { continue };
                if meta.len() == 0 || meta.len() > MAX_PROOF_BYTES as u64 {
                    continue;
                }
                let modified = meta.modified().unwrap_or(UNIX_EPOCH);
                found.push((modified, sha, meta.len()));
            }
        }
        found.sort();
        let mut inner = Inner::default();
        for (_, sha, size) in found {
            let (block, covered_at) = read_meta(&meta_path(dir, &sha));
            inner.seq += 1;
            inner.used += size;
            if let Some(b) = block {
                inner.by_block.entry(b).or_default().push(sha);
            }
            inner.entries.insert(
                sha,
                Entry {
                    size,
                    block,
                    covered_at,
                    seq: inner.seq,
                },
            );
        }
        // A `.meta` whose proof is gone is of no use.
        if let Ok(listing) = fs::read_dir(dir) {
            for item in listing.flatten() {
                let name = item.file_name().to_string_lossy().into_owned();
                if let Some(sha) = sha_of_name(&name, ".meta") {
                    if !inner.entries.contains_key(&sha) {
                        let _ = fs::remove_file(item.path());
                    }
                }
            }
        }
        Ok(Store {
            cfg,
            inner: Mutex::new(inner),
            alarm,
            clock,
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn alarm(&self, message: &str) {
        (self.alarm)(message);
    }

    /// Stores `bytes` under `sha` if their SHA-256 is `sha`. Nothing is written otherwise.
    pub fn put(&self, sha: &[u8; 32], bytes: &[u8]) -> Result<Stored, PutError> {
        if bytes.is_empty() || bytes.len() > MAX_PROOF_BYTES {
            return Err(PutError::BadSize);
        }
        if Sha256::digest(bytes)[..] != sha[..] {
            return Err(PutError::HashMismatch);
        }
        let size = bytes.len() as u64;
        let mut inner = self.lock();
        if inner.entries.contains_key(sha) {
            return Ok(Stored::Held);
        }
        if inner.used + size > self.cfg.cap_bytes && !self.make_room(&mut inner, size) {
            self.alarm(&format!(
                "full of uncovered proofs ({} of {} bytes, {} held): not storing the new one, still checking from memory",
                inner.used,
                self.cfg.cap_bytes,
                inner.entries.len()
            ));
            inner.overflow.retain(|(held, _)| held != sha);
            if inner.overflow.len() >= OVERFLOW_PROOFS {
                inner.overflow.pop_front();
            }
            inner.overflow.push_back((*sha, bytes.to_vec()));
            return Err(PutError::Full);
        }
        let io = |e: std::io::Error| PutError::Io(e.to_string());
        let tmp = self.cfg.dir.join(format!("{}.tmp", hex(sha)));
        let written = fs::File::create(&tmp).and_then(|mut f| {
            f.write_all(bytes)?;
            f.sync_all()
        });
        if let Err(e) = written.and_then(|()| fs::rename(&tmp, proof_path(&self.cfg.dir, sha))) {
            let _ = fs::remove_file(&tmp);
            self.alarm(&format!("cannot write a proof: {e}"));
            return Err(io(e));
        }
        inner.overflow.retain(|(held, _)| held != sha);
        inner.seq += 1;
        let seq = inner.seq;
        inner.used += size;
        inner.entries.insert(
            *sha,
            Entry {
                size,
                block: None,
                covered_at: None,
                seq,
            },
        );
        Ok(Stored::New)
    }

    /// Frees `need` bytes by removing covered proofs, the oldest covered first, and says whether
    /// it could. When it cannot, nothing is removed.
    fn make_room(&self, inner: &mut Inner, need: u64) -> bool {
        let free = self.cfg.cap_bytes.saturating_sub(inner.used);
        let mut covered: Vec<([u8; 32], u64, u64, u64)> = inner
            .entries
            .iter()
            .filter_map(|(sha, e)| e.covered_at.map(|at| (*sha, at, e.seq, e.size)))
            .collect();
        if free + covered.iter().map(|c| c.3).sum::<u64>() < need {
            return false;
        }
        covered.sort_by_key(|c| (c.1, c.2));
        let mut free = free;
        for (sha, ..) in covered {
            if free >= need {
                break;
            }
            free += self.remove(inner, &sha);
        }
        // A delete the disk refused frees nothing, so the room may still be short.
        free >= need
    }

    /// Removes a proof and its record, and returns the bytes freed. When the disk will not delete
    /// the file, the proof stays held and counted (it still takes the room), the alarm is raised,
    /// and nothing is freed.
    fn remove(&self, inner: &mut Inner, sha: &[u8; 32]) -> u64 {
        let Some(size) = inner.entries.get(sha).map(|e| e.size) else {
            return 0;
        };
        match fs::remove_file(proof_path(&self.cfg.dir, sha)) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                self.alarm(&format!("cannot delete a proof, kept and counted: {e}"));
                return 0;
            }
        }
        let _ = fs::remove_file(meta_path(&self.cfg.dir, sha));
        let Some(entry) = inner.entries.remove(sha) else {
            return 0;
        };
        if let Some(block) = entry.block {
            if let Some(held) = inner.by_block.get_mut(&block) {
                held.retain(|s| s != sha);
                if held.is_empty() {
                    inner.by_block.remove(&block);
                }
            }
        }
        inner.used -= size;
        size
    }

    /// The proof held under `sha`, read from disk and checked against its name; `None` when it
    /// is not held. A file that is gone, or whose bytes no longer hash to its name, is dropped.
    /// Any other read error (a transient one, such as too many open files) raises the alarm and
    /// leaves the proof held: an uncovered proof is never evicted.
    pub fn get(&self, sha: &[u8; 32]) -> Option<Vec<u8>> {
        let mut inner = self.lock();
        inner.entries.get(sha)?;
        match fs::read(proof_path(&self.cfg.dir, sha)) {
            Ok(bytes) if Sha256::digest(&bytes)[..] == sha[..] => Some(bytes),
            Ok(_) => {
                self.alarm("a stored proof does not match its name: dropped");
                self.remove(&mut inner, sha);
                None
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.alarm("a stored proof is missing: dropped");
                self.remove(&mut inner, sha);
                None
            }
            Err(e) => {
                self.alarm(&format!("cannot read a stored proof, kept: {e}"));
                None
            }
        }
    }

    /// The bytes of a proof the full store refused, from the holding area in memory.
    pub fn held_over(&self, sha: &[u8; 32]) -> Option<Vec<u8>> {
        self.lock()
            .overflow
            .iter()
            .find(|(held, _)| held == sha)
            .map(|(_, bytes)| bytes.clone())
    }

    /// Whether `sha` is held.
    pub fn holds(&self, sha: &[u8; 32]) -> bool {
        self.lock().entries.contains_key(sha)
    }

    /// Records that the held proof `sha` is the proof of the block `block`. It does nothing when
    /// the proof is not held or already has a block.
    pub fn index(&self, sha: &[u8; 32], block: &[u8; 32]) {
        let mut inner = self.lock();
        let Some(entry) = inner.entries.get_mut(sha) else {
            return;
        };
        if entry.block.is_some() {
            return;
        }
        entry.block = Some(*block);
        let covered_at = entry.covered_at;
        inner.by_block.entry(*block).or_default().push(*sha);
        self.write_meta(sha, Some(*block), covered_at);
    }

    /// The proofs held for the block `block`.
    pub fn proofs_of(&self, block: &[u8; 32]) -> Vec<[u8; 32]> {
        self.lock().by_block.get(block).cloned().unwrap_or_default()
    }

    /// Notes that a checkpoint covers these blocks: their held proofs start to age. Returns how
    /// many proofs it marked. It never changes an answer.
    pub fn mark_covered(&self, blocks: &[[u8; 32]]) -> usize {
        let now = (self.clock)();
        let mut inner = self.lock();
        let mut marked = Vec::new();
        for block in blocks {
            for sha in inner.by_block.get(block).cloned().unwrap_or_default() {
                if let Some(entry) = inner.entries.get_mut(&sha) {
                    if entry.covered_at.is_none() {
                        entry.covered_at = Some(now);
                        marked.push((sha, entry.block));
                    }
                }
            }
        }
        for (sha, block) in &marked {
            self.write_meta(sha, *block, Some(now));
        }
        marked.len()
    }

    /// Removes the covered proofs whose retention margin has passed. Returns how many it removed.
    pub fn sweep(&self) -> usize {
        let now = (self.clock)();
        let margin = self.cfg.retention.as_secs();
        let mut inner = self.lock();
        let due: Vec<[u8; 32]> = inner
            .entries
            .iter()
            .filter(|(_, e)| {
                e.covered_at
                    .is_some_and(|at| at.saturating_add(margin) <= now)
            })
            .map(|(sha, _)| *sha)
            .collect();
        due.iter()
            .filter(|sha| self.remove(&mut inner, sha) > 0)
            .count()
    }

    /// What the store holds.
    pub fn stats(&self) -> Stats {
        let inner = self.lock();
        Stats {
            held: inner.entries.len(),
            covered: inner
                .entries
                .values()
                .filter(|e| e.covered_at.is_some())
                .count(),
            used: inner.used,
            cap: self.cfg.cap_bytes,
        }
    }

    fn write_meta(&self, sha: &[u8; 32], block: Option<[u8; 32]>, covered_at: Option<u64>) {
        let mut text = String::new();
        if let Some(b) = block {
            text += &format!("block {}\n", hex(&b));
        }
        if let Some(at) = covered_at {
            text += &format!("covered {at}\n");
        }
        let tmp = self.cfg.dir.join(format!("{}.meta.tmp", hex(sha)));
        let done =
            fs::write(&tmp, text).and_then(|()| fs::rename(&tmp, meta_path(&self.cfg.dir, sha)));
        if let Err(e) = done {
            let _ = fs::remove_file(&tmp);
            self.alarm(&format!("cannot write a proof's record: {e}"));
        }
    }
}

/// The block hash and the covering time of a `.meta` file; what cannot be read is left out, which
/// leaves the proof uncovered (kept).
fn read_meta(path: &Path) -> (Option<[u8; 32]>, Option<u64>) {
    let (mut block, mut covered) = (None, None);
    for line in fs::read_to_string(path).unwrap_or_default().lines() {
        match line.split_once(' ') {
            Some(("block", v)) => block = unhex(v).and_then(|b| b.try_into().ok()),
            Some(("covered", v)) => covered = v.parse().ok(),
            _ => {}
        }
    }
    (block, covered)
}

/// What `verify3` reads proofs from: the store, then the sources of the settings. A proof found
/// at a source is checked against its hash, kept if the store has room, and handed to the check
/// either way.
pub struct StoreSource {
    store: Arc<Store>,
    fetcher: Option<Fetcher>,
}

impl StoreSource {
    /// A source over `store`, falling back to `fetcher` when there is one.
    pub fn new(store: Arc<Store>, fetcher: Option<Fetcher>) -> StoreSource {
        StoreSource { store, fetcher }
    }

    /// The store behind it.
    pub fn store(&self) -> &Arc<Store> {
        &self.store
    }
}

impl ProofSource for StoreSource {
    fn get(&self, sha: &[u8; 32]) -> Option<Vec<u8>> {
        if let Some(bytes) = self.store.get(sha) {
            return Some(bytes);
        }
        if let Some(bytes) = self.store.held_over(sha) {
            // Room may have come since the put was refused: try to keep it now.
            let _ = self.store.put(sha, &bytes);
            return Some(bytes);
        }
        let bytes = self.fetcher.as_ref()?.fetch(sha)?;
        // A full store has raised its alarm; the check goes on from memory.
        let _ = self.store.put(sha, &bytes);
        Some(bytes)
    }

    fn verified(&self, sha: &[u8; 32], block_hash: &[u8; 32]) {
        self.store.index(sha, block_hash);
    }

    fn covered(&self, block_hashes: &[[u8; 32]]) {
        self.store.mark_covered(block_hashes);
    }
}
