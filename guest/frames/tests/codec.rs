// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! C1 to C5: constants, the payload encoding, field shapes, mode and flags, scalar bounds.
mod common;
use common::*;
use ostia_frames::*;

#[test]
fn c1_constants() {
    assert_eq!(FRAME_TX_TYPE, 0x06);
    assert_eq!(FRAME_TX_INTRINSIC_COST, 12_000);
    assert_eq!(FRAME_TX_PER_FRAME_COST, 475);
    assert_eq!(MAX_FRAMES, 64);
    assert_eq!(ENTRY_POINT[19], 0xaa);
    assert_eq!(ENTRY_POINT[..19], [0u8; 19]);
    assert_eq!(
        hex(&EXPIRY_VERIFIER),
        "81413f0cf12e9b6a49b1d0439e081c577d57ffff"
    );
    assert_eq!(EXPIRY_DATA_LENGTH, 8);
    assert_eq!(TX_MAX_GAS_LIMIT, 16_777_216);
    assert_eq!(TX_VALUE_COST, 6_000);
    assert_eq!(STANDARD_TOKEN_COST, 4);
    assert_eq!(FLOOR_TOKEN_COST, 10);
    assert_eq!(MAX_REFUND_QUOTIENT, 5);
    assert_eq!(NEW_ACCOUNT_GAS, 25_000);
    assert_eq!(WARM_ACCESS_GAS, 100);
    assert_eq!(MLDSA65_VERIFIER[18..], [0x77, 0x13]);
    assert_eq!(MLDSA87_VERIFIER[18..], [0x77, 0x14]);
    assert_eq!(
        [
            OP_APPROVE,
            OP_TXPARAM,
            OP_FRAMEDATALOAD,
            OP_FRAMEDATACOPY,
            OP_FRAMEPARAM,
            OP_HASCLAIM
        ],
        [0xaa, 0xb0, 0xb1, 0xb2, 0xb3, 0xb4]
    );
    assert_eq!(
        [
            APPROVE_PAYMENT,
            APPROVE_EXECUTION,
            APPROVE_SCOPE_MASK,
            ATOMIC_BATCH_FLAG
        ],
        [1, 2, 3, 4]
    );
    assert_eq!((PROOF_LEN_65, PROOF_LEN_87), (1952 + 3309, 2592 + 4627));
    assert_eq!(MAX_PARTS, 4 * MAX_FRAMES + 8);
}

#[test]
fn c17_address_range() {
    // Within EIP-1352's range (at most 0xffff), outside the precompiles 0x01 to 0x14 and 0x100,
    // and outside EIP-7587's range 0x100 to 0x1ff.
    for v in [MLDSA65_VERIFIER, MLDSA87_VERIFIER] {
        assert_eq!(v[..18], [0u8; 18]);
        let n = u16::from_be_bytes([v[18], v[19]]);
        assert!(n > 0x1ff);
        assert!(!(0x01..=0x14).contains(&n) && n != 0x100);
    }
}

#[test]
fn c17_not_0x81a1_to_3() {
    let r = rules();
    for last in [0xa1u8, 0xa2, 0xa3] {
        let mut a = [0u8; 20];
        a[18] = 0x81;
        a[19] = last;
        assert_eq!(protocol_verifier(&r, &a), None);
    }
    assert_eq!(
        protocol_verifier(&r, &MLDSA65_VERIFIER),
        Some(Verifier::MlDsa65)
    );
    assert_eq!(
        protocol_verifier(&r, &MLDSA87_VERIFIER),
        Some(Verifier::MlDsa87)
    );
}

#[test]
fn c2_round_trip_of_a_built_transaction() {
    let raw = Raw::good().bytes();
    let tx = decode(&raw).unwrap();
    assert_eq!(encoded(&tx), raw);
    assert_eq!(tx.n_frames, 3);
    assert_eq!(tx.nonce, 5);
    assert_eq!(tx.chain_id, U256::from_u64(CHAIN_ID));
    assert_eq!(tx.frames()[0].mode, Mode::Proof);
    assert_eq!(tx.frames()[0].exec_limit, 66_300);
    assert_eq!(tx.frames()[2].target, Some(APP));
    assert_eq!(tx.resolved_target(1), SENDER);
    assert_eq!(tx.resolved_target(2), APP);
}

