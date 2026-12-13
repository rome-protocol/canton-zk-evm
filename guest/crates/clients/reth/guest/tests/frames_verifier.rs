// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! A contract verifier in a proof frame (AR2, AR3, AR15): called in the pure context on `key || msg || proof`, and the claim holds if and
//! only if the call succeeds. What it may and may not do there, instruction by instruction, and what makes an address a verifier at all.

mod common;
use alloy_primitives::{Address, U256};
use common::*;
use ostia_frames::Mode;

const SENDER: u8 = 0x51;
const V: u8 = 0x60;

fn proof_frame_to(target: Address, limit: u64, msg: [u8; 32]) -> F {
    let mut data = vec![1u8; 32];
    data.extend_from_slice(&msg);
    data.extend_from_slice(&[9u8; 40]);
    F::new(Mode::Proof, 0, Some(target), limit, &data)
}

fn tx_with(proof: F) -> Tx {
    Tx::new(addr(SENDER), 1, vec![proof, F::new(Mode::Verify, 3, None, 20_000, &[])])
}

fn world(code: &[u8]) -> Chain {
    let mut c = plain_chain();
    c.account(addr(V), 1, 0, code);
    c.account(addr(0x62), 1, 0, &[STOP]);
    c
}

/// Does the claim of a proof frame to a verifier with this code hold?
fn holds(code: &[u8]) -> bool {
    holds_at(code, 100_000)
}

fn holds_at(code: &[u8], limit: u64) -> bool {
    let mut c = world(code);
    match c.run(&tx_with(proof_frame_to(addr(V), limit, [0; 32]))) {
        Ok(out) => {
            // A proof frame is charged its whole limit, whatever its verifier used.
            assert_eq!(out.receipt.frames[0].gas_used, limit);
            true
        }
        Err(e) => {
            assert_eq!(e, "ClaimFailed");
            false
        }
    }
}

#[test]
fn the_claim_holds_if_and_only_if_the_call_succeeds_whatever_it_returns() {
    assert!(holds(&[STOP]));
    assert!(holds(&Asm::new().p1(0).p1(0).op(0xf3).code()), "returns nothing");
    assert!(holds(&Asm::new().p1(1).p1(0).op(MSTORE).p1(32).p1(0).op(0xf3).code()), "returns a word");
    assert!(!holds(&Asm::new().p1(0).p1(0).op(REVERT).code()));
    assert!(!holds(&[INVALID]));
    // A verifier with no code is not one.
    let mut c = plain_chain();
    assert_eq!(c.run(&tx_with(proof_frame_to(addr(0x66), 100_000, [0; 32]))).unwrap_err(), "ClaimFailed");
}

#[test]
fn the_verifiers_input_is_the_key_the_resolved_message_and_the_proof() {
    // The code checks calldata[0..32] is the key and calldata[32..64] the signature hash, which stands for a zero message; and an explicit
    // message stays as it is.
    let mut t = tx_with(proof_frame_to(addr(V), 100_000, [0; 32]));
    let sig = t.sig_hash();
    let check = |msg: [u8; 32]| {
        Asm::new()
            .p1(0).op(0x35) // CALLDATALOAD(0)
            .p32(&[1u8; 32])
            .op(0x14) // EQ
            .p1(32).op(0x35)
            .p32(&msg)
            .op(0x14)
            .op(0x02) // MUL: both
            .p1(0x2a) // the jump target
            .op(0x57) // JUMPI
            .p1(0).p1(0).op(REVERT)
            .op(0x5b) // JUMPDEST
            .op(STOP)
            .code()
    };
    // Make the JUMPDEST sit at 0x2a: pad if needed.
    let mut code = check(sig);
    let dest = code.iter().position(|b| *b == 0x5b).unwrap();
    // The jump target is a PUSH1 operand just before the JUMPI: patch it to where the JUMPDEST is.
    let at = code.iter().position(|b| *b == 0x2a).unwrap();
    assert!(code[at - 1] == 0x60);
    code[at] = dest as u8;
    let mut c = world(&code);
    assert!(c.run(&t).is_ok(), "a zero message stands for the signature hash");
    // The same code, in a transaction whose proof frame names an explicit message: the verifier sees that message, not the hash.
    t = tx_with(proof_frame_to(addr(V), 100_000, [0xab; 32]));
    let mut code = check([0xab; 32]);
    let dest = code.iter().position(|b| *b == 0x5b).unwrap();
    let at = code.iter().position(|b| *b == 0x2a).unwrap();
    code[at] = dest as u8;
    let mut c = world(&code);
    assert!(c.run(&t).is_ok(), "an explicit message is passed as it is");
}

#[test]
fn the_pure_context_allows_what_it_computes_with() {
    for (name, code) in [
        ("CALLVALUE", Asm::new().op(CALLVALUE).op(POP).op(STOP).code()),
        ("CALLDATASIZE", Asm::new().op(0x36).op(POP).op(STOP).code()),
        ("GAS", Asm::new().op(GAS).op(POP).op(STOP).code()),
        ("STATICCALL to an active precompile", Asm::new().p1(0).p1(0).p1(0).p1(0).p1(4).p2(10_000).op(STATICCALL).op(POP).op(STOP).code()),
    ] {
        assert!(holds(&code), "{name}");
    }
}

