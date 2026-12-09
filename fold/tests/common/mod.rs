// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! What the tests share: a stand-in family, the test leaves, the test keys, and `SPEC.md` section
//! 5's definition of the BLAKE3 hash computed apart from ZisK's code.

#![allow(dead_code)]

use sha2::{Digest, Sha256};
use zk_fold::{leaf_slots, prefixes, window_outputs, Family, Outputs, Words, P};

/// Not the fold's family: SHA-256 of the elements' little-endian bytes, its four words reduced
/// mod p. The structural checks run over it as well as over BLAKE3, so they hold for any hash.
pub struct StandIn;

impl Family for StandIn {
    fn name(&self) -> &'static str {
        "stand-in"
    }
    fn linear_hash(&self, input: &[u64]) -> Words {
        let mut h = Sha256::new();
        for x in input {
            h.update(x.to_le_bytes());
        }
        let d = h.finalize();
        core::array::from_fn(|i| u64::from_le_bytes(d[8 * i..8 * i + 8].try_into().unwrap()) % P)
    }
}

/// `SPEC.md` section 5's `H`, with BLAKE3's own crate and none of ZisK's code: each element's
/// canonical value as 8 little-endian bytes, BLAKE3-256 of those bytes, the digest as four
/// little-endian words, each reduced below p by one subtraction.
pub fn spec_h(input: &[u64]) -> Words {
    let mut bytes = Vec::with_capacity(8 * input.len());
    for &x in input {
        bytes.extend_from_slice(&(x % P).to_le_bytes());
    }
    let d = blake3::hash(&bytes);
    let d = d.as_bytes();
    core::array::from_fn(|i| {
        let w = u64::from_le_bytes(d[8 * i..8 * i + 8].try_into().unwrap());
        if w >= P {
            w - P
        } else {
            w
        }
    })
}

/// The test leaves of `SPEC.md` section 12: SHA-256 of the ASCII text `ostia-fold-acc-v1 leaf <i>`.
pub fn leaf(i: usize) -> [u8; 32] {
    Sha256::digest(format!("ostia-fold-acc-v1 leaf {i}")).into()
}

/// The window of the test leaves 1 to `n`.
pub fn window(n: usize) -> Vec<[u8; 32]> {
    (1..=n).map(leaf).collect()
}

/// The test program key of `SPEC.md` section 12: the SHA-256 of the ASCII text
/// `ostia-fold-acc-v1 programVK`, as words. The guest's own program key under the BLAKE3 key, which
/// the circuit holds, is `FOLD_PROGRAM_VK` of `PINS` (section 15); the accumulator does not depend on it.
pub const PVK: Words = [
    0xbf8e_5f4f_cec6_6811,
    0x35ba_fb21_8cb0_d12b,
    0x065f_89d5_1156_129d,
    0x891f_7425_c66a_e338,
];

/// The root of the release's BLAKE3 final circuit, `VADCOP_FINAL_VK_BLAKE3` of ZisK's verifier at
/// the pinned commit (`tests/layout.rs` checks it against the verifier).
pub const ROOT: Words = [
    0xedf3_a1f8_10d9_5764,
    0xe99c_0db7_affc_5291,
    0x8f3b_bc74_44f2_2289,
    0x1d16_7589_7a63_cb2d,
];

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn bytes32(hex: &str) -> [u8; 32] {
    let hex = hex.trim().trim_start_matches("0x");
    assert_eq!(hex.len(), 64, "{hex}");
    core::array::from_fn(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
}

/// The folder of the ZisK checkout `zisk-verifier` is built from, which `cargo metadata --locked`
/// names: the commit `PINS` names as `ZISK_COMMIT`.
pub fn zisk_checkout() -> std::path::PathBuf {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = std::process::Command::new(cargo)
        .args(["metadata", "--locked", "--format-version", "1"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo metadata runs");
    assert!(out.status.success(), "cargo metadata --locked failed");
    let meta: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let manifest = meta["packages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "zisk-verifier")
        .expect("zisk-verifier is a dependency")["manifest_path"]
        .as_str()
        .unwrap()
        .to_owned();
    // The crate is the checkout's verifier/ folder.
    let root = std::path::Path::new(&manifest)
        .parent()
        .and_then(|p| p.parent())
        .unwrap()
        .to_owned();
    assert!(root.join("Cargo.lock").is_file(), "{}", root.display());
    root
}

/// Every step of the test windows, and steps over values a leaf never carries (a fold's
/// outputs, elements near p), which the circuit hashes as well (`SPEC.md` section 7).
pub fn circuit_inputs(f: &dyn Family) -> Vec<(Words, Outputs)> {
    let mut out = Vec::new();
    let windows: Vec<Vec<[u8; 32]>> = vec![
        vec![[0u8; 32], [0xffu8; 32], core::array::from_fn(|i| i as u8)],
        window(8),
    ];
    for hs in &windows {
        let acc = prefixes(f, hs);
        for (i, h) in hs.iter().enumerate() {
            out.push((acc[i], leaf_slots(h)));
        }
    }
    let keys = [P - 1, P - 2, 1, 0];
    let fold = window_outputs(f, &window(5), &keys, &keys).unwrap();
    out.push(([P - 1; 4], fold));
    out.push(([1, 2, 3, 4], core::array::from_fn(|i| P - 1 - i as u64)));
    out
}
