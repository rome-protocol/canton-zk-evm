// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The tool's exit code, as the builder reads it (prover/make-input.sh): 1 only for the tool's own verdict on the block (it does not decode, has bytes after its
//! end, does not encode again to the bytes it was read from, or a key of a transaction cannot be recovered); 74 for everything else that stops it before or
//! after that (usage, reading or writing a file, JSON that does not parse, a block file that holds no block, such as `null`); 0 when the input is made.
use alloy_genesis::Genesis;
use alloy_primitives::hex;
use guest_reth::RethInputPublic;
use std::path::{Path, PathBuf};
use std::process::Command;

const SETUP: i32 = 74;
const VERDICT: i32 = 1;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("cze-make-input-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }
    fn file(&self, name: &str, bytes: &[u8]) -> String {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path.to_str().unwrap().to_string()
    }
    fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_string()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pinned() -> Vec<u8> {
    let hex = std::fs::read_to_string(format!("{}/../../guest/fixtures/public-input-stock.hex", env!("CARGO_MANIFEST_DIR"))).unwrap();
    hex::decode(hex.trim()).unwrap()
}

/// The guest's pinned block as `debug_getRawBlock` gives it, and the chain config that goes with it.
fn block_and_genesis() -> (Vec<u8>, Vec<u8>) {
    let read = RethInputPublic::deserialize(&pinned()).unwrap();
    let genesis = Genesis { config: read.chain_config.clone(), ..Default::default() };
    (alloy_rlp::encode(&read.block), serde_json::to_vec(&genesis).unwrap())
}

const WITNESS: &[u8] = br#"{"state":[],"codes":[],"keys":[],"headers":[]}"#;

fn run(args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_cze-make-input")).args(args).output().unwrap();
    (out.status.code().expect("the tool ended with a code, not a signal"), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// The tool on a block file with the given bytes, a good witness and a good genesis, writing to a folder that exists.
fn run_on_block(name: &str, block: &[u8]) -> (i32, String) {
    let dir = Dir::new(name);
    let (_, genesis) = block_and_genesis();
    let (block, witness, genesis, out) = (dir.file("block", block), dir.file("witness.json", WITNESS), dir.file("genesis.json", &genesis), dir.path("input.bin"));
    run(&[&block, &witness, &genesis, &out])
}

fn hex_of(bytes: &[u8]) -> Vec<u8> {
    format!("0x{}", hex::encode(bytes)).into_bytes()
}

#[test]
fn a_good_block_ends_with_0_and_writes_the_guests_pinned_bytes() {
    let dir = Dir::new("good");
    let (block, genesis) = block_and_genesis();
    let (block, witness, genesis, out, prefix) =
        (dir.file("block", &hex_of(&block)), dir.file("witness.json", WITNESS), dir.file("genesis.json", &genesis), dir.path("input.bin"), dir.path("slices"));
    let (code, stderr) = run(&[&block, &witness, &genesis, &out, &prefix]);
    assert_eq!(code, 0, "{stderr}");
    assert!(Path::new(&out).exists());
    assert_eq!(std::fs::read(format!("{prefix}.public")).unwrap(), pinned());
}

#[test]
fn usage_ends_with_the_setup_code() {
    let dir = Dir::new("usage");
    let one = dir.file("a", b"x");
    for args in [vec![], vec![one.as_str()], vec![one.as_str(), one.as_str(), one.as_str(), one.as_str(), one.as_str(), one.as_str()]] {
        let (code, stderr) = run(&args);
        assert_eq!(code, SETUP, "{args:?}: {stderr}");
        assert!(stderr.contains("usage"), "{stderr}");
    }
}

#[test]
fn a_file_that_is_missing_ends_with_the_setup_code() {
    let dir = Dir::new("missing");
    let (block, genesis) = block_and_genesis();
    let (block, witness, genesis_file, out) = (dir.file("block", &hex_of(&block)), dir.file("witness.json", WITNESS), dir.file("genesis.json", &genesis), dir.path("input.bin"));
    let gone = dir.path("gone");
    assert_eq!(run(&[&gone, &witness, &genesis_file, &out]).0, SETUP, "the block file");
    assert_eq!(run(&[&block, &gone, &genesis_file, &out]).0, SETUP, "the witness file");
    assert_eq!(run(&[&block, &witness, &gone, &out]).0, SETUP, "the genesis file");
}

#[test]
fn an_output_path_that_cannot_be_written_ends_with_the_setup_code() {
    let dir = Dir::new("unwritable");
    let (block, genesis) = block_and_genesis();
    let (block, witness, genesis) = (dir.file("block", &hex_of(&block)), dir.file("witness.json", WITNESS), dir.file("genesis.json", &genesis));
    // a folder that is a file: nothing can be made under it
    let no_folder = format!("{block}/input.bin");
    assert_eq!(run(&[&block, &witness, &genesis, &no_folder]).0, SETUP, "the input");
    let prefix = format!("{block}/slices");
    assert_eq!(run(&[&block, &witness, &genesis, &dir.path("input.bin"), &prefix]).0, SETUP, "the slices");
}

#[test]
fn json_that_does_not_parse_ends_with_the_setup_code() {
    let dir = Dir::new("json");
    let (block, genesis) = block_and_genesis();
    let (block, witness, genesis_file, out) = (dir.file("block", &hex_of(&block)), dir.file("witness.json", WITNESS), dir.file("genesis.json", &genesis), dir.path("input.bin"));
    let bad = dir.file("bad.json", b"{not json");
    assert_eq!(run(&[&block, &bad, &genesis_file, &out]).0, SETUP, "the witness");
    assert_eq!(run(&[&block, &witness, &bad, &out]).0, SETUP, "the genesis");
    let object = dir.file("object", b"{\"hash\":");
    assert_eq!(run(&[&object, &witness, &genesis_file, &out]).0, SETUP, "the block as a JSON object");
}

#[test]
fn a_block_file_that_holds_no_block_ends_with_the_setup_code() {
    // `debug_getRawBlock` answers null for a block the node does not have: the file holds the word, and that says nothing about any block
    for (name, bytes) in [("null", &b"null"[..]), ("null with a line end", b"null\n"), ("empty", b""), ("not hex", b"0xzz"), ("text", b"no such block")] {
        let (code, stderr) = run_on_block(name, bytes);
        assert_eq!(code, SETUP, "{name}: {stderr}");
    }
}

#[test]
fn the_tools_verdict_on_the_block_ends_with_1() {
    let (block, _) = block_and_genesis();
    let (code, stderr) = run_on_block("cut", &hex_of(&block[..block.len() - 1]));
    assert_eq!((code, stderr.contains("does not decode")), (VERDICT, true), "cut short: {stderr}");
    let mut longer = block.clone();
    longer.push(0);
    let (code, stderr) = run_on_block("longer", &hex_of(&longer));
    assert_eq!((code, stderr.contains("after its end")), (VERDICT, true), "bytes after its end: {stderr}");
    assert_eq!(run_on_block("not a block", &hex_of(&[0x01])).0, VERDICT, "not a block");
}
