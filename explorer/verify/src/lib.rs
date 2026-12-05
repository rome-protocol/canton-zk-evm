// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The sidecar's block check, for a browser.
//!
//! `zk_sidecar::verify` is the one function each confirmer's sidecar runs on a block. This crate
//! builds it, unchanged, for WebAssembly and gives it a plain C interface, so the build needs only
//! Rust's `wasm32-unknown-unknown` target and no other tool.
//!
//! The caller copies its input into the module's memory with `alloc`, calls `verify_block`, reads
//! the answer's length from the result and its bytes from `answer_ptr`, and gives its input back
//! with `dealloc`. The answer stays where it is until the next call.

use sha2::{Digest, Sha256};
use std::cell::RefCell;
use zk_sidecar::{hex, verify, verify3, Config, Key, MemorySource, Release};

/// The sidecar's answer to `line` (`proofHex,headerHex,txsHex`) under the two pins, with the proof
/// checked as `release`'s.
pub fn answer(program_vk: [u8; 32], root_c: [u8; 32], release: Release, line: &[u8]) -> String {
    match std::str::from_utf8(line) {
        Ok(line) => verify(&Config::for_release(program_vk, root_c, release), line),
        Err(_) => "no malformed input".to_string(),
    }
}

/// Bytes of one key in the list `verify_keys` takes: the program key (32), the ZisK release root (32),
/// the kind byte (0 is PLONK on ZisK 1.3.1, 1 is PLONK on 1.3.2, 2 is PLONK on 1.4.0, 3 is the plain
/// STARK on 1.4.0), the first block the key is for and the block it is no longer for, each 8 bytes
/// little-endian. The end `u64::MAX` means no end, and a first block of 0 means from the start.
pub const KEY_BYTES: usize = 81;

/// The keys of `bytes`, which is a whole number of `KEY_BYTES`.
fn keys_of(bytes: &[u8]) -> Result<Vec<Key>, String> {
    if bytes.is_empty() || !bytes.len().is_multiple_of(KEY_BYTES) {
        return Err("malformed keys".to_string());
    }
    bytes
        .chunks(KEY_BYTES)
        .map(|k| {
            let (program_vk, root_c) = (k[..32].try_into().unwrap(), k[32..64].try_into().unwrap());
            let key = match k[64] {
                3 => Key::stark(program_vk, root_c),
                code => Key::new(
                    program_vk,
                    root_c,
                    Release::from_code(code).ok_or("unknown ZisK release")?,
                ),
            };
            let first = u64::from_le_bytes(k[65..73].try_into().unwrap());
            let until = u64::from_le_bytes(k[73..81].try_into().unwrap());
            let key = if first > 0 {
                key.from_block(first)
            } else {
                key
            };
            Ok(if until != u64::MAX {
                key.before_block(until)
            } else {
                key
            })
        })
        .collect()
}

/// The sidecar's answer when its key list is `keys` (see `KEY_BYTES`): the same list rules, the
/// same kind rules (a PLONK proof is refused for a block in a STARK range, and the other way
/// round), the same checks. With no `proof` the line is `proofHex,headerHex,txsHex` and the PLONK
/// proof in it is checked as `verify` does; with a `proof` (the bytes of a block's STARK) the line
/// is `headerHex,txsHex` and the answer is `verify3`'s, for a source that holds that proof under
/// its own SHA-256, the way a sidecar finds it.
pub fn answer_keys(keys: &[u8], proof: &[u8], line: &[u8]) -> String {
    let cfg = match keys_of(keys).and_then(Config::with_keys) {
        Ok(cfg) => cfg,
        Err(why) => return format!("no {why}"),
    };
    let Ok(line) = std::str::from_utf8(line) else {
        return "no malformed input".to_string();
    };
    if proof.is_empty() {
        return verify(&cfg, line);
    }
    let Some((header, txs)) = line.split_once(',') else {
        return "no malformed input".to_string();
    };
    let mut source = MemorySource::new();
    let sha = hex(&source.put(proof.to_vec()));
    // `verify3`'s line: H, the SHA-256 of B, then B, which is the proof's hash, the length-prefixed
    // header and the transactions.
    let body = format!("{sha}{:010}{header}{txs}", header.len());
    let line = format!("{}{body}", hex(&Sha256::digest(body.as_bytes())));
    verify3(&cfg, &source, &line)
}

thread_local! {
    static ANSWER: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Room for `len` bytes of the caller's input. Give it back with `dealloc`, with the same `len`.
#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut buf = Vec::<u8>::with_capacity(len);
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr
}

/// Gives back what `alloc(len)` returned.
///
/// # Safety
/// `ptr` must come from `alloc(len)` and must not be used again.
#[no_mangle]
pub unsafe extern "C" fn dealloc(ptr: *mut u8, len: usize) {
    drop(Vec::from_raw_parts(ptr, 0, len));
}

/// Runs the check and returns the length of the answer, which `answer_ptr` points to.
/// `pins` is 65 bytes: the program key, then the ZisK release root, then the ZisK release (0 is
/// 1.3.1, 1 is 1.3.2). `line` is `line_len` bytes.
///
/// # Safety
/// `pins` must point to 65 readable bytes and `line` to `line_len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn verify_block(pins: *const u8, line: *const u8, line_len: usize) -> usize {
    let pins = std::slice::from_raw_parts(pins, 65);
    let line = std::slice::from_raw_parts(line, line_len);
    let text = match Release::from_code(pins[64]) {
        Some(release) => answer(
            pins[..32].try_into().unwrap(),
            pins[32..64].try_into().unwrap(),
            release,
            line,
        ),
        None => "no unknown ZisK release".to_string(),
    };
    ANSWER.with(|a| {
        *a.borrow_mut() = text;
        a.borrow().len()
    })
}

/// Runs the check on a list of keys (`KEY_BYTES` each, `keys_len` bytes in all), a block's STARK proof
/// (`proof_len` bytes, none for a PLONK block) and `line`: `proofHex,headerHex,txsHex` when there
/// is no proof, `headerHex,txsHex` when there is one. Returns the length of the answer, which
/// `answer_ptr` points to. `verify_block` is as it was: this is the way to a STARK and to the
/// sidecar's own refusals by kind.
///
/// # Safety
/// Each pointer must point to as many readable bytes as its length says (a length of 0 may point anywhere that is not null).
#[no_mangle]
pub unsafe extern "C" fn verify_keys(
    keys: *const u8,
    keys_len: usize,
    proof: *const u8,
    proof_len: usize,
    line: *const u8,
    line_len: usize,
) -> usize {
    let text = answer_keys(
        std::slice::from_raw_parts(keys, keys_len),
        std::slice::from_raw_parts(proof, proof_len),
        std::slice::from_raw_parts(line, line_len),
    );
    ANSWER.with(|a| {
        *a.borrow_mut() = text;
        a.borrow().len()
    })
}

/// Where the last answer's bytes are.
#[no_mangle]
pub extern "C" fn answer_ptr() -> *const u8 {
    ANSWER.with(|a| a.borrow().as_ptr())
}
