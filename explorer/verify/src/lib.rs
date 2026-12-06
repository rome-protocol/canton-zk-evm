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
//!
//! There are two builds of it. Without the `stark` feature (the default) the module holds the PLONK
//! check only, which is what the Verify button has always downloaded: `alloc`, `dealloc`,
//! `verify_block` for the three PLONK releases, and `answer_ptr`. With the `stark` feature the module
//! also holds the STARK check (the sidecar's `verify3`, which brings ZisK's STARK verifier with it,
//! most of the file's size): release byte 3 of `verify_block`, `verify_keys` and `verify_fold`. The
//! page loads the second only for a block of a STARK range, so a PLONK block downloads no more than it
//! did before.

#[cfg(feature = "stark")]
use sha2::{Digest, Sha256};
use std::cell::RefCell;
#[cfg(feature = "stark")]
use zk_sidecar::{hex, verify3, verify_fold as sidecar_verify_fold, Key, MemorySource};
use zk_sidecar::{verify, Config, Release};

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
#[cfg(feature = "stark")]
pub const KEY_BYTES: usize = 81;

/// The keys of `bytes`, which is a whole number of `KEY_BYTES`.
#[cfg(feature = "stark")]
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
#[cfg(feature = "stark")]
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
    answer_stark(&cfg, proof, line)
}

/// `verify3`'s answer under `cfg` for a block's STARK `proof` and `line` (`headerHex,txsHex`), for a
/// source that holds that proof under its own SHA-256, the way a sidecar finds it.
#[cfg(feature = "stark")]
fn answer_stark(cfg: &Config, proof: &[u8], line: &str) -> String {
    let Some((header, txs)) = line.split_once(',') else {
        return "no malformed input".to_string();
    };
    let mut source = MemorySource::new();
    let sha = hex(&source.put(proof.to_vec()));
    // `verify3`'s line: H, the SHA-256 of B, then B, which is the proof's hash, the length-prefixed
    // header and the transactions.
    let body = format!("{sha}{:010}{header}{txs}", header.len());
    let line = format!("{}{body}", hex(&Sha256::digest(body.as_bytes())));
    verify3(cfg, &source, &line)
}

/// The release byte of `verify_block`'s `pins` for the plain STARK on ZisK 1.4.0 (0 to 2 are the PLONK releases).
pub const STARK_RELEASE: u8 = 3;

/// The sidecar's answer to a block proven with the plain STARK, under the leaf pins (a STARK key
/// valid for every block, the sidecar's list of one kind with no range): `line` is
/// `headerHex,txsHex` and the proof is passed apart from it, as `verify_block` takes it.
#[cfg(feature = "stark")]
pub fn answer_stark_pins(
    program_vk: [u8; 32],
    root_c: [u8; 32],
    proof: &[u8],
    line: &[u8],
) -> String {
    let Ok(line) = std::str::from_utf8(line) else {
        return "no malformed input".to_string();
    };
    if proof.is_empty() {
        return "no the proof is not available".to_string();
    }
    match Config::with_keys(vec![Key::stark(program_vk, root_c)]) {
        Ok(cfg) => answer_stark(&cfg, proof, line),
        Err(why) => format!("no {why}"),
    }
}

/// The text length of `count` block hashes (64 hex digits each); None when it does not fit in 32 bits. Checked in u32, which is the width of wasm32's usize, so that
/// a count whose product wraps there (67108864 gives 0) is refused on every target, as the sidecar's own length check refuses it.
#[cfg(feature = "stark")]
fn window_hashes_len(count: u32) -> Option<usize> {
    count.checked_mul(64).map(|n| n as usize)
}