#[test]
fn c2_long_form_lengths_round_trip() {
    // A frame whose data needs a 3-byte length, and a frame list that does too.
    let big = vec![0x42u8; 70_000];
    let mut r = Raw::good();
    r.frames[2] = RawFrame::new(2, 0, Some(APP), 100_000, &big);
    let raw = r.bytes();
    let tx = decode(&raw).unwrap();
    assert_eq!(tx.frames()[2].data.len(), 70_000);
    assert_eq!(encoded(&tx), raw);
}

#[test]
fn c2_noncanonical_int() {
    for bad in [
        vec![0x00],             // zero written as a byte
        vec![0x82, 0x00, 0x05], // leading zero
    ] {
        let mut r = Raw::good();
        r.nonce = bad.clone();
        assert_eq!(
            first_error(&r.bytes()),
            Some(Error::Rlp(RlpError::NonCanonicalInt))
        );
        let mut r = Raw::good();
        r.chain_id = bad.clone();
        assert_eq!(
            first_error(&r.bytes()),
            Some(Error::Rlp(RlpError::NonCanonicalInt))
        );
        let mut r = Raw::good();
        r.frames[2].flags = bad.clone();
        assert_eq!(
            first_error(&r.bytes()),
            Some(Error::Rlp(RlpError::NonCanonicalInt))
        );
        let mut r = Raw::good();
        r.frames[2].value = bad.clone();
        assert_eq!(
            first_error(&r.bytes()),
            Some(Error::Rlp(RlpError::NonCanonicalInt))
        );
        let mut r = Raw::good();
        r.fees = item_list(&[bad.clone(), item_int(1)]);
        assert_eq!(
            first_error(&r.bytes()),
            Some(Error::Rlp(RlpError::NonCanonicalInt))
        );
    }
}

#[test]
fn c2_noncanonical_length() {
    // Data of one byte below 0x80 written with a length prefix, and a long form for a short string.
    let mut r = Raw::good();
    r.frames[2].data = vec![0x81, 0x05];
    assert_eq!(
        first_error(&r.bytes()),
        Some(Error::Rlp(RlpError::NonCanonicalLength))
    );
    let mut r = Raw::good();
    r.frames[2].data = vec![0xb8, 0x02, 1, 2];
    assert_eq!(
        first_error(&r.bytes()),
        Some(Error::Rlp(RlpError::NonCanonicalLength))
    );
    // The outer list in the long form with a length below 56.
    let mut v = vec![0x06];
    v.extend_from_slice(&[0xf8, 0x05, 0x80, 0x80, 0x80, 0x80, 0x80]);
    assert_eq!(
        decode(&v).err(),
        Some(Error::Rlp(RlpError::NonCanonicalLength))
    );
}

#[test]
fn c2_trailing_bytes() {
    let mut raw = Raw::good().bytes();
    raw.push(0x00);
    assert_eq!(first_error(&raw), Some(Error::Rlp(RlpError::TrailingBytes)));
}

#[test]
fn c2_wrong_type_byte() {
    for first in [0x02u8, 0x05, 0x07, 0xc0] {
        let mut raw = Raw::good().bytes();
        raw[0] = first;
        assert_eq!(first_error(&raw), Some(Error::WrongType));
    }
    assert_eq!(decode(&[]).err(), Some(Error::WrongType));
}

#[test]
fn c2_payload_item_count() {
    let raw = Raw::good().bytes();
    // A payload with one item too many.
    let mut r = Raw::good();
    r.blobs = item_list(&[]);
    let mut body_items = vec![
        r.chain_id.clone(),
        r.nonce_keys.clone(),
        r.nonce.clone(),
        r.sender.clone(),
        item_list(&r.frames.iter().map(|f| f.bytes()).collect::<Vec<_>>()),
        r.fees.clone(),
        r.blobs.clone(),
    ];
    body_items.push(item_int(1));
    let too_many = [&[0x06u8][..], &item_list(&body_items)].concat();
    assert_eq!(
        first_error(&too_many),
        Some(Error::Rlp(RlpError::WrongShape))
    );
    body_items.truncate(6);
    let too_few = [&[0x06u8][..], &item_list(&body_items)].concat();
    assert_eq!(
        first_error(&too_few),
        Some(Error::Rlp(RlpError::WrongShape))
    );
    assert!(first_error(&raw).is_none());
    // A string where the payload list belongs.
    assert_eq!(
        decode(&[0x06, 0x80]).err(),
        Some(Error::Rlp(RlpError::WrongShape))
    );
}

