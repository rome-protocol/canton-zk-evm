// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Reading the Ethereum execution-spec fixtures (state tests and blockchain tests) that the two engines replay: the fixtures the frame
//! transaction port fills, the adapter vectors and the invalid blocks of this folder. One file, included by the node's tests and by the
//! guest's tests with `#[path]`, so the two engines read the same thing the same way. It depends on `serde_json`, `alloy-primitives` and
//! `alloy-trie` only (every one of them is in both builds already).
//!
//! The format is the specs' own. A state test is `{name: {env, pre, transaction, post: {Fork: [{hash, logs, txbytes, state, receipt |
//! expectException}]}}}`: the transaction is its EIP-2718 bytes (`txbytes`), `hash` is the state root after it, `logs` the hash of its
//! logs, and `receipt.rlp` the EIP-2718 bytes of its receipt. A blockchain test is `{name: {network, genesisBlockHeader, pre, blocks:
//! [{rlp, expectException?, receipts?}], postState, lastblockhash, config}}`. A key of this repository's own, `expectRule`, names the
//! rule an invalid transaction or block must be refused by (the name of the core crate's error); the specs' `expectException` names
//! the class.
#![allow(dead_code)]

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use alloy_primitives::{keccak256, Address, B256, U256};
use alloy_trie::{HashBuilder, Nibbles, TrieAccount, EMPTY_ROOT_HASH, KECCAK_EMPTY};
use serde_json::Value;

/// An account of the world a fixture describes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Acct {
    pub nonce: u64,
    pub balance: U256,
    pub code: Vec<u8>,
    pub storage: BTreeMap<U256, U256>,
}

pub type World = BTreeMap<Address, Acct>;

pub fn hex_bytes(v: &Value) -> Vec<u8> {
    let s = v.as_str().unwrap_or_else(|| panic!("a hex string, got {v}"));
    alloy_primitives::hex::decode(s).unwrap_or_else(|e| panic!("hex {s:?}: {e}"))
}

pub fn quantity(v: &Value) -> U256 {
    let s = v.as_str().unwrap_or_else(|| panic!("a quantity, got {v}"));
    // The specs' fixtures write a quantity as 0x-hex, and a few (a balance) as plain decimal.
    match s.strip_prefix("0x") {
        Some("") => U256::ZERO,
        Some(digits) => U256::from_str_radix(digits, 16).unwrap_or_else(|e| panic!("quantity {s:?}: {e}")),
        None => U256::from_str_radix(s, 10).unwrap_or_else(|e| panic!("quantity {s:?}: {e}")),
    }
}

pub fn q64(v: &Value) -> u64 {
    quantity(v).try_into().unwrap_or_else(|_| panic!("a 64-bit quantity, got {v}"))
}

pub fn word(v: &Value) -> B256 {
    let b = hex_bytes(v);
    assert_eq!(b.len(), 32, "a 32-byte word, got {v}");
    B256::from_slice(&b)
}

pub fn address(s: &str) -> Address {
    s.parse().unwrap_or_else(|e| panic!("address {s:?}: {e}"))
}

pub fn parse_world(v: &Value) -> World {
    let mut world = World::new();
    for (a, acct) in v.as_object().unwrap_or_else(|| panic!("an account map, got {v}")) {
        let mut storage = BTreeMap::new();
        if let Some(s) = acct.get("storage").and_then(Value::as_object) {
            for (k, val) in s {
                let value = quantity(val);
                if !value.is_zero() {
                    storage.insert(U256::from_str_radix(k.trim_start_matches("0x"), 16).unwrap(), value);
                }
            }
        }
        world.insert(
            address(a),
            Acct {
                nonce: acct.get("nonce").map(q64).unwrap_or(0),
                balance: acct.get("balance").map(quantity).unwrap_or_default(),
                code: acct.get("code").map(hex_bytes).unwrap_or_default(),
                storage,
            },
        );
    }
    world
}

