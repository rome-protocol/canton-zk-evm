// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The traces of a frame transaction on the node's RPC: `debug_traceTransaction` with the call tracer and `trace_transaction` show one root, with every frame that runs code as a
//! child of it, in order. The node is the binary of this crate, started with peer discovery off and no peers, on a genesis of the test's own; each block holds one transaction
//! and is committed through `testing_commitBlockV1`.
mod common;

use alloy_primitives::{Address, Bytes};
use common::*;
use ostia_node::FrameTransaction;
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const REVERTING: Address = Address::new([0x55; 20]);
const MAX_FEE: u64 = 10_000_000_000_000_000;

/// What the blocks give on the node before the traces show every frame: a trace is a view, so these must not move.
struct Block {
    state_root: &'static str,
    receipts_root: &'static str,
    gas_used: &'static str,
    receipt_status: &'static str,
    receipt_gas_used: &'static str,
    frame_statuses: [&'static str; 4],
}
const BLOCK_A: Block = Block {
    state_root: "0x5b57c329d18514323bc30b6327e22bd449965d555d909f3398ccb4e0a26e7385",
    receipts_root: "0xdbf33a4ff55a1b31a84d1fb7d62c371eea1117b236e02a817cdc323b5ab9f4a4",
    gas_used: "0x37654",
    receipt_status: "0x1",
    receipt_gas_used: "0x37654",
    frame_statuses: ["0x1", "0x1", "0x1", "0x1"],
};
const BLOCK_B: Block = Block {
    state_root: "0x692ea47c15fe6fc05a0bc5286916a20bfb6ab281fb58764cfc95c38a9b00fbba",
    receipts_root: "0xa0e7b28954269b138e531a184d052d94038c92d6d1b1c05918d6b7ac701b6dcf",
    gas_used: "0x37654",
    receipt_status: "0x0",
    receipt_gas_used: "0x37654",
    frame_statuses: ["0x1", "0x1", "0x1", "0x0"],
};

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn hex_of(a: Address) -> String {
    format!("{a:#x}")
}

/// One JSON-RPC call over HTTP, on a plain socket.
fn rpc(port: u16, method: &str, params: Value) -> Value {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string();
    let mut socket = TcpStream::connect(("127.0.0.1", port)).unwrap();
    socket.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
    write!(socket, "POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    let mut reply = String::new();
    socket.read_to_string(&mut reply).unwrap();
    let reply: Value = serde_json::from_str(reply.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert!(reply.get("error").is_none(), "{method}: {reply}");
    reply["result"].clone()
}

struct Node {
    child: Child,
    dir: PathBuf,
}

impl Drop for Node {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn genesis() -> Value {
    let key = key65(1);
    let account = |code: &[u8], balance: &str| json!({ "balance": balance, "nonce": "0x1", "code": format!("0x{}", alloy_primitives::hex::encode(code)) });
    let alloc: Value = json!({
        hex_of(SENDER).trim_start_matches("0x"): account(&test_account_code(key.verifier(), key.key_hash()), "0xde0b6b3a7640000"),
        hex_of(APP).trim_start_matches("0x"): account(STORE, "0x0"),
        hex_of(OTHER).trim_start_matches("0x"): account(LOG_STORE, "0x0"),
        hex_of(REVERTING).trim_start_matches("0x"): account(REVERT, "0x0"),
    });
    let mldsa = mldsa_settings();
    let rule = frame_settings().entries[0];
    json!({
        "config": {
            "chainId": CHAIN_ID,
            "homesteadBlock": 0, "eip150Block": 0, "eip155Block": 0, "eip158Block": 0, "byzantiumBlock": 0, "constantinopleBlock": 0, "petersburgBlock": 0,
            "istanbulBlock": 0, "berlinBlock": 0, "londonBlock": 0, "mergeNetsplitBlock": 0,
            "shanghaiTime": 0, "cancunTime": 0, "pragueTime": 0, "osakaTime": 0,
            "terminalTotalDifficulty": 0, "terminalTotalDifficultyPassed": true,
            "blobSchedule": {
                "cancun": { "baseFeeUpdateFraction": 3338477, "max": 6, "target": 3 },
                "prague": { "baseFeeUpdateFraction": 5007716, "max": 9, "target": 6 },
                "osaka": { "baseFeeUpdateFraction": 5007716, "max": 9, "target": 6 }
            },
            "ostiaMlDsa": { "time": mldsa.time, "base44": mldsa.base44, "base65": mldsa.base65, "perWord": mldsa.per_word, "time87": 0, "base87": 112_000 },
            "ostiaFrames": [{ "rev": rule.rev, "time": rule.time, "mldsa65Gas": rule.mldsa65_gas, "mldsa87Gas": rule.mldsa87_gas }]
        },
        "nonce": "0x0", "timestamp": "0x0", "extraData": "0x", "gasLimit": "0x1c9c380", "difficulty": "0x0",
        "mixHash": format!("0x{}", "00".repeat(32)), "coinbase": format!("0x{}", "00".repeat(20)), "baseFeePerGas": "0x3b9aca00",
        "alloc": alloc
    })
}

fn node_args(dir: &std::path::Path, http: u16) -> Vec<String> {
    let mut args: Vec<String> = ["node", "--disable-discovery", "--nat", "none", "--max-outbound-peers", "0", "--max-inbound-peers", "0", "--addr", "127.0.0.1", "--ipcdisable", "--color", "never", "--log.file.max-files", "0", "--http", "--http.addr", "127.0.0.1", "--http.api", "eth,net,web3,trace,debug,testing"]
        .map(String::from)
        .to_vec();
    args.extend(["--chain".into(), dir.join("genesis.json").display().to_string(), "--datadir".into(), dir.join("data").display().to_string()]);
    args.extend(["--port".into(), free_port().to_string(), "--authrpc.port".into(), free_port().to_string(), "--http.port".into(), http.to_string()]);
    args
}

fn start() -> (Node, u16) {
    let dir = std::env::temp_dir().join(format!("frame-traces-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("genesis.json"), genesis().to_string()).unwrap();
    let http = free_port();
    let args = node_args(&dir, http);
    for flag in ["--disable-discovery", "--max-outbound-peers", "--max-inbound-peers"] {
        assert!(args.iter().any(|a| a == flag), "{flag}");
    }
    for (flag, value) in [("--nat", "none"), ("--max-outbound-peers", "0"), ("--max-inbound-peers", "0"), ("--addr", "127.0.0.1")] {
        let at = args.iter().position(|a| a == flag).unwrap();
        assert_eq!(args[at + 1], value, "{flag}");
    }
    let log = std::fs::File::create(dir.join("node.log")).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_ostia-reth")).args(&args).stdout(log.try_clone().unwrap()).stderr(log).stdin(Stdio::null()).spawn().unwrap();
    let node = Node { child, dir: dir.clone() };
    let started = Instant::now();
    loop {
        if TcpStream::connect(("127.0.0.1", http)).is_ok() {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(120), "the node does not answer: {}", std::fs::read_to_string(dir.join("node.log")).unwrap_or_default());
        std::thread::sleep(Duration::from_millis(200));
    }
    (node, http)
}

/// Commits one block at `time` holding `raw` and returns the transaction's hash with the block and its receipt.
fn commit(port: u16, time: u64, raw: Vec<u8>) -> (String, Value, Value) {
    let zero = format!("0x{}", "00".repeat(32));
    let attributes = json!({ "timestamp": format!("{time:#x}"), "prevRandao": zero, "suggestedFeeRecipient": hex_of(Address::ZERO), "withdrawals": [], "parentBeaconBlockRoot": zero });
    let hash = FrameTransaction::from_envelope_bytes(Bytes::from(raw.clone())).unwrap().tx_hash();
    rpc(port, "testing_commitBlockV1", json!([attributes, [format!("0x{}", alloy_primitives::hex::encode(&raw))], null]));
    let block = rpc(port, "eth_getBlockByNumber", json!(["latest", false]));
    assert_eq!(block["transactions"], json!([hex_of_hash(hash)]), "the block holds the transaction");
    let receipt = rpc(port, "eth_getTransactionReceipt", json!([hex_of_hash(hash)]));
    (hex_of_hash(hash), block, receipt)
}

fn hex_of_hash(h: alloy_primitives::B256) -> String {
    format!("{h:#x}")
}

fn assert_block(name: &str, expected: &Block, block: &Value, receipt: &Value) {
    let frame_statuses: Vec<&str> = receipt["frameReceipts"].as_array().unwrap().iter().map(|f| f["status"].as_str().unwrap()).collect();
    let got = (
        block["stateRoot"].as_str().unwrap(),
        block["receiptsRoot"].as_str().unwrap(),
        block["gasUsed"].as_str().unwrap(),
        receipt["status"].as_str().unwrap(),
        receipt["gasUsed"].as_str().unwrap(),
        frame_statuses.as_slice(),
    );
    let want = (expected.state_root, expected.receipts_root, expected.gas_used, expected.receipt_status, expected.receipt_gas_used, expected.frame_statuses.as_slice());
    assert_eq!(got, want, "{name}: the block and its receipt");
}

fn call_tracer(port: u16, hash: &str) -> Value {
    rpc(port, "debug_traceTransaction", json!([hash, { "tracer": "callTracer" }]))
}

/// What a call of the trace shows: its type, from and to.
fn shape(call: &Value) -> (String, String, String) {
    let text = |key: &str| call[key].as_str().unwrap().to_lowercase();
    (text("type"), text("from"), text("to"))
}

fn assert_call_tracer(name: &str, trace: &Value, last: (&str, Address, Address), last_error: Option<&str>) {
    let zero = hex_of(Address::ZERO);
    assert_eq!(shape(trace), ("call".into(), hex_of(SENDER), zero), "{name}: the root");
    assert_eq!(trace["input"], "0x", "{name}: the root has no input");
    assert!(trace.get("error").is_none(), "{name}: the root has no error: {trace}");
    let calls = trace["calls"].as_array().unwrap();
    let entry = Address::new(ostia_frames::ENTRY_POINT);
    let want = [("staticcall", entry, SENDER), ("call", SENDER, APP), last];
    let got: Vec<_> = calls.iter().map(shape).collect();
    let want: Vec<_> = want.iter().map(|(t, f, to)| (t.to_string(), hex_of(*f), hex_of(*to))).collect();
    assert_eq!(got, want, "{name}: every frame that runs code is a child of the root, in order");
    for (i, call) in calls.iter().enumerate() {
        let error = call.get("error").map(|e| e.as_str().unwrap());
        assert_eq!(error, if i == 2 { last_error } else { None }, "{name}: child {i}");
    }
}

fn parity(port: u16, hash: &str) -> Vec<Value> {
    rpc(port, "trace_transaction", json!([hash])).as_array().unwrap().clone()
}

fn assert_parity(name: &str, entries: &[Value], last: (Address, Address), last_error: Option<&str>) {
    let entry = Address::new(ostia_frames::ENTRY_POINT);
    let want = [(vec![], Address::ZERO, Address::ZERO), (vec![0], entry, SENDER), (vec![1], SENDER, APP), (vec![2], last.0, last.1)];
    assert_eq!(entries.len(), want.len(), "{name}: {entries:?}");
    for (i, (entry, (address, from, to))) in entries.iter().zip(want).enumerate() {
        assert_eq!(entry["traceAddress"], json!(address), "{name}: entry {i}");
        let action = &entry["action"];
        assert_eq!((action["from"].as_str().unwrap().to_lowercase(), action["to"].as_str().unwrap().to_lowercase()), (hex_of(from), hex_of(to)), "{name}: entry {i}");
        let error = entry.get("error").map(|e| e.as_str().unwrap());
        assert_eq!(error, if i == 3 { last_error } else { None }, "{name}: entry {i}");
    }
    assert_eq!(entries[0]["action"]["input"], "0x", "{name}: the root has no input");
}

#[test]
fn a_frame_transaction_traces_as_one_root_with_each_frame_a_child() {
    let (node, port) = start();
    assert_eq!(rpc(port, "net_peerCount", json!([])), "0x0", "no peers at the start");
    let key = key65(1);
    let sends = |last: Address, nonce: u64| signed_with_fee(&key, vec![verify(), call(APP, 100_000), call(last, 100_000)], nonce, MAX_FEE, |_, sig| sig);

    // A: the SENDER frames call a storing app and then another one. B: the second one reverts.
    let (hash_a, block_a, receipt_a) = commit(port, T, sends(OTHER, nz(1)));
    let (hash_b, block_b, receipt_b) = commit(port, T + 1, sends(REVERTING, nz(2)));

    // The blocks are what they are without any trace.
    assert_block("A", &BLOCK_A, &block_a, &receipt_a);
    assert_block("B", &BLOCK_B, &block_b, &receipt_b);

    assert_call_tracer("A", &call_tracer(port, &hash_a), ("call", SENDER, OTHER), None);
    assert_call_tracer("B", &call_tracer(port, &hash_b), ("call", SENDER, REVERTING), Some("execution reverted"));
    assert_parity("A", &parity(port, &hash_a), (SENDER, OTHER), None);
    assert_parity("B", &parity(port, &hash_b), (SENDER, REVERTING), Some("Reverted"));

    assert_eq!(rpc(port, "net_peerCount", json!([])), "0x0", "no peers at the end");
    drop(node);
}
