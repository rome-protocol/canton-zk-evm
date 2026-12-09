// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Replays vectors/rlp.json, which formal/ZkRlp/Vectors.lean writes from the RLP definitions of formal/OstiaRlp/Defs.lean: encodings of items (strings at the lengths where
//! the header changes, lists of them, lists nested to the depth limit) and what reading them must give, and encodings the definitions refuse (lengths that are not in their
//! shortest form, a leading zero in a length, a string header on a single byte below 0x80, every truncation, trailing bytes, lists too deep). The same file is checked by
//! `formal/check.sh` against the definitions, so the code, the proof and these rows agree.

use serde_json::Value;
use zk_sidecar::rlp;

fn doc() -> Value {
    serde_json::from_str(include_str!("../vectors/rlp.json")).unwrap()
}

fn unhex(s: &str) -> Vec<u8> {
    assert!(s.len().is_multiple_of(2));
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn every_encoding_the_definitions_write_is_read_as_they_say() {
    let d = doc();
    let rows = d["encodings"].as_array().unwrap();
    assert!(rows.len() > 30);
    for row in rows {
        let hex = row["hex"].as_str().unwrap();
        let b = unhex(hex);
        let is_list = row["list"].as_bool().unwrap();
        let canonical = row["canonical"].as_bool().unwrap();
        assert_eq!(rlp::is_canonical(&b), canonical, "is_canonical of {hex}");
        let (item, rest) = rlp::read(&b).unwrap_or_else(|| panic!("read of {hex}"));
        assert!(rest.is_empty(), "read of {hex}");
        assert_eq!(item.raw, &b[..], "read of {hex}");
        assert_eq!(item.is_list, is_list, "read of {hex}");
        if is_list {
            let want: Vec<Vec<u8>> = row["children"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| unhex(c.as_str().unwrap()))
                .collect();
            let items = rlp::list(&b).unwrap_or_else(|| panic!("list of {hex}"));
            let got: Vec<Vec<u8>> = items.iter().map(|i| i.raw.to_vec()).collect();
            assert_eq!(got, want, "list of {hex}");
            assert_eq!(rlp::list_of(item.payload), b, "list_of of {hex}");
        } else {
            assert_eq!(rlp::string(item.payload), b, "string of {hex}");
        }
    }
}

#[test]
fn every_encoding_the_definitions_refuse_is_refused() {
    let d = doc();
    let rows = d["refused"].as_array().unwrap();
    assert!(rows.len() > 100);
    for row in rows {
        let hex = row["hex"].as_str().unwrap();
        let why = row["why"].as_str().unwrap();
        let b = unhex(hex);
        assert_eq!(row["canonical"].as_bool().unwrap(), false, "{why}: {hex}");
        assert!(!rlp::is_canonical(&b), "{why}: is_canonical accepted {hex}");
        // a cut-short input is no item at all; the others may still be read, but never as one canonical item
        if why == "truncated" {
            assert!(
                rlp::read(&b).is_none(),
                "{why}: read gave an item for {hex}"
            );
        }
    }
}