/// The root of a trie of `(hashed key, value)` pairs.
fn trie_root(mut items: Vec<(B256, Vec<u8>)>) -> B256 {
    if items.is_empty() {
        return EMPTY_ROOT_HASH;
    }
    items.sort_by_key(|(k, _)| *k);
    let mut hb = HashBuilder::default();
    for (k, v) in &items {
        hb.add_leaf(Nibbles::unpack(k), v);
    }
    hb.root()
}

/// The state root of a world: an empty account (no code, nonce 0, balance 0) is not in the trie, as EIP-161 says.
pub fn world_root(world: &World) -> B256 {
    let mut accounts = vec![];
    for (a, acct) in world {
        if acct.nonce == 0 && acct.balance.is_zero() && acct.code.is_empty() {
            continue;
        }
        let storage: Vec<(B256, Vec<u8>)> = acct
            .storage
            .iter()
            .filter(|(_, v)| !v.is_zero())
            .map(|(k, v)| (keccak256(k.to_be_bytes::<32>()), alloy_rlp_encode_u256(v)))
            .collect();
        let code_hash = if acct.code.is_empty() { KECCAK_EMPTY } else { keccak256(&acct.code) };
        let t = TrieAccount { nonce: acct.nonce, balance: acct.balance, storage_root: trie_root(storage), code_hash };
        accounts.push((keccak256(a), account_rlp(&t)));
    }
    trie_root(accounts)
}

fn alloy_rlp_encode_u256(v: &U256) -> Vec<u8> {
    let mut out = vec![];
    alloy_rlp::Encodable::encode(v, &mut out);
    out
}

fn account_rlp(t: &TrieAccount) -> Vec<u8> {
    let mut out = vec![];
    alloy_rlp::Encodable::encode(t, &mut out);
    out
}

/// What the fork name of a fixture says about when frame transactions start (the first rule set's time); `None` for a fork this
/// repository does not run.
pub fn frames_time(network: &str) -> Option<u64> {
    match network {
        "Ostia" | "OstiaRuleSet2AtTime30k" => Some(0),
        "OsakaToOstiaAtTime15k" => Some(15_000),
        _ => None,
    }
}

/// The time of rule set 2 (the SLH-DSA precompiles at `0x15` to `0x17` and the verifier at `0x7715`) for a fork name that has one: the network `OstiaRuleSet2AtTime30k` is rule set 1 and the
/// ML-DSA release prices from time 0 and rule set 2 from 30,000.
pub fn rule_set_2_time(network: &str) -> Option<u64> {
    match network {
        "OstiaRuleSet2AtTime30k" => Some(30_000),
        _ => None,
    }
}

/// The head of `guest/frames/vectors/claims-slh128s.json`: the SLH-DSA figures and the verifiers' gas that rule set 2 of the fixture network has. The vector tool writes them, so the
/// harnesses read them and never restate them.
pub fn rule_set_2_head() -> Value {
    let doc: Value = serde_json::from_str(include_str!("../../../guest/frames/vectors/claims-slh128s.json")).expect("the vector file is JSON");
    doc["settings"].clone()
}

/// The environment of a state test.
#[derive(Clone, Debug)]
pub struct Env {
    pub coinbase: Address,
    pub gas_limit: u64,
    pub number: u64,
    pub timestamp: u64,
    pub random: B256,
    pub base_fee: u64,
    pub excess_blob_gas: u64,
}

/// What a state test says its transaction does.
#[derive(Clone, Debug)]
pub enum Expect {
    /// Valid: the receipt's EIP-2718 bytes, the gas the block counts, the logs' bloom, and each frame's status and gas of a frame
    /// transaction's receipt (empty for the other types).
    Valid { receipt: Vec<u8>, gas_used: u64, bloom: Vec<u8>, frames: Vec<(u8, u64)> },
    /// Invalid: the specs' exception class, and the rule of the core crate, when the case names it.
    Invalid { exception: String, rule: Option<String> },
}

