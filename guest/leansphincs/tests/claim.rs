// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// The claim form of 0x81a3: `0x28 0x28 || key || message || signature`, 6,854 bytes.
mod common;
use common::kat;
use ostia_leansphincs::claim::verify_claim;

#[test]
fn the_good_claim_is_accepted() {
    let claim = kat().claim();
    assert_eq!((claim.len(), claim[..2].to_vec()), (6854, vec![0x28, 0x28]));
    assert!(verify_claim(&claim));
}

#[test]
fn a_short_claim_is_refused() {
    let claim = kat().claim();
    for len in [0, 1, 2, 81, 82, 6853] {
        assert!(!verify_claim(&claim[..len]), "{len} bytes");
    }
}

#[test]
fn a_long_claim_is_refused() {
    let mut claim = kat().claim();
    claim.push(0);
    assert!(!verify_claim(&claim));
}

#[test]
fn a_wrong_prefix_is_refused() {
    let claim = kat().claim();
    for prefix in [[40, 41], [41, 40], [36, 32], [32, 32]] {
        let mut c = claim.clone();
        c[..2].copy_from_slice(&prefix);
        assert!(!verify_claim(&c), "{prefix:?}");
    }
}

#[test]
fn the_144_bit_form_of_the_earlier_draft_is_refused() {
    // 0x24 0x20 || a 36-byte key || a 32-byte message || a 5,646-byte signature: 5,716 bytes, cut from the known answer's fields.
    let v = kat();
    let form = [
        &[0x24u8, 0x20][..],
        &v.key[..36],
        &v.message[..32],
        &v.signature[..5646],
    ]
    .concat();
    assert_eq!(form.len(), 5716);
    assert!(!verify_claim(&form));
}