/// The sidecar's `verifyFold` line for a window: `line` is `first,count,hashes` (the window's first block, its block count and the `count` block hashes, 64 lowercase hex digits
/// each, in order), and the proof goes in the sidecar's line as hex behind its length. The chain id of that line is read and not used by the sidecar, so it is zero here.
#[cfg(feature = "stark")]
fn fold_line(keys: [&[u8; 32]; 3], proof: &[u8], line: &str) -> Result<String, &'static str> {
    let mut parts = line.splitn(3, ',');
    let (first, count, hashes) = (parts.next(), parts.next(), parts.next());
    let digits = |s: Option<&str>| -> Option<u32> {
        let s = s?;
        (!s.is_empty() && s.len() <= 9 && s.bytes().all(|c| c.is_ascii_digit()))
            .then(|| s.parse().ok())
            .flatten()
    };
    let (Some(first), Some(count), Some(hashes)) = (digits(first), digits(count), hashes) else {
        return Err("malformed input");
    };
    let lower_hex = |s: &str| s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'));
    if !lower_hex(hashes) || window_hashes_len(count) != Some(hashes.len()) {
        return Err("malformed input");
    }
    let proof_hex = hex(proof);
    let body = format!(
        "{:020}{first:010}{count:010}{}{}{}{:010}{proof_hex}{hashes}",
        0,
        hex(keys[0]),
        hex(keys[1]),
        hex(keys[2]),
        proof_hex.len()
    );
    Ok(format!("{}{body}", hex(&Sha256::digest(body.as_bytes()))))
}

/// The answer to a fold of a window of blocks, which is checked under the leaf pins (the program
/// key and root of the STARK range the window lies in, as `verify_block` takes them with release
/// byte 3) and the `fold_root` of the fold circuit, apart from them. The two keys are held to the
/// sidecar's list rules (a fold range lies inside one STARK range with the same keys), then the
/// answer is the sidecar's `verifyFold` for that list: `ok <programVK> <rootC> <foldRoot> <first>
/// <count>`, or `no` and the reason. Both ranges are every block, so a window never crosses a switch here.
#[cfg(feature = "stark")]
pub fn answer_fold(pins: &[u8; 65], fold_root: [u8; 32], proof: &[u8], line: &[u8]) -> String {
    if pins[64] != STARK_RELEASE {
        return "no a fold is checked under the leaf pins of a STARK range (release byte 3)"
            .to_string();
    }
    let (program_vk, root_c): ([u8; 32], [u8; 32]) = (
        pins[..32].try_into().unwrap(),
        pins[32..64].try_into().unwrap(),
    );
    // Both keys carry a range (a list that mixes kinds gives every key one); this one is every block.
    let keys = vec![
        Key::stark(program_vk, root_c).before_block(u64::MAX),
        Key::fold(program_vk, root_c, fold_root).before_block(u64::MAX),
    ];
    let cfg = match Config::with_keys(keys) {
        Ok(cfg) => cfg,
        Err(why) => return format!("no {why}"),
    };
    if proof.is_empty() {
        return "no the proof is not available".to_string();
    }
    let Ok(line) = std::str::from_utf8(line) else {
        return "no malformed input".to_string();
    };
    match fold_line([&program_vk, &root_c, &fold_root], proof, line) {
        Ok(line) => sidecar_verify_fold(&cfg, &line),
        Err(why) => format!("no {why}"),
    }
}

/// What the PLONK-only build answers to release byte 3: the STARK check is in the other build of this module.
#[cfg(not(feature = "stark"))]
pub const NO_STARK_CHECK: &str = "no the STARK check is not in this module";

#[cfg(feature = "stark")]
fn stark_pins_answer(program_vk: [u8; 32], root_c: [u8; 32], proof: &[u8], line: &[u8]) -> String {
    answer_stark_pins(program_vk, root_c, proof, line)
}