#[derive(Clone, Debug)]
pub struct StateCase {
    pub id: String,
    pub file: PathBuf,
    pub network: String,
    pub chain_id: u64,
    pub env: Env,
    pub pre: World,
    /// The transaction's EIP-2718 bytes, and its sender when the fixture names it (a frame transaction does).
    pub tx: Vec<u8>,
    pub sender: Option<Address>,
    pub post_root: B256,
    pub logs_hash: B256,
    pub post: Option<World>,
    pub expect: Expect,
}

#[derive(Clone, Debug)]
pub struct BlockCase {
    pub rlp: Vec<u8>,
    pub exception: Option<String>,
    pub rule: Option<String>,
    /// The receipts' EIP-2718 bytes, in order, when the fixture has them (a valid block).
    pub receipts: Vec<Vec<u8>>,
}

#[derive(Clone, Debug)]
pub struct ChainCase {
    pub id: String,
    pub file: PathBuf,
    pub network: String,
    pub chain_id: u64,
    pub genesis_root: B256,
    /// The genesis block's RLP (its header is the first block's parent).
    pub genesis_rlp: Vec<u8>,
    pub pre: World,
    pub blocks: Vec<BlockCase>,
    pub post: World,
    pub last_hash: B256,
}

#[derive(Clone, Debug)]
pub enum Case {
    State(StateCase),
    Chain(ChainCase),
    /// A test this harness does not run, with the reason.
    Skipped { id: String, why: String },
}

/// Every `.json` file under `dir`, in path order.
pub fn json_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        let mut entries: Vec<_> = std::fs::read_dir(d).unwrap_or_else(|e| panic!("reading {}: {e}", d.display())).map(|e| e.unwrap().path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|e| e == "json") {
                out.push(p);
            }
        }
    }
    walk(dir, &mut out);
    out
}

fn chain_id_of(config: &Value) -> u64 {
    config.get("chainid").map(q64).unwrap_or(1)
}

fn parse_env(v: &Value) -> Env {
    Env {
        coinbase: address(v["currentCoinbase"].as_str().unwrap()),
        gas_limit: q64(&v["currentGasLimit"]),
        number: q64(&v["currentNumber"]),
        timestamp: q64(&v["currentTimestamp"]),
        random: v.get("currentRandom").map(word).unwrap_or_default(),
        base_fee: v.get("currentBaseFee").map(q64).unwrap_or(0),
        excess_blob_gas: v.get("currentExcessBlobGas").map(q64).unwrap_or(0),
    }
}

/// Every test of one fixture file.
pub fn load_file(path: &Path) -> Vec<Case> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
    let root: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut out = vec![];
    for (id, test) in root.as_object().expect("a map of tests") {
        let format = test["_info"]["fixture-format"].as_str().unwrap_or("");
        match format {
            "state_test" => state_cases(id, path, test, &mut out),
            "blockchain_test" => out.push(chain_case(id, path, test)),
            other => out.push(Case::Skipped { id: id.clone(), why: format!("the format {other:?} is not replayed") }),
        }
    }
    out
}

/// Every test under a folder.
pub fn load_dir(dir: &Path) -> Vec<Case> {
    json_files(dir).iter().flat_map(|p| load_file(p)).collect()
}

