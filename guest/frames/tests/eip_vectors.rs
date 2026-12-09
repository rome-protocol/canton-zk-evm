// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The EIP's five transaction-hash vectors (hv-*) through the core crate: decode, encode, the
//! signature hash and the transaction hash.
mod common;
use common::*;
use ostia_frames::*;
use serde_json::Value;

fn vectors() -> Vec<Value> {
    let doc: Value = serde_json::from_str(include_str!(
        "../vectors/eip8141-transaction-hash-vectors.json"
    ))
    .unwrap();
    doc.as_array().unwrap().clone()
}

#[test]
fn there_are_the_five_vectors() {
    let names: Vec<String> = vectors()
        .iter()
        .map(|v| v["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        names,
        [
            "no-proofs",
            "empty-proof",
            "mixed",
            "replace-sighash-proof",
            "replace-explicit-proof"
        ]
    );
}

#[test]
fn decode_then_encode_returns_the_raw_bytes() {
    for v in vectors() {
        let raw = unhex(v["rawTransaction"].as_str().unwrap());
        let tx = decode(&raw).unwrap();
        assert_eq!(encoded(&tx), raw, "{}", v["name"]);
    }
}

#[test]
fn signature_hash_and_transaction_hash() {
    for v in vectors() {
        let raw = unhex(v["rawTransaction"].as_str().unwrap());
        let tx = decode(&raw).unwrap();
        let sig = sig_hash(&tx, keccak).unwrap();
        assert_eq!(
            sig,
            word(v["sigHash"].as_str().unwrap()),
            "{} sigHash",
            v["name"]
        );
        assert_eq!(
            tx_hash(&tx, keccak).unwrap(),
            word(v["txHash"].as_str().unwrap()),
            "{} txHash",
            v["name"]
        );
        let digests: Vec<Word> = v["proofDigests"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| word(d.as_str().unwrap()))
            .collect();
        let proofs: Vec<Word> = tx
            .frames()
            .iter()
            .filter(|f| f.mode == Mode::Proof)
            .map(|f| keccak(&[&f.data[64..]]))
            .collect();
        assert_eq!(proofs, digests, "{} proof digests", v["name"]);
        let witness = word(v["witnessHash"].as_str().unwrap());
        let cat: Vec<&[u8]> = digests.iter().map(|d| d.as_slice()).collect();
        assert_eq!(keccak(&cat), witness, "{} witnessHash", v["name"]);
        // The partial form: a stripped transaction keeps its hash (hv-mixed).
        assert_eq!(
            tx_hash_from_digests(&sig, &digests, keccak),
            word(v["txHash"].as_str().unwrap()),
            "{} from digests",
            v["name"]
        );
    }
}

#[test]
fn the_mixed_vector_preimage_hashes_to_the_signature_hash() {
    let v = &vectors()[2];
    assert_eq!(v["name"], "mixed");
    let pre = unhex(v["partial"]["signingPreimage"].as_str().unwrap());
    assert_eq!(keccak(&[&pre]), word(v["sigHash"].as_str().unwrap()));
    // The proofs of the partial form: one digest alone, one proof whose digest is its keccak.
    let inputs = v["partial"]["proofInputs"].as_array().unwrap();
    let d0 = word(inputs[0]["digest"].as_str().unwrap());
    let d1 = keccak(&[&unhex(inputs[1]["proof"].as_str().unwrap())]);
    assert_eq!(
        tx_hash_from_digests(&word(v["sigHash"].as_str().unwrap()), &[d0, d1], keccak),
        word(v["txHash"].as_str().unwrap())
    );
}

#[test]
fn three_of_the_vectors_hold_a_blob_hash_and_decode_and_hash_but_fail_the_profile() {
    let rules = rules();
    let mut with_blob = 0;
    for v in vectors() {
        let raw = unhex(v["rawTransaction"].as_str().unwrap());
        let tx = decode(&raw).unwrap();
        if tx.blob_count > 0 {
            with_blob += 1;
            assert_eq!(static_checks(&tx, &rules).err(), Some(Error::BlobsNotEmpty));
        }
    }
    assert_eq!(with_blob, 3);
}
