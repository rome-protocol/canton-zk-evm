// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// The verifier against two outside sources: the frame EIP-8141 publishes (assets/eip-8141/mixed-signatures.json), and the answers of the spec's own file (formal/Tests/Spec.lean of ethereum/lean-sphincs, the scheme the EIP pins).
mod common;
use common::unhex;
use ostia_leansphincs::claim::verify_claim;
use ostia_leansphincs::{verify, MESSAGE_LEN, PUB_KEY_SIZE, SIG_SIZE};

const FRAME: &str = include_str!("data/eip8141-mixed-signatures.json");
const SPEC: &str = include_str!("data/lean-sphincs-Tests-Spec.lean");

/// The string value of `"key": "..."` (no escapes in the file).
fn json_string(key: &str) -> &str {
    let at = FRAME.find(&format!("\"{key}\": \"")).unwrap() + key.len() + 5;
    &FRAME[at..at + FRAME[at..].find('"').unwrap()]
}

/// The string values of `"resolvedClaims": [ ... ]`, without the `0x`.
fn resolved_claims() -> Vec<&'static str> {
    let at = FRAME.find("\"resolvedClaims\": [").unwrap();
    let list = &FRAME[at..at + FRAME[at..].find(']').unwrap()];
    list.split('"')
        .skip(3)
        .step_by(2)
        .map(|s| s.strip_prefix("0x").unwrap())
        .collect()
}

/// The value of `def <name> : Bytes := hex "..."` or `hex ("..." ++ "...")`: the hex digits between quotes, up to the closing parenthesis.
fn lean_bytes(name: &str) -> Vec<u8> {
    let head = format!("def {name} : Bytes := hex ");
    let at = SPEC.find(&head).unwrap() + head.len();
    // One quoted string ends at its closing quote; a parenthesised group of `++` strings, at its `)`.
    let single = SPEC[at..].starts_with('"');
    let mut hex = String::new();
    let mut quoted = false;
    for c in SPEC[at..].chars() {
        match c {
            '"' if quoted && single => break,
            '"' => quoted = !quoted,
            ')' if !quoted => break,
            c if quoted => hex.push(c),
            _ => {}
        }
    }
    unhex(&hex)
}

/// The message of the spec's file: `ramp 40` plus 0xa0 (derived, like the known answer's message).
fn spec_message() -> Vec<u8> {
    (0..MESSAGE_LEN).map(|i| 0xa0 + i as u8).collect()
}

fn claim_of(key: &[u8], message: &[u8], signature: &[u8]) -> Vec<u8> {
    [&[40u8, 40][..], key, message, signature].concat()
}

fn flipped(input: &[u8], at: usize) -> Vec<u8> {
    let mut f = input.to_vec();
    f[at] ^= 1;
    f
}

/// The 0x81a3 input of the frame: the resolved claim (`28 28 || key || wideSigHash`), then the 6,772 signature bytes that follow `28 28 || key || 40 zero bytes` in the raw transaction.
fn frame_input() -> Vec<u8> {
    let claim = unhex(resolved_claims()[1]);
    assert_eq!(claim.len(), 2 + PUB_KEY_SIZE + MESSAGE_LEN);
    assert_eq!(claim[..2], [0x28, 0x28]);
    // The frame carries 40 zero bytes for the message; the check takes the resolved one.
    assert_eq!(
        claim[2 + PUB_KEY_SIZE..],
        unhex(&json_string("wideSigHash")[2..])
    );

    let raw = unhex(&json_string("rawTransaction")[2..]);
    let lead = [&[0xb9, 0x1a, 0xc6][..], &claim[..2 + PUB_KEY_SIZE]].concat();
    let starts: Vec<usize> = (0..raw.len() - lead.len())
        .filter(|&i| raw[i..].starts_with(&lead))
        .collect();
    assert_eq!(starts.len(), 1);
    let after = starts[0] + lead.len();
    assert_eq!(raw[after..after + MESSAGE_LEN], [0u8; MESSAGE_LEN]);
    let input = [
        &claim[..],
        &raw[after + MESSAGE_LEN..after + MESSAGE_LEN + SIG_SIZE],
    ]
    .concat();
    assert_eq!(input.len(), 6854);
    input
}