#[test]
fn c2_truncated() {
    let raw = Raw::good().bytes();
    for cut in [2usize, 10, raw.len() / 2, raw.len() - 1] {
        assert!(matches!(
            decode(&raw[..cut]).err(),
            Some(Error::Rlp(RlpError::Truncated))
        ));
    }
}

#[test]
fn c3_bad_sender_len() {
    for n in [0usize, 19, 21] {
        let mut r = Raw::good();
        r.sender = item_str(&vec![0x11; n]);
        assert_eq!(
            first_error(&r.bytes()),
            Some(Error::Rlp(RlpError::WrongShape)),
            "{n}"
        );
    }
}

#[test]
fn c3_bad_target_len() {
    for n in [1usize, 19, 21] {
        let mut r = Raw::good();
        r.frames[2].target = item_str(&vec![0x33; n]);
        assert_eq!(
            first_error(&r.bytes()),
            Some(Error::Rlp(RlpError::WrongShape)),
            "{n}"
        );
    }
}

#[test]
fn c3_frame_item_count() {
    let mut r = Raw::good();
    let f = &r.frames[2];
    let five = item_list(&[
        f.mode.clone(),
        f.flags.clone(),
        f.target.clone(),
        f.limits.clone(),
        f.value.clone(),
    ]);
    let seven = item_list(&[
        f.mode.clone(),
        f.flags.clone(),
        f.target.clone(),
        f.limits.clone(),
        f.value.clone(),
        f.data.clone(),
        item_int(1),
    ]);
    for bad in [five, seven] {
        let mut frames: Vec<Vec<u8>> = r.frames.iter().map(|f| f.bytes()).collect();
        frames[2] = bad;
        let body = item_list(&[
            r.chain_id.clone(),
            r.nonce_keys.clone(),
            r.nonce.clone(),
            r.sender.clone(),
            item_list(&frames),
            r.fees.clone(),
            r.blobs.clone(),
        ]);
        let raw = [&[0x06u8][..], &body].concat();
        assert_eq!(first_error(&raw), Some(Error::Rlp(RlpError::WrongShape)));
    }
    r.frames[2].mode = item_list(&[]);
    assert_eq!(
        first_error(&r.bytes()),
        Some(Error::Rlp(RlpError::WrongShape))
    );
}

#[test]
fn c3_limits_item_count() {
    for bad in [
        item_list(&[item_int(1)]),
        item_list(&[item_int(1), item_int(0), item_int(0)]),
    ] {
        let mut r = Raw::good();
        r.frames[2].limits = bad;
        assert_eq!(
            first_error(&r.bytes()),
            Some(Error::Rlp(RlpError::WrongShape))
        );
    }
}

#[test]
fn c3_fees_item_count() {
    for bad in [
        item_list(&[item_int(1)]),
        item_list(&[item_int(1), item_int(1), item_int(1)]),
    ] {
        let mut r = Raw::good();
        r.fees = bad;
        assert_eq!(
            first_error(&r.bytes()),
            Some(Error::Rlp(RlpError::WrongShape))
        );
    }
}

#[test]
fn c4_mode_4() {
    for m in [4u64, 255, 1 << 40] {
        let mut r = Raw::good();
        r.frames[2].mode = item_int(m);
        assert_eq!(first_error(&r.bytes()), Some(Error::InvalidMode), "{m}");
    }
    let mut r = Raw::good();
    r.frames[2].mode = item_str(&[1; 9]);
    assert_eq!(first_error(&r.bytes()), Some(Error::InvalidMode));
}

#[test]
fn c4_flags_bit3() {
    for f in [8u64, 0x10, 0x80] {
        let mut r = Raw::good();
        r.frames[2].flags = item_int(f);
        assert_eq!(first_error(&r.bytes()), Some(Error::InvalidFlags), "{f}");
    }
}

#[test]
fn c4_flags_above_u8() {
    for f in [0x100u64, 0x103, u64::MAX] {
        let mut r = Raw::good();
        r.frames[2].flags = item_int(f);
        assert_eq!(first_error(&r.bytes()), Some(Error::InvalidFlags), "{f}");
    }
}

#[test]
fn c4_flag_values_up_to_7_decode() {
    for f in 0..=7u64 {
        let mut r = Raw::good();
        r.frames[2].flags = item_int(f);
        let raw = r.bytes();
        assert_eq!(decode(&raw).unwrap().frames()[2].flags as u64, f);
    }
}