fn state_cases(id: &str, path: &Path, test: &Value, out: &mut Vec<Case>) {
    let chain_id = chain_id_of(&test["config"]);
    let env = parse_env(&test["env"]);
    let pre = parse_world(&test["pre"]);
    let sender = test["transaction"].get("sender").and_then(Value::as_str).map(address);
    for (network, entries) in test["post"].as_object().expect("a post map") {
        for (i, e) in entries.as_array().expect("a post list").iter().enumerate() {
            let name = format!("{id}#{network}#{i}");
            let idx = &e["indexes"];
            if idx["data"] != 0 || idx["gas"] != 0 || idx["value"] != 0 {
                out.push(Case::Skipped { id: name, why: "a state test with several transactions by index".into() });
                continue;
            }
            let expect = match e.get("expectException").and_then(Value::as_str) {
                Some(x) => Expect::Invalid { exception: x.to_string(), rule: e.get("expectRule").and_then(Value::as_str).map(String::from) },
                None => {
                    let receipt = hex_bytes(&e["receipt"]["rlp"]);
                    Expect::Valid { receipt, gas_used: q64(&e["receipt"]["cumulativeGasUsed"]), bloom: hex_bytes(&e["receipt"]["bloom"]), frames: frame_usage(&e["receipt"]) }
                }
            };
            out.push(Case::State(StateCase {
                id: name,
                file: path.to_path_buf(),
                network: network.clone(),
                chain_id,
                env: env.clone(),
                pre: pre.clone(),
                tx: hex_bytes(&e["txbytes"]),
                sender,
                post_root: word(&e["hash"]),
                logs_hash: word(&e["logs"]),
                post: e.get("state").map(parse_world),
                expect,
            }));
        }
    }
}

/// The status and the gas of each frame in the JSON of a frame transaction's receipt.
fn frame_usage(receipt: &Value) -> Vec<(u8, u64)> {
    receipt
        .get("frameReceipts")
        .and_then(Value::as_array)
        .map(|fs| fs.iter().map(|f| (q64(&f["status"]) as u8, q64(&f["gasUsed"]))).collect())
        .unwrap_or_default()
}

fn chain_case(id: &str, path: &Path, test: &Value) -> Case {
    let blocks = test["blocks"]
        .as_array()
        .expect("blocks")
        .iter()
        .map(|b| BlockCase {
            rlp: hex_bytes(&b["rlp"]),
            exception: b.get("expectException").and_then(Value::as_str).map(String::from),
            rule: b.get("expectRule").and_then(Value::as_str).map(String::from),
            receipts: b.get("receipts").and_then(Value::as_array).map(|r| r.iter().map(|x| hex_bytes(&x["rlp"])).collect()).unwrap_or_default(),
        })
        .collect();
    Case::Chain(ChainCase {
        id: id.to_string(),
        file: path.to_path_buf(),
        network: test["network"].as_str().unwrap_or("").to_string(),
        chain_id: chain_id_of(&test["config"]),
        genesis_root: word(&test["genesisBlockHeader"]["stateRoot"]),
        genesis_rlp: hex_bytes(&test["genesisRLP"]),
        pre: parse_world(&test["pre"]),
        blocks,
        post: parse_world(&test["postState"]),
        last_hash: word(&test["lastblockhash"]),
    })
}

