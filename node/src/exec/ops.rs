// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The six opcodes of EIP-8141 (`APPROVE`, `TXPARAM`, `FRAMEDATALOAD`, `FRAMEDATACOPY`, `FRAMEPARAM`, `HASCLAIM`) and the `TSTORE` that records what it wrote.
//! Every value the six return and every approval decision is `ostia-frames`'s; this file takes the operands, calls it, and does the stack, gas, memory and
//! state moves of the EVM.
//!
//! The approval context (`sender_approved`, `payer`) lives in transient storage of the entry point's address, which no contract can reach as itself: transient
//! storage is journaled with the call frames, so a revert of any enclosing call, or of the frame, discards an `APPROVE` exactly as the EIP says.

use alloy_primitives::{keccak256, Address, Bytes, B256, U256};
use evm2::{
    bytecode::Bytecode,
    interpreter::{instructions::call_with, InstrStop, MessageKind, Word},
    utils::WordExt,
    DatabaseError, Evm,
};
use evm2_macros::instruction;
use ostia_frames::{Approval, ApproveInput, ApproveOutcome, ENTRY_POINT};

use super::{ActiveTx, OstiaTypes};

pub(crate) fn to_core(w: &Word) -> ostia_frames::U256 {
    ostia_frames::U256::from_be_bytes(&w.to_be_bytes::<32>())
}

pub(crate) fn from_core(c: &ostia_frames::U256) -> Word {
    Word::from_be_bytes(c.to_be_bytes())
}

fn db(_: DatabaseError) -> InstrStop {
    InstrStop::FatalExternalError
}

const SLOT_SENDER_APPROVED: u64 = 1;
const SLOT_PAYER: u64 = 2;
/// Bit 160 of the payer's slot: set when a payer is set (the address itself may be any 160 bits).
const PAYER_SET: u32 = 160;

fn entry() -> Address {
    Address::from(ENTRY_POINT)
}

/// The approval context as the transient storage holds it now.
pub(crate) fn read_approval(host: &mut Evm<'_, OstiaTypes>) -> Approval {
    let entry = entry();
    let approved = !host.state_mut().tload(&entry, &Word::from(SLOT_SENDER_APPROVED)).is_zero();
    let payer = host.state_mut().tload(&entry, &Word::from(SLOT_PAYER));
    let payer = payer.bit(PAYER_SET as usize).then(|| payer.to_address().0 .0);
    Approval { sender_approved: approved, payer }
}

pub(crate) fn write_approval(host: &mut Evm<'_, OstiaTypes>, a: &Approval) {
    let entry = entry();
    host.state_mut().tstore(&entry, &Word::from(SLOT_SENDER_APPROVED), &Word::from(a.sender_approved as u64));
    let payer = match a.payer {
        Some(p) => U256::from_be_slice(&p) | (U256::from(1u64) << PAYER_SET as usize),
        None => U256::ZERO,
    };
    host.state_mut().tstore(&entry, &Word::from(SLOT_PAYER), &payer);
}

/// The running frame transaction, or the halt of an opcode the transaction's type does not have (the opcodes are undefined outside a frame transaction).
fn active<'e>(host: &'e mut Evm<'_, OstiaTypes>) -> core::result::Result<&'e mut ActiveTx, InstrStop> {
    host.ext_mut().active.as_deref_mut().ok_or(InstrStop::OpcodeNotFound)
}

/// What `APPROVE` decides for `scope` executed by the code at `address`, from the state now (nothing is changed).
pub(crate) fn approve_decision(host: &mut Evm<'_, OstiaTypes>, scope: &Word, address: Address) -> core::result::Result<ApproveOutcome, InstrStop> {
    let (flags, target, sender, max_cost) = {
        let a = active(host)?;
        (a.cur_flags, a.cur_target, a.sender, a.max_cost)
    };
    let cur = read_approval(host);
    let payer_balance = host.state_mut().account(&target).map_err(db)?.balance();
    let (sender_nonce, sender_balance, sender_has_code) = {
        let account = host.state_mut().account(&sender).map_err(db)?;
        (account.nonce(), account.balance(), !account.is_empty_code_hash())
    };
    let input = ApproveInput {
        scope: to_core(scope),
        address: address.0 .0,
        frame_flags: flags,
        resolved_target: target.0 .0,
        sender: sender.0 .0,
        payer_balance: to_core(&payer_balance),
        sender_dead: ostia_frames::is_dead(sender_nonce, &to_core(&sender_balance), sender_has_code),
        max_cost,
    };
    Ok(ostia_frames::approve(&cur, &input))
}

