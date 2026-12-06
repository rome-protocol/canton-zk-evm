// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The service Canton calls through its external-call extension, one beside each confirming
//! participant. Five functions. `verify` and `verify2` check a proven block whose proof is the
//! wrapped PLONK proof (`verify2` takes it with length prefixes and a hash); `verify3` checks a
//! proven block whose proof is a STARK, which it finds by its SHA-256 (see `source`); `legs` checks
//! that the Canton legs attached to a block are exactly the ones the block recorded in the gateway
//! contract; `verifyFold` checks the folded proof of a window of blocks (`fold`). `verify`,
//! `verify2`, `verifyFold` and `legs` are pure functions of their input line (no state, no network,
//! no clock). `verify3` is the one exception: it reads the proof from a `ProofSource`.
//! The lines and the answers are those of `daml/README.md` (`verify2`, `verify3`, `verifyFold`:
//! see `sidecar/README.md`).

pub mod block;
#[cfg(not(target_arch = "wasm32"))]
pub mod fetch;
pub mod fold;
pub mod http;
#[cfg(not(target_arch = "wasm32"))]
pub mod put;
pub mod rlp;
pub mod source;
pub mod stark;
#[cfg(not(target_arch = "wasm32"))]
pub mod store;
pub mod trie;

pub use fold::verify_fold;
pub use source::{MemorySource, NoSource, ProofSource};
pub use stark::StarkFacts;

use sha2::Sha256;
use sha3::{Digest, Keccak256};

pub(crate) fn keccak(b: &[u8]) -> [u8; 32] {
    Keccak256::digest(b).into()
}

/// Lowercase hex to bytes; `None` for anything else (an odd length, a capital letter).
pub fn unhex(s: &str) -> Option<Vec<u8>> {
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    let s = s.as_bytes();
    s.len().is_multiple_of(2).then_some(())?;
    s.chunks(2)
        .map(|p| Some(digit(p[0])? << 4 | digit(p[1])?))
        .collect()
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The ZisK release a chain's proofs were made with. It picks the verifying key the proof is
/// checked under. There is no default: a deployment names its release (a missing release is an
/// error, not a guess).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Release {
    V1_3_1,
    V1_3_2,
    V1_4_0,
}

impl Release {
    /// A release by its number: `1.3.1`, `1.3.2` or `1.4.0`, with or without the `-alpha` that
    /// ZisK's own tags carry.
    pub fn parse(s: &str) -> Option<Release> {
        match s.strip_suffix("-alpha").unwrap_or(s) {
            "1.3.1" => Some(Release::V1_3_1),
            "1.3.2" => Some(Release::V1_3_2),
            "1.4.0" => Some(Release::V1_4_0),
            _ => None,
        }
    }

    /// The release's number.
    pub fn name(self) -> &'static str {
        match self {
            Release::V1_3_1 => "1.3.1",
            Release::V1_3_2 => "1.3.2",
            Release::V1_4_0 => "1.4.0",
        }
    }

    /// The verifying key of the release's final circuit. 1.3.1 and 1.3.2 share one; 1.4.0 has its own
    /// (our own PLONK setup on ZisK's Poseidon1 key, see `prover/build-plonk-key.sh`).
    pub fn key(self) -> &'static zk_verifier::vk::VerifyingKey {
        match self {
            Release::V1_3_1 => &zk_verifier::vk::ZISK_1_3_1,
            Release::V1_3_2 => &zk_verifier::vk::ZISK_1_3_2,
            Release::V1_4_0 => &zk_verifier::vk::ZISK_1_4_0,
        }
    }

    /// The release for a byte of the WebAssembly interface (0 is 1.3.1, 1 is 1.3.2, 2 is 1.4.0).
    pub fn from_code(code: u8) -> Option<Release> {
        match code {
            0 => Some(Release::V1_3_1),
            1 => Some(Release::V1_3_2),
            2 => Some(Release::V1_4_0),
            _ => None,
        }
    }
}

/// The words a release is named by in the messages: the ones this sidecar knows.
pub const KNOWN_RELEASES: &str = "1.3.1, 1.3.2 or 1.4.0";

/// A proof check: whether the 1,344 bytes verify under the PLONK key of the release.
type ProofCheck = fn(Release, &[u8]) -> Result<bool, zk_verifier::Error>;

/// A proof check for a STARK: the facts a leaf proof states, or the reason it is refused.
type StarkCheck = fn(&[u8]) -> Result<StarkFacts, &'static str>;

/// A proof check for a fold: the 64 outputs a fold states under the fold root, or the reason it is refused.
type FoldCheck = fn(&[u8], &[u8; 32]) -> Result<zk_fold::Outputs, &'static str>;

/// The most keys one sidecar lists: a PLONK range, a STARK range and a fold range for each of the
/// program switches a chain goes through, with room to spare.
pub const MAX_KEYS: usize = 8;

