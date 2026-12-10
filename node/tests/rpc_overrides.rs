// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! A state override that moves a precompile onto a claim-only verifier address (`0x7713`, `0x7714`) is refused: the address is not a precompile, and a precompile moved
//! there would never answer (a call to a verifier address halts in the callee). The same moves are accepted before the first rule set, when the address is an ordinary
//! account, and a move to any other address is as it was.
mod common;

use alloy_primitives::Address;
use common::*;
use evm2::precompiles::MovePrecompileError;

fn verifier(last: u8) -> Address {
    let mut a = [0u8; 20];
    a[18] = 0x77;
    a[19] = last;
    Address::new(a)
}

#[test]
fn moving_a_precompile_onto_a_verifier_address_is_refused() {
    for last in [0x13u8, 0x14] {
        let to = verifier(last);
        let mut evm = evm_at(T, &[]);
        let err = evm.precompiles_mut().move_precompiles(&[(Address::with_last_byte(4), to)]).expect_err("a verifier address takes no precompile");
        assert_eq!(err, MovePrecompileError::NotAPrecompile(to));
        assert!(evm.precompiles().contains(&Address::with_last_byte(4)), "the refused move changed nothing");
    }
}

#[test]
fn before_the_first_rule_set_the_address_is_ordinary_and_takes_a_moved_precompile() {
    let to = verifier(0x13);
    let mut evm = evm_at(T - 1, &[]);
    evm.precompiles_mut().move_precompiles(&[(Address::with_last_byte(4), to)]).expect("an ordinary address");
    assert!(evm.precompiles().contains(&to));
    assert!(!evm.precompiles().contains(&Address::with_last_byte(4)));
}

#[test]
fn a_move_to_another_address_is_accepted_as_before() {
    let to = Address::new([0xab; 20]);
    let mut evm = evm_at(T, &[]);
    evm.precompiles_mut().move_precompiles(&[(Address::with_last_byte(4), to)]).expect("a free address");
    assert!(evm.precompiles().contains(&to));
    assert!(!evm.precompiles().contains(&Address::with_last_byte(4)));
    // A move of a verifier address itself was never a move of a precompile.
    let mut evm = evm_at(T, &[]);
    assert!(evm.precompiles_mut().move_precompiles(&[(verifier(0x13), to)]).is_err());
}