/// The rule names (the core crate's errors, and the adapters' own) that an exception class of the specs allows. A class that is not
/// in the table is an error, so a fixture with a class nobody mapped fails the run and no refusal is accepted for no reason. A class
/// like `A|B` allows the names of either.
///
/// The two classes of the frame transaction are the specs' own: `TYPE_6_INVALID_FRAME_FORMAT` (a transaction that is not well formed:
/// its encoding, its static rules, the profile's) and `TYPE_6_INVALID_FRAME_EXECUTION` (one whose frames do not approve and pay: the
/// claim of a proof frame, the VERIFY frames, the payer, the order, the nonce and the fees). The others are the classes the specs
/// use for the one field each is about.
pub fn class_rules(exception: &str) -> Result<Vec<&'static str>, String> {
    const FORMAT: &[&str] = &[
        "WrongType", "Rlp", "InvalidMode", "InvalidFlags", "NonceTooHigh", "BufferTooSmall", "NonceKeysNotEmpty", "FrameCount", "BadTarget",
        "ValueOnNonSender", "TotalFrameGasOverflow", "ProofNotLeading", "ProofFlags", "ProofStateGas", "ProofDataShort", "ProofKeyZero",
        "FlagsReserved", "ApproveExecutionTarget", "AtomicOnVerify", "AtomicLast", "AtomicBeforeVerify", "ApproveScopeInBatch",
        "GasCapExceeded", "StateLimitNotZero", "BlobsNotEmpty", "BadBlobHash", "ExpiryFlags", "ExpiryValue", "ExpiryState",
        "ExpiryDataLength", "ExpiryMultiple",
    ];
    const EXECUTION: &[&str] = &[
        "SenderBeforeApproval", "VerifyFailed", "ClaimFailed", "NoPayer",
    ];
    let mut out: Vec<&'static str> = vec![];
    for part in exception.split('|') {
        let class = part.rsplit('.').next().unwrap_or(part);
        match class {
            "TYPE_6_INVALID_FRAME_FORMAT" => out.extend(FORMAT),
            "TYPE_6_INVALID_FRAME_EXECUTION" => out.extend(EXECUTION),
            "INSUFFICIENT_MAX_FEE_PER_GAS" => out.push("InsufficientMaxFee"),
            "GAS_LIMIT_EXCEEDS_MAXIMUM" => out.extend(["GasCapExceeded", "TotalFrameGasOverflow"]),
            "TYPE_3_TX_BLOB_COUNT_EXCEEDED" => out.extend(["BlobsNotEmpty", "BadBlobHash", "BlobGasUsedDiff"]),
            "GASPRICE_OVERFLOW" | "PRIORITY_OVERFLOW" => out.push("Rlp"),
            "NONCE_IS_MAX" => out.push("NonceTooHigh"),
            "NONCE_MISMATCH_TOO_LOW" | "NONCE_MISMATCH_TOO_HIGH" => out.push("WrongNonce"),
            "TYPE_NOT_SUPPORTED" => out.push("NotActive"),
            "SENDER_NOT_EOA" => out.push("SenderNotEoa"),
            "GAS_ALLOWANCE_EXCEEDED" | "GAS_USED_OVERFLOW" => out.push("BlockGasReservation"),
            other => return Err(format!("the exception class {other:?} of {exception:?} is not mapped to rules: add it to class_rules")),
        }
    }
    Ok(out)
}

/// The rule an engine's refusal of a transaction names: the text after `invalid transaction (0x...): `, up to the end of the name
/// (`Rlp(WrongShape)` is `Rlp`). `None` for any other refusal: a missing witness node, a header or gas mismatch, a root that differs.
pub fn rule_of(error: &str) -> Option<String> {
    // Two refusals that are rules of the block as a whole, in the words of the engine's own checks: the guest's consensus check of a block
    // whose header does not account for the blob hashes its transactions carry, and reth's check of a transaction whose gas limit (for a
    // frame transaction, its reservation) is more than the block has left.
    if error.contains("ConsensusValidationFailed(BlobGasUsedDiff") {
        return Some("BlobGasUsedDiff".to_string());
    }
    if error.contains("is more than blocks available gas") {
        return Some("BlockGasReservation".to_string());
    }
    // EIP-3607 (a sender with code), in the words of each engine's own check.
    if error.contains("reject transactions from senders with deployed code") || error.contains("caller has code") {
        return Some("SenderNotEoa".to_string());
    }
    // The node's own words for a transaction type that the rule set in force at the block's time does not have: the guest's `NotActive`.
    if error.contains("nsupported transaction type") {
        return Some("NotActive".to_string());
    }
    let at = error.find("invalid transaction (0x")?;
    let rest = &error[at..];
    let after = &rest[rest.find("): ")? + 3..];
    let name: String = after.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    (!name.is_empty()).then_some(name)
}