/// What a key's proofs are: a block proved with the wrapped PLONK proof, a block proved with a
/// STARK, or a window of blocks proved by a folded STARK. The first two are the leaf kinds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// The wrapped PLONK proof, checked by `verify` and `verify2`.
    Plonk,
    /// A STARK of one block, checked by `verify3`.
    Stark,
    /// A folded STARK of a window of blocks, under the fold circuit's root.
    Fold {
        /// The verifying key of the fold circuit.
        fold_root: [u8; 32],
    },
}

/// One program the sidecar accepts proofs of: its key, the root of the ZisK release's final
/// circuit, the release, and the blocks it is valid for. The release picks the PLONK key the proof
/// is checked under; the program key and root are the pins the proof must carry. A key valid for
/// all blocks (the default) is accepted whatever the block's number; one with a range is accepted
/// only for the blocks in it, so a program switch at block N lists the old key `..N` and the new
/// one `N..`, and a block proven under the key that does not belong to its number is refused.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Key {
    /// The key of the program whose proofs are accepted.
    pub program_vk: [u8; 32],
    /// The root of the ZisK release's final circuit.
    pub root_c: [u8; 32],
    /// The ZisK release the proofs are made with.
    pub release: Release,
    /// What the proofs are: PLONK (the default), STARK or a fold.
    pub kind: Kind,
    /// The first block number the key is valid for.
    pub first_block: u64,
    /// The block number the key is no longer valid from (exclusive); none means it has no end.
    pub until_block: Option<u64>,
}

impl Key {
    /// A PLONK key valid for every block.
    pub fn new(program_vk: [u8; 32], root_c: [u8; 32], release: Release) -> Key {
        Key {
            program_vk,
            root_c,
            release,
            kind: Kind::Plonk,
            first_block: 0,
            until_block: None,
        }
    }

    /// A STARK key (ZisK 1.4.0, the only release with a STARK check here) valid for every block.
    pub fn stark(program_vk: [u8; 32], root_c: [u8; 32]) -> Key {
        Key {
            kind: Kind::Stark,
            ..Key::new(program_vk, root_c, Release::V1_4_0)
        }
    }

    /// A fold key, under the fold circuit's root, valid for every block (a list gives it a range:
    /// `with_keys` refuses a fold key that has none).
    pub fn fold(program_vk: [u8; 32], root_c: [u8; 32], fold_root: [u8; 32]) -> Key {
        Key {
            kind: Kind::Fold { fold_root },
            ..Key::new(program_vk, root_c, Release::V1_4_0)
        }
    }

    /// Whether the key names a block range.
    pub fn has_range(&self) -> bool {
        self.first_block != 0 || self.until_block.is_some()
    }

    /// Whether the key is a leaf kind (PLONK or STARK).
    pub fn is_leaf(&self) -> bool {
        !matches!(self.kind, Kind::Fold { .. })
    }

    /// The same key, valid from block `first` on.
    pub fn from_block(self, first: u64) -> Key {
        Key {
            first_block: first,
            ..self
        }
    }

    /// The same key, valid for the blocks before `until`.
    pub fn before_block(self, until: u64) -> Key {
        Key {
            until_block: Some(until),
            ..self
        }
    }

    /// Whether the key is valid for block `number`.
    pub fn covers(&self, number: u64) -> bool {
        number >= self.first_block && self.until_block.is_none_or(|u| number < u)
    }

