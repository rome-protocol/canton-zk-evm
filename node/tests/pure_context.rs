// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The pure context of a contract verifier is an allow-list taken from the core crate (`ostia_frames::pure_allows`): one vector for each class of opcode that runs, the
//! opcodes that must halt, and the opcodes a later fork adds (run on Amsterdam, where they exist): DUPN, SWAPN and EXCHANGE run, as the EIP's pure context admits them,
//! and SLOTNUM, which its ban list names, halts. On Osaka, where the three do not exist, they halt. The guest replays the same vectors.
mod common;

use alloy_primitives::{Address, U256};
use common::*;
use evm2::{env::BlockEnv, evm::InMemoryDB, ExecutionConfig, Evm, SpecId, Version};
use ostia_frames::{pure_allows, Mode, PURE_CLASSES};
use ostia_node::exec::OstiaTypes;
use reth_evm_ethereum::EvmFactory;

const VERIFIER: Address = Address::new([0x88; 20]);

/// An EVM like `evm_at`, on the base spec `spec`.
fn evm_on(spec: SpecId, accounts: &[(Address, evm2::evm::AccountInfo)]) -> Evm<'static, OstiaTypes> {
    let f = factory();
    let mut db = InMemoryDB::default();
    for (address, info) in accounts {
        db.insert_account_info(address, info.clone());
    }
    let mut block = BlockEnv::<OstiaTypes>::default();
    block.timestamp = U256::from(T);
    block.basefee = U256::from(BASE_FEE);
    block.beneficiary = COINBASE;
    block.gas_limit = U256::from(30_000_000u64);
    let mut version = Version::new(spec);
    version.chain_id = CHAIN_ID;
    let config = ExecutionConfig::<OstiaTypes>::for_spec_and_version(spec, version);
    let mut evm = Evm::<OstiaTypes>::new_with_execution_config(config, spec, block, f.tx_registry(spec), db, f.precompiles(spec));
    f.configure_evm(&mut evm);
    evm
}

/// Does the claim of a proof frame to a contract verifier with this code hold, on `spec`?
fn holds_on(spec: SpecId, code: &[u8]) -> bool {
    let key_hash = [7u8; 32];
    let accounts = vec![
        (SENDER, code_account(&test_account_code(VERIFIER, key_hash), 1_000_000_000_000_000_000, nz(1))),
        (COINBASE, eoa(0)),
        (APP, code_account(STORE, 0, nz(1))),
        (VERIFIER, code_account(code, 0, nz(1))),
    ];
    let mut evm = evm_on(spec, &accounts);
    let mut data = key_hash.to_vec();
    data.extend_from_slice(&[0; 32]);
    data.extend_from_slice(&[1, 2, 3, 4, 5]);
    let raw = encode(&[f(Mode::Proof, 0, Some(VERIFIER), 400_000, &data), verify(), call(APP, 100_000)], nz(1));
    match run(&mut evm, raw) {
        Ok(_) => true,
        Err(e) => {
            assert!(rule_text(e).contains("ClaimFailed"));
            false
        }
    }
}

fn holds(code: &[u8]) -> bool {
    holds_on(SpecId::OSAKA, code)
}

/// `PUSH0` `n` times, then `tail`.
fn deep(n: usize, tail: &[u8]) -> Vec<u8> {
    let mut c = vec![0x5f; n];
    c.extend_from_slice(tail);
    c
}

/// One program for each class of `PURE_CLASSES`, in its order, that runs an opcode of the class and stops; for the classes that end the verifier unsuccessfully
/// (`RETURN` succeeds, `REVERT` and `INVALID` do not) the program says whether the claim holds.
fn vector(class: &str) -> (Vec<u8>, bool) {
    let mut push32 = vec![0x7f];
    push32.extend_from_slice(&[0xab; 32]);
    push32.extend_from_slice(&[0x50, 0x00]);
    let (code, ok): (Vec<u8>, bool) = match class {
        "STOP" => (vec![0x00], true),
        "arithmetic" => (vec![0x60, 2, 0x60, 3, 0x01, 0x60, 5, 0x60, 7, 0x0a, 0x50, 0x50, 0x00], true), // ADD, EXP
        "comparison and bitwise" => (vec![0x60, 1, 0x60, 2, 0x10, 0x60, 1, 0x1b, 0x50, 0x00], true), // LT, SHL
        "KECCAK256" => (vec![0x60, 0, 0x60, 0, 0x20, 0x50, 0x00], true),
        "CALLVALUE and call data" => (vec![0x34, 0x50, 0x36, 0x50, 0x60, 0, 0x35, 0x50, 0x00], true),
        "own code" => (vec![0x38, 0x50, 0x60, 0, 0x60, 0, 0x60, 0, 0x39, 0x00], true),
        "return data" => (vec![0x3d, 0x50, 0x60, 0, 0x60, 0, 0x60, 0, 0x3e, 0x00], true),
        "stack and memory" => (vec![0x60, 1, 0x60, 0, 0x52, 0x60, 0, 0x51, 0x50, 0x60, 1, 0x60, 0, 0x53, 0x00], true), // MSTORE, MLOAD, POP, MSTORE8
        "jumps, PC, MSIZE, GAS and JUMPDEST" => (vec![0x58, 0x50, 0x59, 0x50, 0x5a, 0x50, 0x60, 0x09, 0x56, 0x5b, 0x60, 1, 0x60, 0x10, 0x57, 0xfe, 0x5b, 0x00], true), // PC, MSIZE, GAS, JUMP, JUMPI
        "MCOPY and PUSH0" => (vec![0x5f, 0x5f, 0x5f, 0x5e, 0x00], true),
        "PUSH1 to PUSH32" => (push32, true),
        "DUP1 to DUP16" => (deep(16, &[0x8f, 0x00]), true),
        "SWAP1 to SWAP16" => (deep(17, &[0x9f, 0x00]), true),
        "RETURN" => (vec![0x60, 0, 0x60, 0, 0xf3], true),
        "STATICCALL, to an active precompile" => (vec![0x60, 0, 0x60, 0, 0x60, 0, 0x60, 0, 0x60, 4, 0x61, 0xff, 0xff, 0xfa, 0x50, 0x00], true),
        "DUPN, SWAPN and EXCHANGE" => (deep(DEEP, &[0xe6, 0x00, 0xe7, 0x00, 0xe8, 0x00, 0x00]), true), // on Amsterdam only: Osaka does not define them
        "REVERT and INVALID" => (vec![0x60, 0, 0x60, 0, 0xfd], false),
        other => panic!("a class with no vector: {other}"),
    };
    (code, ok)
}