/// Whether the rule `name` is what a case expects: the rule it names (`expectRule`) when it does, and otherwise a rule its exception class
/// allows. With `FRAMES_OBSERVE` set, every check prints the class and the rule, for the one who maps a new class.
pub fn check_rule(name: &str, exception: &str, expect_rule: Option<&str>) -> Result<(), String> {
    if std::env::var_os("FRAMES_OBSERVE").is_some() {
        eprintln!("observed\t{exception}\t{name}");
    }
    if let Some(r) = expect_rule {
        return if name == r { Ok(()) } else { Err(format!("refused for {name}, not for the rule {r}")) };
    }
    let allowed = class_rules(exception)?;
    if allowed.contains(&name) {
        Ok(())
    } else {
        Err(format!("refused for {name}, which {exception} does not allow"))
    }
}

/// What an invalid case must be refused by, given the text of an engine's refusal: a refusal of a transaction by a rule (`rule_of`) that
/// the case expects. A refusal for anything else is not the refusal the case is about.
pub fn check_refusal(error: &str, exception: &str, expect_rule: Option<&str>) -> Result<(), String> {
    match rule_of(error) {
        Some(name) => check_rule(&name, exception, expect_rule).map_err(|why| format!("{why}: {error}")),
        None => Err(format!("refused, but not for a rule of the transaction: {error}")),
    }
}

/// The cases a run is limited to: ids that contain `FRAMES_FILTER`, when it is set.
pub fn selected(id: &str) -> bool {
    match std::env::var("FRAMES_FILTER") {
        Ok(f) if !f.is_empty() => id.contains(&f),
        _ => true,
    }
}

/// The reasons a case may be skipped for. None: a case that is not replayed is a case nobody checked, so any skip fails the run.
pub const SKIPS_ALLOWED: &[&str] = &[];

/// What happened to each case of a replay, and the summary.
#[derive(Default, Debug)]
pub struct Tally {
    pub ok: usize,
    pub skipped: Vec<(String, String)>,
    pub failed: Vec<(String, String)>,
}

impl Tally {
    pub fn pass(&mut self) {
        self.ok += 1;
    }
    pub fn skip(&mut self, id: &str, why: impl Into<String>) {
        self.skipped.push((id.to_string(), why.into()));
    }
    pub fn fail(&mut self, id: &str, why: impl Into<String>) {
        self.failed.push((id.to_string(), why.into()));
    }

    /// Why the run has a problem, one line each; empty when it is. A run fails on any failure, on a run that passed nothing, on a skip
    /// whose reason is not in `SKIPS_ALLOWED`, and on a count that is not the one pinned (`expected`).
    pub fn problems(&self, expected: Option<usize>) -> Vec<String> {
        let mut out: Vec<String> = self.failed.iter().take(40).map(|(id, w)| format!("  failed {id}: {w}")).collect();
        if self.failed.len() > 40 {
            out.push(format!("  ... and {} more failures", self.failed.len() - 40));
        }
        if self.ok == 0 {
            out.push("  nothing was replayed and passed".to_string());
        }
        for (id, w) in &self.skipped {
            if !SKIPS_ALLOWED.contains(&w.as_str()) {
                out.push(format!("  skipped {id}: {w} (not an allowed skip)"));
            }
        }
        if let Some(n) = expected {
            if self.ok != n {
                out.push(format!("  {} cases passed, the pinned count is {n}", self.ok));
            }
        }
        out
    }

    /// Prints the summary, and panics with the problems if there are any.
    pub fn finish(&self, what: &str, expected: Option<usize>) {
        eprintln!("{what}: {} passed, {} skipped, {} failed", self.ok, self.skipped.len(), self.failed.len());
        let problems = self.problems(expected);
        if !problems.is_empty() {
            panic!("{what}: the run has problems:\n{}", problems.join("\n"));
        }
    }
}