    /// A key from `<programVK>:<rootC>:<release>[@<from>..<until>]`: 64 lowercase hex digits each
    /// (with or without a `0x`), a release number (required), and optionally the blocks it is valid
    /// for, as Rust writes a range: `@..N` the blocks before N, `@N..` from N on, `@N..M` the blocks
    /// N up to but not including M. Without a range it is valid for every block. The release is
    /// `1.4.0` for a PLONK key, `1.4.0-stark` for a STARK key and `1.4.0-fold+<foldRoot>` for a fold
    /// key (64 hex digits), a trailing `-alpha` after the number allowed in each.
    pub fn parse(s: &str) -> Result<Key, String> {
        let (head, range) = match s.split_once('@') {
            Some((h, r)) => (h, Some(r)),
            None => (s, None),
        };
        let parts: Vec<&str> = head.split(':').collect();
        if parts.len() != 3 {
            return Err(format!(
                "{s:?} is not <programVK>:<rootC>:<release>[@<from>..<until>]"
            ));
        }
        let hex32 = |v: &str| -> Result<[u8; 32], String> {
            unhex(v.strip_prefix("0x").unwrap_or(v))
                .and_then(|b| b.try_into().ok())
                .ok_or_else(|| format!("{v:?} is not 64 lowercase hex digits"))
        };
        let (number, kind) = match parts[2].split_once("-fold+") {
            Some((number, root)) => (
                number,
                Kind::Fold {
                    fold_root: hex32(root)?,
                },
            ),
            None => match parts[2].strip_suffix("-stark") {
                Some(number) => (number, Kind::Stark),
                None => (parts[2], Kind::Plonk),
            },
        };
        let release = Release::parse(number).ok_or_else(|| {
            format!(
                "{} is not a ZisK release this sidecar knows ({KNOWN_RELEASES})",
                parts[2]
            )
        })?;
        if kind != Kind::Plonk && release != Release::V1_4_0 {
            return Err(format!(
                "{} is not a release with a STARK check (only ZisK 1.4.0 has one)",
                parts[2]
            ));
        }
        let mut key = Key {
            kind,
            ..Key::new(hex32(parts[0])?, hex32(parts[1])?, release)
        };
        if let Some(range) = range {
            let bad = || {
                format!("{range:?} is not a block range: <from>..<until>, either side may be empty")
            };
            let (from, until) = range.split_once("..").ok_or_else(bad)?;
            let number = |t: &str| -> Result<Option<u64>, String> {
                if t.is_empty() {
                    return Ok(None);
                }
                t.bytes()
                    .all(|c| c.is_ascii_digit())
                    .then(|| t.parse().ok())
                    .flatten()
                    .map(Some)
                    .ok_or_else(bad)
            };
            let (from, until) = (number(from)?, number(until)?);
            if from.is_none() && until.is_none() {
                return Err(bad());
            }
            if let (Some(f), Some(u)) = (from, until) {
                if f >= u {
                    return Err(format!("{range:?} is an empty block range"));
                }
            }
            key.first_block = from.unwrap_or(0);
            key.until_block = until;
        }
        Ok(key)
    }
}

/// What the sidecar pins, and how it checks a proof: a short list of keys. A PLONK proof is
/// accepted when it verifies under the PLONK key of one PLONK entry's release and carries that
/// entry's own program key and root; a STARK proof when it verifies and carries a STARK entry's.
#[derive(Clone)]
pub struct Config {
    /// The keys whose proofs are accepted, at most `MAX_KEYS`.
    keys: Vec<Key>,
    /// A replacement for the release's PLONK proof check, for this crate's own tests (see
    /// `with_proof_check`). It is private so that no caller can replace it.
    check_override: Option<ProofCheck>,
    /// The same for the STARK check (see `with_stark_check`).
    stark_override: Option<StarkCheck>,
    /// The same for the fold check (see `with_fold_check`).
    fold_override: Option<FoldCheck>,
}

impl Config {
    /// The pins of a chain whose proofs are made with `release`.
    pub fn for_release(program_vk: [u8; 32], root_c: [u8; 32], release: Release) -> Config {
        Config {
            keys: vec![Key::new(program_vk, root_c, release)],
            check_override: None,
            stark_override: None,
            fold_override: None,
        }
    }

