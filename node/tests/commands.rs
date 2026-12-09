// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The binary's commands other than `node` (`stage`, `re-execute`, `db`, `prune`, `import`) run on the Ostia node: they read the database with the node's own primitives and
//! execute blocks with the node's EVM. A genesis field the node refuses at its start (an `ostiaFrames` rule set that lacks a key) stops the commands that build the EVM too, as
//! it stops the node, and names the field. reth's own command line builds the stock EVM from the same genesis and never reads the field, so on that command line these fail.
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

/// A genesis with the ML-DSA precompiles and the given `ostiaFrames`.
fn genesis(frames: Value) -> Value {
    json!({
        "config": {
            "chainId": 770101, "homesteadBlock": 0, "eip150Block": 0, "eip155Block": 0, "eip158Block": 0, "byzantiumBlock": 0, "constantinopleBlock": 0,
            "petersburgBlock": 0, "istanbulBlock": 0, "berlinBlock": 0, "londonBlock": 0, "mergeNetsplitBlock": 0, "shanghaiTime": 0, "cancunTime": 0,
            "pragueTime": 0, "osakaTime": 0, "terminalTotalDifficulty": 0, "terminalTotalDifficultyPassed": true,
            "ostiaMlDsa": {"time": 0, "base44": 39168, "base65": 65720, "perWord": 42, "time87": 0, "base87": 112000},
            "ostiaFrames": frames
        },
        "nonce": "0x0", "timestamp": "0x0", "extraData": "0x", "gasLimit": "0x1c9c380", "difficulty": "0x0",
        "mixHash": "0x0000000000000000000000000000000000000000000000000000000000000000", "coinbase": "0x0000000000000000000000000000000000000000",
        "baseFeePerGas": "0x3b9aca00", "alloc": {}
    })
}

/// A folder of the test's own, with the genesis in it and a database that holds the genesis block. The commands run on an empty chain (it does not start a node: no network, no peers).
struct Setup {
    dir: PathBuf,
}

impl Setup {
    fn new(name: &str, genesis: &Value) -> Self {
        let dir = std::env::temp_dir().join(format!("ostia-commands-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("genesis.json"), serde_json::to_vec(genesis).unwrap()).unwrap();
        let setup = Self { dir };
        // A database with the genesis in it, as a node leaves it (`re-execute` opens one and makes none). `init` builds no EVM, so it takes any genesis.
        let output = setup.run(&["init"], &[]);
        assert!(output.status.success(), "init failed: {}", text(&output));
        setup
    }

    /// `command` is the command's own words (`stage unwind`); the chain and the datadir come after them, and `then` after those (a nested subcommand takes no option of its parent).
    fn run(&self, command: &[&str], then: &[&str]) -> Output {
        let genesis: &Path = &self.dir.join("genesis.json");
        Command::new(env!("CARGO_BIN_EXE_ostia-reth"))
            .args(["--log.file.max-files", "0", "--color", "never"])
            .args(command)
            .arg("--chain")
            .arg(genesis)
            .arg("--datadir")
            .arg(self.dir.join("data"))
            .args(then)
            .output()
            .expect("the binary runs")
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn text(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

fn good_rule_set() -> Value {
    json!([{"rev": 1, "time": 1000, "mldsa65Gas": 66200, "mldsa87Gas": 112600}])
}

#[test]
fn commands_that_build_the_evm_stop_on_an_invalid_genesis_field_and_name_it() {
    let broken = json!([{"rev": 1, "time": 1000, "mldsa87Gas": 112600}]);
    for (name, command, then) in [("unwind", &["stage", "unwind"][..], &["to-block", "0"][..]), ("re-execute", &["re-execute"][..], &[][..])] {
        let setup = Setup::new(name, &genesis(broken.clone()));
        let output = setup.run(command, then);
        let said = text(&output);
        assert!(!output.status.success(), "{name} ran on a genesis whose ostiaFrames lacks mldsa65Gas: {said}");
        assert!(said.contains("ostiaFrames"), "{name}: the stop does not name the field: {said}");
    }
}

#[test]
fn a_command_runs_on_a_valid_genesis_with_ostia_frames() {
    let setup = Setup::new("valid", &genesis(good_rule_set()));
    let output = setup.run(&["stage", "unwind"], &["to-block", "0"]);
    assert!(output.status.success(), "stage unwind on an empty database failed: {}", text(&output));
}
