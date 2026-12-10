// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The pure context's allow-list (`pure_allows`): on Osaka and on Amsterdam, the base the EIP is written on, it is exactly what the EIP's ban list and the call rules leave
//! of the opcodes the fork defines, so moving both engines from a deny-list to this list changes no verdict, and an opcode that is on no list halts.
use ostia_frames::*;

/// The opcodes Osaka defines.
fn osaka_defines(op: u8) -> bool {
    matches!(op, 0x00..=0x0b | 0x10..=0x1e | 0x20 | 0x30..=0x3f | 0x40..=0x4a | 0x50..=0x5f | 0x60..=0x9f | 0xa0..=0xa4 | 0xf0..=0xf5 | 0xfa | 0xfd..=0xff)
}

/// The opcodes Amsterdam defines: Osaka's, `SLOTNUM` (EIP-7843) and `DUPN`, `SWAPN` and `EXCHANGE` (EIP-8024), the fork the EIP is written on.
fn amsterdam_defines(op: u8) -> bool {
    osaka_defines(op) || matches!(op, 0x4b | 0xe6..=0xe8)
}

/// What the pure context bans, as the EIP words it: the instructions that read the call, the account state, the chain, the block (`SLOTNUM` among them) or the
/// transaction, the six opcodes of the EIP, and the three calls that leave the context (`CALLVALUE` stays, `STATICCALL` is left to the precompile rule).
fn eip_bans_reads_and_calls(op: u8) -> bool {
    matches!(op, 0x30..=0x33 | 0x3a..=0x3c | 0x3f | 0x40..=0x4b | 0x54 | 0x5c | 0xaa | 0xb0..=0xb4 | 0xf1 | 0xf2 | 0xf4)
}

/// What no call that cannot change state can do, and so what halts it whatever the list says.
fn changes_state(op: u8) -> bool {
    matches!(op, 0x55 | 0x5d | 0xa0..=0xa4 | 0xf0 | 0xf5 | 0xff)
}

#[test]
fn on_osaka_the_list_is_what_the_eip_leaves_of_osakas_opcodes() {
    // Osaka does not define DUPN, SWAPN or EXCHANGE: they are on the list and halt there as undefined opcodes, so the list and Osaka's opcodes meet in what the EIP leaves.
    for op in 0..=255u8 {
        let left = osaka_defines(op) && !eip_bans_reads_and_calls(op) && !changes_state(op);
        assert_eq!(
            pure_allows(op) && osaka_defines(op),
            left,
            "opcode {op:#04x}"
        );
    }
}

#[test]
fn on_amsterdam_the_list_is_what_the_eip_leaves_of_amsterdams_opcodes() {
    // The EIP is written on Amsterdam: its base opcodes less its ban list, which names SLOTNUM and not DUPN, SWAPN or EXCHANGE.
    for op in 0..=255u8 {
        let left = amsterdam_defines(op) && !eip_bans_reads_and_calls(op) && !changes_state(op);
        assert_eq!(
            pure_allows(op) && amsterdam_defines(op),
            left,
            "opcode {op:#04x}"
        );
    }
    // Every opcode on the list is one the base fork defines.
    for op in 0..=255u8 {
        if pure_allows(op) {
            assert!(
                amsterdam_defines(op),
                "{op:#04x} is on the list and not defined on Amsterdam"
            );
        }
    }
}

#[test]
fn the_classes_do_not_overlap_and_are_in_order() {
    let mut next = 0u16;
    for c in PURE_CLASSES {
        assert!(c.first <= c.last, "{}", c.name);
        assert!(
            u16::from(c.first) >= next,
            "{} overlaps or is out of order",
            c.name
        );
        next = u16::from(c.last) + 1;
    }
}

#[test]
fn every_class_names_only_allowed_opcodes_and_the_list_has_nothing_else() {
    let mut named = 0;
    for c in PURE_CLASSES {
        for op in c.first..=c.last {
            assert!(pure_allows(op), "{} {op:#04x}", c.name);
            named += 1;
        }
    }
    assert_eq!((0..=255u8).filter(|op| pure_allows(*op)).count(), named);
}

#[test]
fn the_opcodes_a_later_fork_adds_follow_the_eip() {
    // The EIP's ban list names SLOTNUM, so it halts; DUPN, SWAPN and EXCHANGE (EIP-8024, the same fork) are not on that list, so they run.
    assert!(!pure_allows(0x4b), "SLOTNUM");
    for op in [0xe6u8, 0xe7, 0xe8] {
        assert!(pure_allows(op), "{op:#04x}");
    }
    // An opcode that no fork defines and the list does not name halts.
    for op in [0xe5u8, 0xe9, 0xef] {
        assert!(!pure_allows(op), "{op:#04x}");
    }
}

#[test]
fn the_six_opcodes_of_the_eip_and_the_context_readers_halt() {
    for op in [
        OP_APPROVE,
        OP_TXPARAM,
        OP_FRAMEDATALOAD,
        OP_FRAMEDATACOPY,
        OP_FRAMEPARAM,
        OP_HASCLAIM,
        0x30,
        0x31,
        0x32,
        0x33,
        0x3a,
        0x3f,
        0x54,
        0x5c,
        0xf1,
        0xf2,
        0xf4,
    ] {
        assert!(!pure_allows(op), "{op:#04x}");
    }
    assert!(pure_allows(PURE_STATICCALL));
    assert!(pure_allows(0x34), "CALLVALUE stays");
}