    /// A list of keys. It is refused when empty, longer than `MAX_KEYS`, and by these rules:
    ///
    /// 1. An entry is unique by its program key, its kind and, for a fold, its fold root: the same
    ///    program key may be listed once as a PLONK key, once as a STARK key and once per fold
    ///    root as a fold key.
    /// 2. The leaf kinds (PLONK and STARK) may not overlap each other, whatever the program key,
    ///    and fold ranges may not overlap each other. A key without a range counts as every block.
    /// 3. A fold key has a range, and it lies inside one STARK range with the same program key and
    ///    root. A STARK or a fold key is checked by ZisK 1.4.0.
    /// 4. A list of one leaf kind in which no entry has a range is every key valid for every
    ///    block, which is how a sidecar is started before a switch. A list that mixes kinds gives
    ///    every entry a range.
    pub fn with_keys(keys: Vec<Key>) -> Result<Config, String> {
        if keys.is_empty() {
            return Err("no key given".to_string());
        }
        if keys.len() > MAX_KEYS {
            return Err(format!("{} keys given, at most {MAX_KEYS}", keys.len()));
        }
        for (i, k) in keys.iter().enumerate() {
            if k.kind != Kind::Plonk && k.release != Release::V1_4_0 {
                return Err(format!(
                    "program key {} has a STARK or fold kind under ZisK {}, and only 1.4.0 has a STARK check",
                    hex(&k.program_vk),
                    k.release.name()
                ));
            }
            if keys[..i]
                .iter()
                .any(|o| o.program_vk == k.program_vk && o.kind == k.kind)
            {
                return Err(format!(
                    "program key {} is listed twice",
                    hex(&k.program_vk)
                ));
            }
        }
        let has = |f: fn(&Key) -> bool| keys.iter().any(f);
        let (plonk, stark, fold) = (
            has(|k| k.kind == Kind::Plonk),
            has(|k| k.kind == Kind::Stark),
            has(|k| matches!(k.kind, Kind::Fold { .. })),
        );
        if usize::from(plonk) + usize::from(stark) + usize::from(fold) > 1 || fold {
            if let Some(k) = keys.iter().find(|k| !k.has_range()) {
                return Err(format!(
                    "program key {} has no block range, and a list of more than one kind of key (or with a fold key) gives every key one",
                    hex(&k.program_vk)
                ));
            }
        }
        // Half-open ranges [first, until), an open end being infinite.
        let end = |k: &Key| k.until_block.map_or(u128::MAX, u128::from);
        let overlap = |a: &Key, b: &Key| {
            u128::from(a.first_block) < end(b) && u128::from(b.first_block) < end(a)
        };
        let overlapping = |what: &str, group: Vec<&Key>| -> Result<(), String> {
            if !group.iter().any(|k| k.has_range()) {
                return Ok(());
            }
            for (i, k) in group.iter().enumerate() {
                if let Some(o) = group[..i].iter().find(|o| overlap(o, k)) {
                    return Err(format!(
                        "the block ranges of {what} {} and {} overlap",
                        hex(&o.program_vk),
                        hex(&k.program_vk)
                    ));
                }
            }
            Ok(())
        };
        overlapping(
            "program keys",
            keys.iter().filter(|k| k.is_leaf()).collect(),
        )?;
        overlapping("fold keys", keys.iter().filter(|k| !k.is_leaf()).collect())?;
        for f in keys.iter().filter(|k| !k.is_leaf()) {
            let inside = keys.iter().any(|s| {
                s.kind == Kind::Stark
                    && s.program_vk == f.program_vk
                    && s.root_c == f.root_c
                    && s.first_block <= f.first_block
                    && end(f) <= end(s)
            });
            if !inside {
                return Err(format!(
                    "the block range of the fold key of program key {} is not inside one STARK range with the same program key and root",
                    hex(&f.program_vk)
                ));
            }
        }
        Ok(Config {
            keys,
            check_override: None,
            stark_override: None,
            fold_override: None,
        })
    }

    /// The listed keys. They can be set only through `for_release` and `with_keys`, which check them.
    pub fn keys(&self) -> &[Key] {
        &self.keys
    }

    /// The listed keys of one kind (every fold key for `Kind::Fold`, whatever its fold root).
    pub fn keys_of(&self, kind: Kind) -> impl Iterator<Item = &Key> {
        self.keys.iter().filter(move |k| match (k.kind, kind) {
            (Kind::Fold { .. }, Kind::Fold { .. }) => true,
            (a, b) => a == b,
        })
    }

    /// Whether a listed key of `kind` covers block `number`.
    fn covered_by(&self, kind: Kind, number: u64) -> bool {
        self.keys_of(kind).any(|k| k.covers(number))
    }

    fn check(&self, release: Release, abi: &[u8]) -> Result<bool, zk_verifier::Error> {
        match self.check_override {
            Some(f) => f(release, abi),
            None => zk_verifier::verify(release.key(), abi),
        }
    }

    fn check_stark(&self, bytes: &[u8]) -> Result<StarkFacts, &'static str> {
        match self.stark_override {
            Some(f) => f(bytes),
            None => stark::check_leaf(bytes),
        }
    }

    fn check_fold(
        &self,
        bytes: &[u8],
        fold_root: &[u8; 32],
    ) -> Result<zk_fold::Outputs, &'static str> {
        match self.fold_override {
            Some(f) => f(bytes, fold_root),
            None => fold::check_fold(bytes, fold_root),
        }
    }

    /// Replaces the PLONK proof check, for the tests only (the `test-proof-check` feature). It lets
    /// the tests check the rest of `verify` with a block that has no proof of its own. The feature is
    /// switched on by this crate's own dev-dependency, so the program and any crate that depends
    /// on this one get no way to turn the proof check off unless they enable the feature by name.
    #[cfg(feature = "test-proof-check")]
    pub fn with_proof_check(self, check: ProofCheck) -> Config {
        Config {
            check_override: Some(check),
            ..self
        }
    }

    /// Replaces the STARK check, for the tests only, under the same feature as `with_proof_check`.
    #[cfg(feature = "test-proof-check")]
    pub fn with_stark_check(self, check: StarkCheck) -> Config {
        Config {
            stark_override: Some(check),
            ..self
        }
    }

    /// Replaces the fold's STARK check, for the tests only, under the same feature.
    #[cfg(feature = "test-proof-check")]
    pub fn with_fold_check(self, check: FoldCheck) -> Config {
        Config {
            fold_override: Some(check),
            ..self
        }
    }
}

