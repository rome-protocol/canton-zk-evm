// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The pure context of a contract verifier (EIP-8141, "Pure Context"): which instructions run in it.
//!
//! The list is an allow-list. An instruction that is not on it halts the verifier, so an instruction that a later fork adds halts in the pure context until this list
//! names it, in the node and in the guest alike. Both engines build the table of the pure context from [`pure_allows`] and from nothing else.
//!
//! The list is what the EIP leaves of the opcodes of Amsterdam, the fork it is written on: every instruction that reads nothing outside its own operands, memory, code,
//! call data and return data, and writes no state. `SLOTNUM` is a block read and is on the EIP's ban list, so it halts; `DUPN`, `SWAPN` and `EXCHANGE` (EIP-8024, scheduled
//! in the same fork) touch the stack only and are not on it, so they run. Where the base fork does not define an opcode (Osaka has none of the three), the engine's table
//! halts it as it halts any undefined opcode. Where an instruction would halt in any case (a state write in a call that cannot change state), the list leaves it out:
//! the verifier fails the same way.

/// A run of opcodes of one kind that the pure context permits.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PureClass {
    pub name: &'static str,
    pub first: u8,
    pub last: u8,
}

const fn class(name: &'static str, first: u8, last: u8) -> PureClass {
    PureClass { name, first, last }
}

/// The opcode of `STATICCALL`, which the pure context permits to an active precompile and to nothing else. Whether the target is one is the engine's check, made
/// when the instruction runs.
pub const PURE_STATICCALL: u8 = 0xfa;

/// The instructions that run in the pure context, by kind.
pub const PURE_CLASSES: [PureClass; 17] = [
    class("STOP", 0x00, 0x00),
    class("arithmetic", 0x01, 0x0b),
    class("comparison and bitwise", 0x10, 0x1e),
    class("KECCAK256", 0x20, 0x20),
    class("CALLVALUE and call data", 0x34, 0x37),
    class("own code", 0x38, 0x39),
    class("return data", 0x3d, 0x3e),
    class("stack and memory", 0x50, 0x53),
    class("jumps, PC, MSIZE, GAS and JUMPDEST", 0x56, 0x5b),
    class("MCOPY and PUSH0", 0x5e, 0x5f),
    class("PUSH1 to PUSH32", 0x60, 0x7f),
    class("DUP1 to DUP16", 0x80, 0x8f),
    class("SWAP1 to SWAP16", 0x90, 0x9f),
    class("DUPN, SWAPN and EXCHANGE", 0xe6, 0xe8),
    class("RETURN", 0xf3, 0xf3),
    class(
        "STATICCALL, to an active precompile",
        PURE_STATICCALL,
        PURE_STATICCALL,
    ),
    class("REVERT and INVALID", 0xfd, 0xfe),
];

/// Whether the instruction `opcode` runs in the pure context. Every other opcode halts, whether or not the base fork defines it.
pub const fn pure_allows(opcode: u8) -> bool {
    let mut i = 0;
    while i < PURE_CLASSES.len() {
        if opcode >= PURE_CLASSES[i].first && opcode <= PURE_CLASSES[i].last {
            return true;
        }
        i += 1;
    }
    false
}