/// The state moves of a granted `APPROVE`: the approval context, the sender's nonce, the payer's balance.
pub(crate) fn approve_apply(host: &mut Evm<'_, OstiaTypes>, next: &Approval, increment_sender_nonce: bool, collect_max_cost: bool) -> core::result::Result<(), InstrStop> {
    let (target, sender, max_cost) = {
        let a = active(host)?;
        (a.cur_target, a.sender, a.max_cost)
    };
    write_approval(host, next);
    if increment_sender_nonce {
        host.state_mut().account(&sender).map_err(db)?.bump_nonce();
    }
    if collect_max_cost {
        let mut payer = host.state_mut().account(&target).map_err(db)?;
        let balance = payer.balance();
        payer.set_balance(balance.saturating_sub(from_core(&max_cost)));
    }
    Ok(())
}

#[instruction(EvmTypes = OstiaTypes, dynamic_gas)]
pub fn approve(cx: _, [offset, len, scope]: [Word]) -> Result {
    // Outside a frame transaction the opcode is undefined.
    active(cx.state.host())?;
    // The memory of the return region is paid first, before any check, as `RETURN` pays it (EIP-8141, APPROVE gas): a call that reverts pays it too, and one that cannot
    // pay it halts.
    let len = len.to_usize()?;
    let output = if len != 0 {
        let offset = offset.to_usize()?;
        let Some(end) = offset.checked_add(len) else {
            return Err(InstrStop::MemoryOOG);
        };
        cx.state.resize_memory(cx.gas, offset, len)?;
        offset as u32..end as u32
    } else {
        0..0
    };
    let address = cx.state.message().destination;
    match approve_decision(cx.state.host(), scope, address)? {
        ApproveOutcome::Revert => {
            cx.state.set_output(0..0);
            Err(InstrStop::Revert)
        }
        ApproveOutcome::Grant { next, extra_gas, increment_sender_nonce, collect_max_cost } => {
            // The new-account charge: a frame that cannot pay it halts with no approval effect.
            if extra_gas != 0 {
                cx.gas.spend(extra_gas)?;
            }
            approve_apply(cx.state.host(), &next, increment_sender_nonce, collect_max_cost)?;
            cx.state.set_output(output);
            Err(InstrStop::Return)
        }
    }
}

#[instruction(EvmTypes = OstiaTypes)]
pub fn txparam(cx: _, [param]: [Word]) -> Result<out> {
    let a = active(cx.state.host())?;
    let value = a.with_tx(|tx| ostia_frames::txparam(tx, a.cur, &a.sig_hash, &to_core(param))).map_err(|_| InstrStop::OpcodeNotFound)?;
    *out = from_core(&value);
}

/// The frame data `FRAMEDATALOAD` and `FRAMEDATACOPY` read, as a handle on the transaction's own bytes (no copy): they halt in a proof frame, for an index out of range and
/// for a proof frame's data.
fn frame_data(host: &mut Evm<'_, OstiaTypes>, index: &Word) -> core::result::Result<Bytes, InstrStop> {
    let a = active(host)?;
    let data = ostia_frames::framedata(a.tx(), a.cur, &to_core(index)).map_err(|_| InstrStop::OpcodeNotFound)?;
    Ok(a.share(data))
}

#[instruction(EvmTypes = OstiaTypes)]
pub fn framedataload(cx: _, [offset, index]: [Word]) -> Result<out> {
    let data = frame_data(cx.state.host(), index)?;
    let offset = offset.to_usize_saturated();
    let mut word = [0u8; 32];
    if offset < data.len() {
        let end = (offset + 32).min(data.len());
        word[..end - offset].copy_from_slice(&data[offset..end]);
    }
    *out = Word::from_be_bytes(word);
}

#[instruction(EvmTypes = OstiaTypes, dynamic_gas)]
pub fn framedatacopy(cx: _, [memory_offset, data_offset, len, index]: [Word]) -> Result {
    // The frame is read first: the opcode halts for a proof frame and for an index out of range whatever the length is, a zero length included.
    let data = frame_data(cx.state.host(), index)?;
    let len = len.to_usize()?;
    let copy_cost = cx.state.gas_params().copy_cost(len);
    cx.gas.spend(copy_cost)?;
    if len != 0 {
        let memory_offset = memory_offset.to_usize()?;
        cx.state.resize_memory(cx.gas, memory_offset, len)?;
        cx.state.memory().set_data(memory_offset, data_offset.to_usize_saturated(), len, &data);
    }
    Ok(())
}

#[instruction(EvmTypes = OstiaTypes)]
pub fn frameparam(cx: _, [index, param]: [Word]) -> Result<out> {
    let a = active(cx.state.host())?;
    let value = a.with_tx(|tx| ostia_frames::frameparam(tx, &a.lp, a.cur, &to_core(index), &to_core(param))).map_err(|_| InstrStop::OpcodeNotFound)?;
    *out = from_core(&value);
}

#[instruction(EvmTypes = OstiaTypes)]
pub fn hasclaim(cx: _, [verifier, key, msg]: [Word]) -> Result<out> {
    let a = active(cx.state.host())?;
    let has = a.claims.has(&verifier.to_be_bytes::<32>(), &key.to_be_bytes::<32>(), &msg.to_be_bytes::<32>());
    out.write_u64(has as u64);
}