/// The block hash a proof's public values commit to, if they have the one valid layout: 64 slots
/// of 8 bytes, each a 4-byte word and 4 zero bytes, the words together being 0x20, the 32-byte
/// hash, and zeros.
fn committed_hash(public_values: &[u8]) -> Option<[u8; 32]> {
    (public_values.len() == 512).then_some(())?;
    let mut words = Vec::with_capacity(256);
    for slot in public_values.chunks(8) {
        (slot[4..] == [0; 4]).then_some(())?;
        words.extend_from_slice(&slot[..4]);
    }
    (words.len() == 256 && words[0] == 0x20 && words[33..].iter().all(|&x| x == 0))
        .then(|| words[1..33].try_into().unwrap())
}

const OTHER_PROGRAM: &str = "the proof was made by another program or ZisK release";
const NOT_VERIFIED: &str = "the proof does not verify";
const NO_BLOCK_HASH: &str = "the proof does not commit to one block hash";
const PLONK_IN_STARK: &str = "a PLONK proof is not accepted for a block in a STARK range";
const PLAIN_IN_PLONK: &str = "a plain proof is not accepted for a block in a PLONK range";
const KEY_NOT_VALID: &str = "the proof's key is not valid for this block number";

/// Checks the 1,344-byte proof and returns the key it was accepted under and the block hash it
/// commits to. Only the PLONK keys are looked at. The proof is checked once per release among the
/// keys, and is accepted under the key of a release it verifies under whose program key and root
/// it carries. A proof that verifies but carries no listed key's pins is refused, even if its pins
/// are one entry's program key and another's root.
pub fn proven_block(cfg: &Config, abi: &[u8]) -> Result<(Key, [u8; 32]), &'static str> {
    if abi.len() != zk_verifier::ABI_LEN {
        return Err("the proof is not 1,344 bytes");
    }
    // The result of the proof check per release, so each release is checked once.
    let mut verified: Vec<(Release, bool)> = Vec::with_capacity(MAX_KEYS);
    let mut other_pins = false;
    for key in cfg.keys_of(Kind::Plonk) {
        let ok = match verified.iter().find(|(r, _)| *r == key.release) {
            Some(&(_, ok)) => ok,
            None => {
                let ok = matches!(cfg.check(key.release, abi), Ok(true));
                verified.push((key.release, ok));
                ok
            }
        };
        if !ok {
            continue;
        }
        if abi[768..800] == key.program_vk && abi[800..832] == key.root_c {
            let hash = committed_hash(&abi[832..]).ok_or(NO_BLOCK_HASH)?;
            return Ok((*key, hash));
        }
        other_pins = true;
    }
    Err(if other_pins {
        OTHER_PROGRAM
    } else {
        NOT_VERIFIED
    })
}

/// Checks the 1,344-byte proof under the pins and returns the block hash it commits to.
pub fn proven_block_hash(cfg: &Config, abi: &[u8]) -> Result<[u8; 32], &'static str> {
    proven_block(cfg, abi).map(|(_, hash)| hash)
}

/// Checks a STARK of one block (ZisK's `vadcop_final` proof, as `cargo-zisk` saves it) and returns
/// the key it was accepted under and the block hash it commits to. Only the STARK keys are looked
/// at. A proof that verifies but carries no STARK key's program key and root is refused, and so is
/// a folded proof, which is not a block's. So is a wrapped proof (a SNARK, or the PLONK input), by
/// name and whatever check is installed: a block in a STARK range never has a wrap, so BN254 cannot
/// come back by a setting.
pub fn stark_block(cfg: &Config, bytes: &[u8]) -> Result<(Key, [u8; 32]), &'static str> {
    if stark::is_wrapped(bytes) {
        return Err(stark::WRAPPED);
    }
    let facts = cfg.check_stark(bytes)?;
    let key = cfg
        .keys_of(Kind::Stark)
        .find(|k| facts.program_vk == k.program_vk && facts.root_c == k.root_c)
        .ok_or(OTHER_PROGRAM)?;
    let hash = committed_hash(&facts.public_values).ok_or(NO_BLOCK_HASH)?;
    Ok((*key, hash))
}

/// What a proof file states, for `proof-facts`: `ok <programVK> <rootC> <blockHash>`, or
/// `no <reason>`. A file that is the 1,344-byte PLONK input (raw, or as lowercase hex, with an
/// optional `0x` and surrounding white space) is checked as a PLONK proof; anything else as a STARK.
/// The block's number is not known, so no key's block range is looked at.
pub fn proof_facts(cfg: &Config, file: &[u8]) -> String {
    let plonk_input = || -> Option<Vec<u8>> {
        if file.len() == zk_verifier::ABI_LEN {
            return Some(file.to_vec());
        }
        let text = std::str::from_utf8(file).ok()?.trim();
        unhex(text.strip_prefix("0x").unwrap_or(text)).filter(|b| b.len() == zk_verifier::ABI_LEN)
    };
    let checked = match plonk_input() {
        Some(abi) => proven_block(cfg, &abi),
        None => stark_block(cfg, file),
    };
    match checked {
        Ok((key, hash)) => format!(
            "ok {} {} {}",
            hex(&key.program_vk),
            hex(&key.root_c),
            hex(&hash)
        ),
        Err(reason) => format!("no {reason}"),
    }
}