#[test]
fn the_pure_context_halts_the_instructions_that_read_the_call_the_chain_or_other_accounts() {
    // Instructions with no operand.
    for op in [ADDRESS, ORIGIN, CALLER, GASPRICE, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, SELFBALANCE, 0x48, 0x4a] {
        assert!(!holds(&Asm::new().op(op).op(POP).op(STOP).code()), "{op:#x}");
    }
    // One operand.
    for op in [BALANCE, 0x3b, 0x3f, 0x40, BLOBHASH, SLOAD, TLOAD, TXPARAM, FRAMEDATALOAD] {
        assert!(!holds(&Asm::new().p1(0).p1(0).op(op).op(STOP).code()), "{op:#x}");
    }
    // Several operands, and the instructions of this EIP.
    for op in [0x3c, FRAMEDATACOPY, FRAMEPARAM, HASCLAIM, APPROVE] {
        assert!(!holds(&Asm::new().p1(0).p1(0).p1(0).p1(0).op(op).op(STOP).code()), "{op:#x}");
    }
    // The three calls that leave the pure context, with their operands.
    for op in [CALL, 0xf2] {
        assert!(!holds(&Asm::new().p1(0).p1(0).p1(0).p1(0).p1(0).p1(4).p2(10_000).op(op).op(STOP).code()), "{op:#x}");
    }
    assert!(!holds(&Asm::new().p1(0).p1(0).p1(0).p1(0).p1(4).p2(10_000).op(DELEGATECALL).op(STOP).code()), "DELEGATECALL");
    // A STATICCALL to an account that is not an active precompile.
    assert!(!holds(&Asm::new().p1(0).p1(0).p1(0).p1(0).addr(addr(0x62)).p2(10_000).op(STATICCALL).op(STOP).code()), "STATICCALL to a contract");
    // And what a STATICCALL does: no state changes.
    assert!(!holds(&Asm::new().p1(1).store(0).op(STOP).code()), "SSTORE");
}

#[test]
fn a_proof_frame_to_a_row_the_rule_set_dropped_is_a_contract_verifier() {
    let mut c = plain_chain();
    let dropped = Level::L87.verifier();
    c.account(dropped, 1, 0, &[STOP]);
    // Rule set 1: a claim to 0x7714, which this proof cannot hold.
    assert_eq!(c.run(&tx_with(proof_frame_to(dropped, 100_000, [0; 32]))).unwrap_err(), "ClaimFailed");
    // The rule set that holds `0x7713` only: the account's code is the verifier, and the claim holds.
    let out = c.run_with(&factory_without_87(), T, &tx_with(proof_frame_to(dropped, 100_000, [0; 32])), 0).unwrap();
    assert_eq!(out.receipt.frames[0].gas_used, 100_000);
}

#[test]
fn an_active_precompile_a_delegation_and_a_short_limit_are_not_verifiers() {
    let mut c = plain_chain();
    // 0x04 is the identity precompile: it succeeds on any input, which is why it is refused.
    assert_eq!(c.run(&tx_with(proof_frame_to(Address::with_last_byte(4), 100_000, [0; 32]))).unwrap_err(), "ClaimFailed");
    // A delegation indicator can change.
    c.account(addr(0x62), 1, 0, &[STOP]);
    c.delegated(addr(0x66), addr(0x62), 0);
    assert_eq!(c.run(&tx_with(proof_frame_to(addr(0x66), 100_000, [0; 32]))).unwrap_err(), "ClaimFailed");
    // The entry access is always cold: 2,600. One less cannot pay it.
    assert!(!holds_at(&[STOP], 2_599));
    assert!(holds_at(&[STOP], 2_600));
}

#[test]
fn a_proof_frame_warms_nothing_for_a_later_frame_and_a_verifier_is_always_charged_cold() {
    let mut c = world(&[STOP]);
    // The verifier is called again as an ordinary account in a SENDER frame: its access is cold, as if the proof frame had not run. A second
    // proof frame to it is charged cold too, and with exactly the cold charge for its limit the claim still holds.
    let t = Tx::new(
        addr(SENDER),
        1,
        vec![
            proof_frame_to(addr(V), 2_600, [0; 32]),
            F::new(Mode::Proof, 0, Some(addr(V)), 2_600, &{
                let mut d = vec![2u8; 32];
                d.extend_from_slice(&[0u8; 32]);
                d.extend_from_slice(&[1u8; 8]);
                d
            }),
            F::new(Mode::Verify, 3, None, 20_000, &[]),
            F::call(addr(V), 10_000),
        ],
    );
    let out = c.run(&t).unwrap();
    assert_eq!(out.receipt.frames[3].gas_used, 2_600, "cold: the proof frames' access went with them");
    assert_eq!(c.storage(addr(V), 0), U256::ZERO);
}