/// `TSTORE`, as the stock instruction, and the account it wrote is recorded: the frame loop clears transient storage between frames, and the table of the
/// storage has no way to list the accounts that hold some.
#[instruction(EvmTypes = OstiaTypes)]
pub fn tstore(cx: _, [key, value]: [Word]) -> Result {
    if cx.state.is_static() {
        return Err(InstrStop::StateChangeDuringStaticCall);
    }
    let destination = cx.state.message().destination;
    let host = cx.state.host();
    host.state_mut().tstore(&destination, key, value);
    // Only a running frame transaction needs the record: nothing else clears transient storage between frames.
    if host.ext().active.is_some() {
        host.ext_mut().tstore_slots.insert((destination, *key));
    }
    Ok(())
}

/// The instruction that stands in for every opcode the pure context forbids: an exceptional halt.
#[instruction(EvmTypes = OstiaTypes)]
pub fn pure_halt(cx: _) -> Result {
    let _ = &cx;
    Err(InstrStop::OpcodeNotFound)
}

/// `ADDRESS` in the pure context: it halts, and records a violation. The account at the pure context's own address holds this opcode as its code, so any call that reaches that
/// address (a call to an account that is not an active precompile) halts the verifier, as the EIP says. A verifier's own `ADDRESS` halts it anyway, so the record changes nothing.
#[instruction(EvmTypes = OstiaTypes)]
pub fn pure_trap(cx: _) -> Result {
    cx.state.host().ext_mut().pure_violation = true;
    Err(InstrStop::OpcodeNotFound)
}

/// The code an account that holds a delegation is shown with while a call to a protocol verifier is prepared: one byte that is not a delegation indicator, so the
/// account stays non-empty (the charge for a value sent to it) and its delegate is neither read nor accessed.
const MASK: [u8; 1] = [0x00];

/// The stock call instruction of `kind`, with one change: a protocol verifier is an address, not an account, so a delegation held at its address is not followed
/// (EIP-8141: a call to it halts in the callee "regardless of the code ... at that address"), and the access of the delegate is not charged. While the call is prepared
/// (its charges, the account load and the warming), the account is shown with `MASK` for code; the code goes back before the child runs.
fn call_of(stack: evm2::interpreter::StackMut<'_>, gas: &mut evm2::interpreter::Gas, state: &mut evm2::interpreter::InterpreterState<'_, '_, OstiaTypes>, kind: MessageKind) -> evm2::interpreter::Result {
    let to = stack.peek(1).map(|w| w.to_address());
    let mut masked: Option<(B256, Bytecode)> = None;
    if let Some(to) = to {
        let host = state.host();
        if host.ext().rules.as_ref().is_some_and(|rules| ostia_frames::protocol_verifier(rules, &to.0).is_some()) && host.precompiles().contains(&to) {
            let mut account = host.state_mut().account(&to).map_err(db)?;
            let code = account.load_code().map_err(db)?;
            if code.eip7702_address().is_some() {
                masked = Some((account.code_hash(), code));
                account.set_code(keccak256(MASK), Bytecode::new_legacy(Bytes::from_static(&MASK)));
            }
        }
    }
    let restore = |state: &mut evm2::interpreter::InterpreterState<'_, '_, OstiaTypes>, masked: &mut Option<(B256, Bytecode)>| {
        if let (Some((hash, code)), Some(to)) = (masked.take(), to) {
            if let Ok(mut account) = state.host().state_mut().account(&to) {
                account.set_code(hash, code);
            }
        }
    };
    let result = call_with(
        stack,
        gas,
        state,
        kind,
        |_, state, _| {
            restore(state, &mut masked);
            Ok(())
        },
        |_, _, _, _| Ok(()),
    );
    // A call that failed before its child ran has not put the code back yet.
    restore(state, &mut masked);
    result
}

#[instruction(EvmTypes = OstiaTypes, no_stack_preamble, hooked)]
pub fn call(cx: _) -> Result {
    call_of(stack, cx.gas, cx.state, MessageKind::Call)
}

#[instruction(EvmTypes = OstiaTypes, no_stack_preamble, hooked)]
pub fn callcode(cx: _) -> Result {
    call_of(stack, cx.gas, cx.state, MessageKind::CallCode)
}

#[instruction(EvmTypes = OstiaTypes, no_stack_preamble, hooked)]
pub fn delegatecall(cx: _) -> Result {
    call_of(stack, cx.gas, cx.state, MessageKind::DelegateCall)
}

#[instruction(EvmTypes = OstiaTypes, no_stack_preamble, hooked)]
pub fn staticcall(cx: _) -> Result {
    call_of(stack, cx.gas, cx.state, MessageKind::StaticCall)
}