const MALFORMED: &str = "malformed input";

fn verify_line(cfg: &Config, line: &str) -> Result<String, &'static str> {
    let [proof, header, txs] = line.split(',').collect::<Vec<_>>()[..] else {
        return Err(MALFORMED);
    };
    check_fields(
        cfg,
        unhex(proof).ok_or(MALFORMED)?,
        unhex(header).ok_or(MALFORMED)?,
        unhex(txs).ok_or(MALFORMED)?,
    )
}

/// The proof and block checks, and the answer line, for the three decoded fields.
fn check_fields(
    cfg: &Config,
    proof: Vec<u8>,
    header: Vec<u8>,
    txs: Vec<u8>,
) -> Result<String, &'static str> {
    let (key, hash) = match proven_block(cfg, &proof) {
        Ok(found) => found,
        Err(reason) if cfg.keys_of(Kind::Plonk).next().is_none() => {
            // Nothing is listed that a PLONK proof could be checked under: say whether the block
            // is in a STARK range, which is the reason a chain that has switched gives.
            let in_stark = proof
                .get(832..)
                .and_then(committed_hash)
                .and_then(|hash| block::check(&hash, &header, &txs).ok())
                .is_some_and(|b| cfg.covered_by(Kind::Stark, b.number));
            return Err(if in_stark { PLONK_IN_STARK } else { reason });
        }
        Err(reason) => return Err(reason),
    };
    let b = block::check(&hash, &header, &txs)?;
    // The key must be the one that belongs to this block: the header's number is committed by the
    // proof (the proof fixes the block hash, and the header hashes to it).
    if !key.covers(b.number) {
        return Err(if cfg.covered_by(Kind::Stark, b.number) {
            PLONK_IN_STARK
        } else {
            KEY_NOT_VALID
        });
    }
    Ok(answer(&key, &hash, &b))
}

/// The `ok` line of `verify`, `verify2` and `verify3`.
fn answer(key: &Key, hash: &[u8; 32], b: &block::Block) -> String {
    format!(
        "ok {} {} {} {} {} {} {} {} {} {}",
        hex(&key.program_vk),
        hex(&key.root_c),
        hex(hash),
        hex(&b.parent),
        b.number,
        hex(&b.state_root),
        b.timestamp,
        b.gas_limit,
        b.gas_used,
        b.tx_count
    )
}

/// `verify`: the line is `proofHex,headerHex,txsHex`; the answer is `ok ...` or `no <reason>`.
pub fn verify(cfg: &Config, line: &str) -> String {
    verify_line(cfg, line).unwrap_or_else(|reason| format!("no {reason}"))
}

/// Characters in the hash at the front of a `verify2` line: SHA-256, as lowercase hex.
const HASH_LEN: usize = 64;
/// Decimal digits in a length field of a `verify2` line.
const LENGTH_DIGITS: usize = 10;

/// Takes one length-prefixed field off the front of `rest`: 10 decimal digits, then that many
/// characters. The field must fit in what is left; whole bytes are checked by `unhex`.
fn length_prefixed(rest: &str) -> Result<(&str, &str), &'static str> {
    let digits = rest.get(..LENGTH_DIGITS).ok_or(MALFORMED)?;
    digits
        .bytes()
        .all(|c| c.is_ascii_digit())
        .then_some(())
        .ok_or(MALFORMED)?;
    let n: usize = digits.parse().map_err(|_| MALFORMED)?;
    let rest = &rest[LENGTH_DIGITS..];
    Ok((rest.get(..n).ok_or(MALFORMED)?, &rest[n..]))
}

fn verify2_line(cfg: &Config, line: &str) -> Result<String, &'static str> {
    let (hash, body) = (line.get(..HASH_LEN).ok_or(MALFORMED)?, &line[HASH_LEN..]);
    // The hash is of the text as received (the caller's runtime lowercases it on the way), so a
    // capital letter in a field that was kept as written elsewhere makes the two differ.
    (hex(&Sha256::digest(body.as_bytes())) == hash)
        .then_some(())
        .ok_or(MALFORMED)?;
    let (proof, rest) = length_prefixed(body)?;
    let (header, txs) = length_prefixed(rest)?;
    check_fields(
        cfg,
        unhex(proof).ok_or(MALFORMED)?,
        unhex(header).ok_or(MALFORMED)?,
        unhex(txs).ok_or(MALFORMED)?,
    )
}