/// The number of cases a run must replay: `FRAMES_EXPECT_COUNT` when it is set (the run of the port's full fixtures), and, for a run of this
/// repository's own folders, the number pinned in `replayed.count` next to this file. Nothing for any other run (a filter, or folders of the
/// caller's own).
pub fn pinned_count(default_run: bool) -> Option<usize> {
    if let Ok(v) = std::env::var("FRAMES_EXPECT_COUNT") {
        return Some(v.trim().parse().unwrap_or_else(|e| panic!("FRAMES_EXPECT_COUNT {v:?}: {e}")));
    }
    if !default_run || std::env::var("FRAMES_FILTER").is_ok_and(|f| !f.is_empty()) {
        return None;
    }
    let text = include_str!("replayed.count");
    Some(text.trim().parse().unwrap_or_else(|e| panic!("replayed.count {text:?}: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rule_of_a_refusal_is_the_name_after_the_hash() {
        let e = "StatelessExecutionFailed(\"EVM reported invalid transaction (0xab12): ClaimFailed\")";
        assert_eq!(rule_of(e).as_deref(), Some("ClaimFailed"));
        assert_eq!(rule_of("EVM reported invalid transaction (0xab): Rlp(WrongShape)").as_deref(), Some("Rlp"));
        assert_eq!(rule_of("EVM reported invalid transaction (0xab): caller has code").as_deref(), Some("SenderNotEoa"));
        assert_eq!(rule_of("ConsensusValidationFailed(BodyReceiptRootDiff)"), None);
        assert_eq!(rule_of("a witness node is missing: invalid transaction"), None);
    }

    #[test]
    fn a_refusal_must_be_for_the_rule_the_case_names_or_its_class() {
        let e = "EVM reported invalid transaction (0xab): ClaimFailed";
        assert!(check_refusal(e, "TransactionException.TYPE_6_INVALID_FRAME_EXECUTION", None).is_ok());
        assert!(check_refusal(e, "TransactionException.TYPE_6_INVALID_FRAME_FORMAT", None).is_err());
        assert!(check_refusal(e, "TransactionException.TYPE_6_INVALID_FRAME_EXECUTION", Some("ClaimFailed")).is_ok());
        assert!(check_refusal(e, "TransactionException.TYPE_6_INVALID_FRAME_EXECUTION", Some("VerifyFailed")).is_err());
        // A rule whose name contains another's is not the other.
        let long = "EVM reported invalid transaction (0xab): TotalFrameGasOverflow";
        assert!(check_refusal(long, "TransactionException.TYPE_6_INVALID_FRAME_FORMAT", Some("Overflow")).is_err());
    }

    #[test]
    fn a_refusal_for_something_that_is_not_a_rule_of_the_transaction_never_holds() {
        for e in ["ConsensusValidationFailed(BodyReceiptRootDiff)", "a trie node is missing from the witness", "the header's gas used differs"] {
            assert!(check_refusal(e, "TransactionException.TYPE_6_INVALID_FRAME_EXECUTION", None).is_err(), "{e}");
            assert!(check_refusal(e, "TransactionException.GASPRICE_OVERFLOW", None).is_err(), "{e}");
        }
    }

    #[test]
    fn a_class_nobody_mapped_is_an_error() {
        assert!(class_rules("TransactionException.SOMETHING_NEW").is_err());
        assert!(class_rules("TransactionException.TYPE_6_INVALID_FRAME_FORMAT|TransactionException.SOMETHING_NEW").is_err());
        assert!(check_refusal("EVM reported invalid transaction (0xab): Rlp(WrongShape)", "TransactionException.SOMETHING_NEW", None).is_err());
    }

    #[test]
    fn a_run_that_replays_nothing_or_skips_or_misses_its_count_is_a_failure() {
        let mut t = Tally::default();
        assert!(!t.problems(None).is_empty(), "nothing replayed");
        t.pass();
        assert!(t.problems(None).is_empty());
        assert!(!t.problems(Some(2)).is_empty(), "the pinned count");
        t.skip("a", "a reason nobody allowed");
        assert!(!t.problems(None).is_empty(), "a skip");
        let mut t = Tally::default();
        t.pass();
        t.fail("b", "wrong");
        assert!(!t.problems(None).is_empty(), "a failure");
    }
}