#[test]
fn c5_nonce_decode_bounds() {
    let mut r = Raw::good();
    r.nonce = item_int(u64::MAX - 1);
    assert!(first_error(&r.bytes()).is_none());
    // u64::MAX decodes and is refused by the static rules; 2^64 does not decode.
    let mut r = Raw::good();
    r.nonce = item_int(u64::MAX);
    assert!(decode(&r.bytes()).is_ok());
    let mut r = Raw::good();
    r.nonce = item_str(&[1, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(first_error(&r.bytes()), Some(Error::NonceTooHigh));
}

#[test]
fn c5_chain_id_2_256() {
    let mut r = Raw::good();
    r.chain_id = item_str(&[0xff; 32]);
    assert_eq!(decode(&r.bytes()).unwrap().chain_id, U256::MAX);
    let mut r = Raw::good();
    r.chain_id = item_str(&[1; 33]);
    assert_eq!(first_error(&r.bytes()), Some(Error::Rlp(RlpError::TooLong)));
}

#[test]
fn c5_fee_2_256() {
    let mut r = Raw::good();
    r.fees = item_list(&[item_str(&[0xff; 32]), item_str(&[0xff; 32])]);
    let raw = r.bytes();
    let tx = decode(&raw).unwrap();
    assert_eq!(tx.max_fee, U256::MAX);
    assert_eq!(tx.max_priority_fee_per_gas, U256::MAX);
    let mut r = Raw::good();
    r.fees = item_list(&[item_str(&[1; 33]), item_int(1)]);
    assert_eq!(first_error(&r.bytes()), Some(Error::Rlp(RlpError::TooLong)));
}

#[test]
fn c5_frames_0_64_65() {
    let mut r = Raw::good();
    r.frames = vec![];
    let raw = r.bytes();
    assert_eq!(decode(&raw).unwrap().n_frames, 0);
    assert_eq!(first_error(&raw), Some(Error::FrameCount));
    let mut r = Raw::good();
    r.frames = (0..64)
        .map(|_| RawFrame::new(0, 0, Some(APP), 1, &[]))
        .collect();
    let raw = r.bytes();
    assert_eq!(decode(&raw).unwrap().n_frames, 64);
    assert_eq!(encoded(&decode(&raw).unwrap()), raw);
    r.frames.push(RawFrame::new(0, 0, Some(APP), 1, &[]));
    assert_eq!(first_error(&r.bytes()), Some(Error::FrameCount));
}

#[test]
fn decode_refuses_a_limit_above_64_bits() {
    let mut r = Raw::good();
    r.frames[2].limits = item_list(&[item_str(&[1, 0, 0, 0, 0, 0, 0, 0, 0]), item_int(0)]);
    assert_eq!(first_error(&r.bytes()), Some(Error::TotalFrameGasOverflow));
}

#[test]
fn nonce_keys_decode_and_do_not_encode() {
    let mut r = Raw::good();
    r.nonce_keys = item_list(&[item_int(7)]);
    let raw = r.bytes();
    let tx = decode(&raw).unwrap();
    assert_eq!(tx.nonce_keys_len, 1);
    let mut out = vec![0u8; 100_000];
    assert_eq!(encode(&tx, &mut out).err(), Some(Error::NonceKeysNotEmpty));
    assert_eq!(sig_hash(&tx, keccak).err(), Some(Error::NonceKeysNotEmpty));
    assert_eq!(tx_hash(&tx, keccak).err(), Some(Error::NonceKeysNotEmpty));
    // A key that is not a canonical integer is not a transaction.
    let mut r = Raw::good();
    r.nonce_keys = item_list(&[vec![0x00]]);
    assert_eq!(
        first_error(&r.bytes()),
        Some(Error::Rlp(RlpError::NonCanonicalInt))
    );
}

#[test]
fn encode_refuses_a_buffer_that_is_too_small() {
    let raw = Raw::good().bytes();
    let tx = decode(&raw).unwrap();
    let mut out = vec![0u8; raw.len() - 1];
    assert_eq!(encode(&tx, &mut out).err(), Some(Error::BufferTooSmall));
    let mut out = vec![0u8; raw.len()];
    assert_eq!(encode(&tx, &mut out), Ok(raw.len()));
}