/// `verify2`: the line is `H` + `B`, where `B` is `lp(proofHex) lp(headerHex) txsHex`, `lp(f)` is
/// the length of `f` in characters as 10 decimal digits, then `f`, and `H` is the SHA-256 of `B` as
/// 64 lowercase hex digits. The answer is `verify`'s: `ok ...` or `no <reason>`.
pub fn verify2(cfg: &Config, line: &str) -> String {
    verify2_line(cfg, line).unwrap_or_else(|reason| format!("no {reason}"))
}

/// The most bytes a proof object may have: the wire cap of the put route and of every fetch.
pub const MAX_PROOF_BYTES: usize = 1 << 20;

fn verify3_line(
    cfg: &Config,
    source: &dyn ProofSource,
    line: &str,
) -> Result<String, &'static str> {
    let (hash, body) = (line.get(..HASH_LEN).ok_or(MALFORMED)?, &line[HASH_LEN..]);
    (hex(&Sha256::digest(body.as_bytes())) == hash)
        .then_some(())
        .ok_or(MALFORMED)?;
    let proof_sha = body.get(..HASH_LEN).ok_or(MALFORMED)?;
    let sha: [u8; 32] = fixed(proof_sha)?;
    let (header, txs) = length_prefixed(&body[HASH_LEN..])?;
    let (header, txs) = (
        unhex(header).ok_or(MALFORMED)?,
        unhex(txs).ok_or(MALFORMED)?,
    );
    let proof = source.get(&sha).ok_or("the proof is not available")?;
    (proof.len() <= MAX_PROOF_BYTES && Sha256::digest(&proof)[..] == sha)
        .then_some(())
        .ok_or("the proof does not match its hash")?;
    let (key, hash) = stark_block(cfg, &proof)?;
    let b = block::check(&hash, &header, &txs)?;
    if !key.covers(b.number) {
        return Err(if cfg.covered_by(Kind::Plonk, b.number) {
            PLAIN_IN_PLONK
        } else {
            KEY_NOT_VALID
        });
    }
    Ok(answer(&key, &hash, &b))
}

/// `verify3`: the line is `H` + `B`, where `B` is `<proofSha256: 64 hex> lp(headerHex) txsHex`,
/// `lp(f)` is the length of `f` in characters as 10 decimal digits, then `f`, and `H` is the SHA-256
/// of `B` as 64 lowercase hex digits. The proof is not in the line: it is found by its SHA-256 in
/// `source`, and checked against that hash. The answer is `verify2`'s: `ok ...` or `no <reason>`.
/// It is a function of its line and of what `source` holds, and answers `no the proof is not
/// available` when the source does not hold the proof (never an `ok` that depends on where the
/// proof came from: the hash fixes the bytes).
pub fn verify3(cfg: &Config, source: &dyn ProofSource, line: &str) -> String {
    verify3_line(cfg, source, line).unwrap_or_else(|reason| format!("no {reason}"))
}

/// `n` bytes of lowercase hex, as an array.
fn fixed<const N: usize>(s: &str) -> Result<[u8; N], &'static str> {
    unhex(s).and_then(|b| b.try_into().ok()).ok_or(MALFORMED)
}

/// The nodes of a proof: hex nodes joined by `;`, or nothing.
fn nodes(s: &str) -> Result<Vec<Vec<u8>>, &'static str> {
    if s.is_empty() {
        return Ok(vec![]);
    }
    s.split(';')
        .map(|n| unhex(n).filter(|b| !b.is_empty()).ok_or(MALFORMED))
        .collect()
}

/// The legs hash the gateway contract keeps for block `number`, in the state `state_root`, from the
/// two proofs; zero when the proofs show there is none.
fn recorded_in(
    state_root: &[u8; 32],
    gateway: &[u8; 20],
    number: u64,
    account_nodes: &[Vec<u8>],
    storage_nodes: &[Vec<u8>],
) -> Result<[u8; 32], &'static str> {
    let account = zk_mpt::verify_account(state_root, gateway, account_nodes)
        .map_err(|_| "the account proof does not verify")?;
    if storage_nodes.is_empty() && account.storage_root == keccak(&[0x80]) {
        // Nothing is stored in the account at all, which the account proof shows.
        return Ok([0; 32]);
    }
    // Where a Solidity mapping at slot 0 keeps the entry of `number`: keccak256(number . 0), both as 32 bytes.
    let mut slot = [0u8; 64];
    slot[24..32].copy_from_slice(&number.to_be_bytes());
    match zk_mpt::verify_storage(&account.storage_root, &keccak(&slot), storage_nodes)
        .map_err(|_| "the storage proof does not verify")?
    {
        zk_mpt::StorageValue::Present(v) => Ok(v),
        zk_mpt::StorageValue::Absent => Ok([0; 32]),
    }
}