#[test]
fn every_class_of_the_allow_list_has_a_vector_that_runs() {
    for class in PURE_CLASSES {
        if class.first == 0xe6 {
            continue; // Osaka does not define them: `on_osaka_dupn_swapn_and_exchange_halt_as_undefined_opcodes`, and the Amsterdam test runs the class
        }
        let (code, ok) = vector(class.name);
        assert_eq!(holds(&code), ok, "{}", class.name);
    }
    assert!(!holds(&[0xfe]), "INVALID ends the verifier");
}

/// A STATICCALL whose address word has `upper` in its upper twelve bytes and `low` (a twenty-byte address) in its lower twenty: both engines take the lower twenty bytes
/// as the address, as the call instruction does.
fn staticcall_through_word(upper: u8, low: u16) -> Vec<u8> {
    let mut code = vec![0x60, 0, 0x60, 0, 0x60, 0, 0x60, 0, 0x7f];
    code.extend_from_slice(&[upper; 12]);
    code.extend_from_slice(&[0; 18]);
    code.extend_from_slice(&low.to_be_bytes());
    code.extend_from_slice(&[0x61, 0xff, 0xff, 0xfa, 0x50, 0x00]);
    code
}

#[test]
fn a_staticcall_takes_the_low_twenty_bytes_of_the_address_word() {
    // A precompile reached through a word with the upper bytes set holds (the stock instruction ignores them), and a non-precompile reached the same way fails.
    assert!(holds(&staticcall_through_word(0x01, 4)), "the identity precompile through a word with upper bytes set");
    assert!(holds(&staticcall_through_word(0xff, 2)), "SHA-256 through a word with upper bytes set");
    assert!(!holds(&staticcall_through_word(0x01, 0xdead)), "a non-precompile through a word with upper bytes set");
    // The controls: the plain words.
    assert!(holds(&staticcall_through_word(0, 4)));
    assert!(!holds(&staticcall_through_word(0, 0xdead)));
}

#[test]
fn every_opcode_that_is_not_on_the_list_halts_the_verifier() {
    for op in 0..=255u8 {
        if pure_allows(op) {
            continue;
        }
        // A deep stack of zeros for the operands, then the opcode, then STOP: only a halt can fail it (the code is 24 words, then the byte; a byte that is an immediate's
        // opcode is not reached as one).
        assert!(!holds(&deep(24, &[op, 0x00])), "opcode {op:#04x} halts in the pure context");
    }
}

/// The stack depth of the later fork's programs: the immediate 0 of `DUPN` and `SWAPN` names the 17th item in the EIP's current text and the 145th in the revision that the
/// guest's interpreter implements, so the stack holds more than either.
const DEEP: usize = 150;

/// The opcodes a later fork adds, each with a program that runs it once on a deep stack: SLOTNUM (a block read, on the EIP's ban list) and DUPN, SWAPN, EXCHANGE.
fn later_fork_programs() -> [(&'static str, Vec<u8>); 4] {
    [
        ("SLOTNUM", vec![0x4b, 0x50, 0x00]),
        ("DUPN", deep(DEEP, &[0xe6, 0x00, 0x50, 0x00])),
        ("SWAPN", deep(DEEP, &[0xe7, 0x00, 0x00])),
        ("EXCHANGE", deep(DEEP, &[0xe8, 0x00, 0x00])),
    ]
}

#[test]
fn on_amsterdam_dupn_swapn_and_exchange_run_and_slotnum_halts() {
    for (name, code) in later_fork_programs() {
        assert_eq!(holds_on(SpecId::AMSTERDAM, &code), name != "SLOTNUM", "{name} on Amsterdam");
    }
    // The control: the same pure context on Amsterdam still runs what is on the list, and the class of the three runs as one program.
    for class in PURE_CLASSES {
        let (code, ok) = vector(class.name);
        assert_eq!(holds_on(SpecId::AMSTERDAM, &code), ok, "{} on Amsterdam", class.name);
    }
}

#[test]
fn on_osaka_dupn_swapn_and_exchange_halt_as_undefined_opcodes() {
    for (name, code) in later_fork_programs() {
        assert!(!holds_on(SpecId::OSAKA, &code), "{name} halts on Osaka");
    }
}