#[test]
fn the_frame_of_the_eip_is_accepted() {
    let input = frame_input();
    let (key, message, signature) = (&input[2..42], &input[42..82], &input[82..]);
    assert!(verify(key, message, signature));
    assert!(verify_claim(&input));
    // The message the frame carries (zeros) is not what was signed.
    assert!(!verify(key, &[0u8; MESSAGE_LEN], signature));
}

#[test]
fn one_flipped_bit_of_the_frame_is_refused() {
    let input = frame_input();
    assert!(verify_claim(&input));
    for at in [2, 22, 41, 42, 62, 81, 82, 3468, 6853] {
        assert!(!verify_claim(&flipped(&input, at)), "byte {at}");
    }
}

/// Each case's `#guard` line is in the file, so the verdict asked of the verifier is the one the spec's file states.
fn in_spec(guard: &str) {
    assert!(SPEC.lines().any(|l| l == guard), "{guard}");
}

fn check(key: &[u8], message: &[u8], signature: &[u8], want: bool) {
    assert_eq!(verify(key, message, signature), want);
    assert_eq!(verify_claim(&claim_of(key, message, signature)), want);
}

#[test]
fn the_accepts_of_the_spec_are_accepted() {
    let message = spec_message();
    let (key, signature) = (lean_bytes("publicKey"), lean_bytes("signature"));
    assert_eq!((key.len(), signature.len()), (PUB_KEY_SIZE, SIG_SIZE));
    in_spec("#guard run (verify publicKey message signature)");
    check(&key, &message, &signature, true);

    let (key, signature) = (lean_bytes("highPublicKey"), lean_bytes("highSignature"));
    assert_eq!((key.len(), signature.len()), (PUB_KEY_SIZE, SIG_SIZE));
    in_spec("#guard run (verify highPublicKey message highSignature)");
    check(&key, &message, &signature, true);
}

#[test]
fn the_rejects_of_the_spec_are_refused() {
    let message = spec_message();
    let (key, signature) = (lean_bytes("publicKey"), lean_bytes("signature"));
    let reversed: Vec<u8> = message.iter().rev().copied().collect();
    in_spec("#guard !run (verify publicKey message.reverse signature)");
    check(&key, &reversed, &signature, false);
    in_spec("#guard !run (verify publicKey message (signature.dropLast ++ [signature.getLastD 0 ^^^ 1]))");
    check(&key, &message, &flipped(&signature, SIG_SIZE - 1), false);

    let (key, high) = (lean_bytes("highPublicKey"), lean_bytes("highSignature"));
    let wots = lean_bytes("sum376Wots");
    assert_eq!(wots.len(), 804);
    let sum376 = [&high[..4664], &wots, &high[5468..]].concat();
    assert_eq!(sum376.len(), SIG_SIZE);
    assert_ne!(sum376, high);
    in_spec("#guard !run (verify highPublicKey message sum376Signature)");
    check(&key, &message, &sum376, false);
    in_spec("#guard !run (verify highPublicKey message highSignature.dropLast)");
    check(&key, &message, &high[..SIG_SIZE - 1], false);
    in_spec("#guard !run (verify highPublicKey message (highSignature ++ [0]))");
    check(&key, &message, &[&high[..], &[0]].concat(), false);

    let (root_key, root_sig) = (
        lean_bytes("rootBitPublicKey"),
        lean_bytes("rootBitSignature"),
    );
    assert_eq!((root_key.len(), root_sig.len()), (PUB_KEY_SIZE, SIG_SIZE));
    in_spec("#guard !run (verify rootBitPublicKey message rootBitSignature)");
    check(&root_key, &message, &root_sig, false);
}