/// A Canton amount as Daml writes a `Decimal` (digits, a point, one to ten digits) in base units, as
/// the 32-byte word the gateway hashes: the amount times 10^10. Nothing is ever rounded. Daml's
/// numbers have 28 digits before the point and 10 after, so every one of them fits in 128 bits.
fn canton_amount(text: &str) -> Result<[u8; 32], &'static str> {
    let (whole, fraction) = text.split_once('.').ok_or(MALFORMED)?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    (digits(whole) && digits(fraction) && fraction.len() <= 10)
        .then_some(())
        .ok_or(MALFORMED)?;
    let whole: u128 = whole.parse().map_err(|_| MALFORMED)?;
    let fraction: u128 = format!("{fraction:0<10}").parse().map_err(|_| MALFORMED)?;
    let units = whole
        .checked_mul(10_000_000_000)
        .and_then(|w| w.checked_add(fraction))
        .ok_or(MALFORMED)?;
    let mut word = [0u8; 32];
    word[16..].copy_from_slice(&units.to_be_bytes());
    Ok(word)
}

/// One attached leg, `kind/id/token/account/amount/party`, folded into the running hash the way the
/// gateway contract does: the Keccak-256 of seven 32-byte words.
fn add_leg(running: [u8; 32], leg: &str) -> Result<[u8; 32], &'static str> {
    let [kind, id, token, account, amount, party] = leg.split('/').collect::<Vec<_>>()[..] else {
        return Err(MALFORMED);
    };
    let kind_number: u8 = match kind {
        "deposit" => 1,
        "withdrawal" => 2,
        "payment" => 3,
        _ => return Err(MALFORMED),
    };
    let (id, token, account): ([u8; 32], [u8; 20], [u8; 20]) =
        (fixed(id)?, fixed(token)?, fixed(account)?);
    // A payment's amount is the ERC-20 amount, as it is; the other two are Canton amounts.
    let amount: [u8; 32] = if kind_number == 3 {
        fixed(amount)?
    } else {
        canton_amount(amount)?
    };
    // Only a withdrawal names a party: the hex of the receiver's party id.
    let party = unhex(party).ok_or(MALFORMED)?;
    if kind_number != 2 && !party.is_empty() {
        return Err(MALFORMED);
    }
    let mut preimage = Vec::with_capacity(7 * 32);
    preimage.extend_from_slice(&running);
    preimage.extend_from_slice(&[0u8; 31]);
    preimage.push(kind_number);
    preimage.extend_from_slice(&id);
    preimage.extend_from_slice(&[0u8; 12]);
    preimage.extend_from_slice(&token);
    preimage.extend_from_slice(&[0u8; 12]);
    preimage.extend_from_slice(&account);
    preimage.extend_from_slice(&amount);
    preimage.extend_from_slice(&keccak(&party));
    Ok(keccak(&preimage))
}

fn legs_line(line: &str) -> Result<String, &'static str> {
    let [root, number, gateway, account_nodes, storage_nodes, attached] =
        line.split(',').collect::<Vec<_>>()[..]
    else {
        return Err(MALFORMED);
    };
    let (state_root, gateway_address): ([u8; 32], [u8; 20]) = (fixed(root)?, fixed(gateway)?);
    let number: u64 = number
        .bytes()
        .all(|c| c.is_ascii_digit())
        .then(|| number.parse().ok())
        .flatten()
        .ok_or(MALFORMED)?;
    let (account_nodes, storage_nodes) = (nodes(account_nodes)?, nodes(storage_nodes)?);
    let attached: Vec<&str> = if attached.is_empty() {
        vec![]
    } else {
        attached.split('|').collect()
    };
    let hash = attached
        .iter()
        .try_fold([0u8; 32], |h, leg| add_leg(h, leg))?;

    let recorded = recorded_in(
        &state_root,
        &gateway_address,
        number,
        &account_nodes,
        &storage_nodes,
    )?;
    if hash != recorded {
        return Err("the legs are not the ones the block recorded");
    }
    Ok(format!("ok {root} {number} {gateway} {}", attached.len()))
}

/// `legs`: the line is `stateRoot,number,gateway,accountNodes,storageNodes,legs`. `stateRoot` is the
/// proven block's, `number` its number in decimal, `gateway` the gateway contract's address. The two
/// node lists are `eth_getProof`'s account proof of the gateway and its storage proof of the entry
/// for `number` (the second may be empty). `legs` is empty, or the attached legs joined by `|`, each
/// `kind/id/token/account/amount/party`. The answer is `ok stateRoot number gateway count` when the
/// legs, hashed as the gateway hashes them, are exactly the value the block recorded, or
/// `no <reason>`.
pub fn legs(line: &str) -> String {
    legs_line(line).unwrap_or_else(|reason| format!("no {reason}"))
}