#[cfg(not(feature = "stark"))]
fn stark_pins_answer(_: [u8; 32], _: [u8; 32], _: &[u8], _: &[u8]) -> String {
    NO_STARK_CHECK.to_string()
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
/// `pins` is 65 bytes: the program key, then the ZisK release root, then the release byte (0 is
/// ZisK 1.3.1 PLONK, 1 is 1.3.2 PLONK, 2 is 1.4.0 PLONK, 3 is the plain STARK on 1.4.0).
/// For a PLONK release, `line` is `proofHex,headerHex,txsHex` (`line_len` bytes) and `proof_len`
/// is 0. For release byte 3, the proof (the bytes of the block's STARK, at most 1 MiB) is passed
/// apart from the line, at `proof` for `proof_len` bytes, and `line` is `headerHex,txsHex`. Byte 3 is
/// answered by the build with the `stark` feature; the PLONK-only build answers `NO_STARK_CHECK`.
///
/// # Safety
/// `pins` must point to 65 readable bytes, `line` to `line_len` readable bytes and `proof` to
/// `proof_len` readable bytes (a length of 0 may point anywhere that is not null).
#[no_mangle]
pub unsafe extern "C" fn verify_block(
    pins: *const u8,
    line: *const u8,
    line_len: usize,
    proof: *const u8,
    proof_len: usize,
) -> usize {
    let pins = std::slice::from_raw_parts(pins, 65);
    let line = std::slice::from_raw_parts(line, line_len);
    let proof = if proof_len == 0 {
        &[][..]
    } else {
        std::slice::from_raw_parts(proof, proof_len)
    };
    let (program_vk, root_c) = (
        pins[..32].try_into().unwrap(),
        pins[32..64].try_into().unwrap(),
    );
    let text = if pins[64] == STARK_RELEASE {
        stark_pins_answer(program_vk, root_c, proof, line)
    } else {
        match Release::from_code(pins[64]) {
            // A PLONK proof is in the line: a proof passed apart is not one.
            Some(_) if !proof.is_empty() => "no malformed input".to_string(),
            Some(release) => answer(program_vk, root_c, release, line),
            None => "no unknown ZisK release".to_string(),
        }
    };
    ANSWER.with(|a| {
        *a.borrow_mut() = text;
        a.borrow().len()
    })
}

#[cfg(feature = "stark")]
/// Runs the check on a fold of a window of blocks, under the leaf pins and the fold circuit's root
/// apart: `pins` is 65 bytes as `verify_block` takes them, with release byte 3 (the leaves are
/// STARK proofs), `fold_root` is 32 bytes, `proof` the fold's STARK (`proof_len` bytes) and `line`
/// the window as `first,count,hashes` (see `answer_fold`). Returns the length of the answer, which
/// `answer_ptr` points to: the sidecar's `verifyFold` answer.
///
/// # Safety
/// `pins` must point to 65 readable bytes, `fold_root` to 32, `proof` to `proof_len` and `line` to
/// `line_len` (a length of 0 may point anywhere that is not null).
#[no_mangle]
pub unsafe extern "C" fn verify_fold(
    pins: *const u8,
    fold_root: *const u8,
    proof: *const u8,
    proof_len: usize,
    line: *const u8,
    line_len: usize,
) -> usize {
    let text = answer_fold(
        std::slice::from_raw_parts(pins, 65).try_into().unwrap(),
        std::slice::from_raw_parts(fold_root, 32)
            .try_into()
            .unwrap(),
        if proof_len == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(proof, proof_len)
        },
        if line_len == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(line, line_len)
        },
    );
    ANSWER.with(|a| {
        *a.borrow_mut() = text;
        a.borrow().len()
    })
}

#[cfg(feature = "stark")]
/// Runs the check on a list of keys (`KEY_BYTES` each, `keys_len` bytes in all), a block's STARK proof
/// (`proof_len` bytes, none for a PLONK block) and `line`: `proofHex,headerHex,txsHex` when there
/// is no proof, `headerHex,txsHex` when there is one. Returns the length of the answer, which
/// `answer_ptr` points to. `verify_block` takes one STARK key valid for every block; this takes
/// the ranges, and so the sidecar's own refusals by kind.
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

#[cfg(all(test, feature = "stark"))]
mod tests {
    use super::*;

    #[test]
    fn a_window_whose_hash_text_length_wraps_in_32_bits_is_malformed() {
        assert_eq!(window_hashes_len(2), Some(128));
        assert_eq!(window_hashes_len(67_108_863), Some(4_294_967_232));
        // 67108864 * 64 is 2^32: unchecked, it is 0 on wasm32 and an empty hash list would pass for 67108864 blocks.
        assert_eq!(window_hashes_len(67_108_864), None);
        assert_eq!(window_hashes_len(999_999_999), None);
        let line = "1,67108864,";
        assert_eq!(
            fold_line([&[0; 32], &[0; 32], &[0; 32]], &[1], line),
            Err("malformed input")
        );
    }
}
