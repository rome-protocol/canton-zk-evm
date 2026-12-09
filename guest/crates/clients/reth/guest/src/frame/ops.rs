//! The six frame instructions, the pure-context gating of the others, and `GASPRICE` in a frame transaction.
//!
//! canton-zk-evm change (new file). Every decision is the core crate's (`txparam`, `frameparam`, `framedata`,
//! `ClaimSet::has`, `approve`); what is here is the instruction's own: its operands, its gas, its memory and the
//! halt or the revert. In a transaction of any other type, and in a proof frame's pure context, each of the six halts.

use alloy_evm::Database;
use alloy_primitives::{Address, Bytes, U256};
use ostia_frames::{
    approve as core_approve, decode, framedata, frameparam, is_dead, txparam, Approval, ApproveInput, ApproveOutcome, Halt,
    MLDSA65_VERIFIER, MLDSA87_VERIFIER, OPS, OP_APPROVE, OP_FRAMEDATACOPY, OP_FRAMEDATALOAD, OP_FRAMEPARAM, OP_HASCLAIM, OP_TXPARAM,
};
use revm::{
    context::{BlockEnv, CfgEnv, Context, Journal, TxEnv},
    context_interface::{journaled_state::account::JournaledAccountTr, ContextTr, Host, JournalTr},
    handler::instructions::EthInstructions,
    interpreter::{
        as_usize_or_fail, as_usize_saturated, gas, instructions::instruction_table, instructions::system::copy_cost_and_memory_resize,
        interpreter::EthInterpreter, interpreter_types::{InputsTr, LoopControl, StackTr}, push, Instruction, InstructionContext,
        InstructionResult, InterpreterAction,
    },
};

use super::chain::{read_approval, write_approval, FrameChain};

/// The EVM context of the guest.
pub type OstiaCtx<DB> = Context<BlockEnv, TxEnv, CfgEnv, DB, Journal<DB>, FrameChain>;

/// `popn!` of revm, through the trait: the concrete stack's own `popn` is the unsafe one.
macro_rules! popn {
    ([$($x:ident),*], $i:expr) => {
        let Some([$($x),*]) = StackTr::popn(&mut $i.stack) else {
            $i.halt_underflow();
            return;
        };
    };
}

type Ictx<'a, DB> = InstructionContext<'a, OstiaCtx<DB>, EthInterpreter>;

/// The stock instruction at `OP`, as a constant: the stock function is called, never the whole table copied.
struct Stock<DB, const OP: usize>(core::marker::PhantomData<DB>);

impl<DB: Database, const OP: usize> Stock<DB, OP> {
    const INSTRUCTION: Instruction<EthInterpreter, OstiaCtx<DB>> = instruction_table::<EthInterpreter, OstiaCtx<DB>>()[OP];
}

fn to_core(v: U256) -> ostia_frames::U256 {
    ostia_frames::U256::from_be_bytes(&v.to_be_bytes::<32>())
}

fn from_core(v: ostia_frames::U256) -> U256 {
    U256::from_be_bytes(v.to_be_bytes())
}

/// The executing frame transaction, or a halt of the instruction: none is running, or the pure context is in force.
macro_rules! active_or_halt {
    ($c:expr) => {
        match $c.host.chain.active.as_deref() {
            Some(a) if !$c.host.chain.pure_ctx => a,
            _ => {
                $c.interpreter.halt(InstructionResult::OpcodeNotFound);
                return;
            }
        }
    };
}

fn txparam_op<DB: Database>(c: Ictx<'_, DB>) {
    let a = active_or_halt!(c);
    popn!([param], c.interpreter);
    let tx = decode(&a.raw).expect("the transaction decoded when it began");
    match txparam(&tx, a.cur, &a.sig_hash, &to_core(param)) {
        Ok(v) => push!(c.interpreter, from_core(v)),
        Err(Halt) => c.interpreter.halt(InstructionResult::OpcodeNotFound),
    }
}

fn frameparam_op<DB: Database>(c: Ictx<'_, DB>) {
    let a = active_or_halt!(c);
    popn!([index, param], c.interpreter);
    let tx = decode(&a.raw).expect("the transaction decoded when it began");
    match frameparam(&tx, &a.lp, a.cur, &to_core(index), &to_core(param)) {
        Ok(v) => push!(c.interpreter, from_core(v)),
        Err(Halt) => c.interpreter.halt(InstructionResult::OpcodeNotFound),
    }
}

fn hasclaim_op<DB: Database>(c: Ictx<'_, DB>) {
    let a = active_or_halt!(c);
    popn!([verifier, key, msg], c.interpreter);
    let holds = a.claims.has(&verifier.to_be_bytes::<32>(), &key.to_be_bytes::<32>(), &msg.to_be_bytes::<32>());
    push!(c.interpreter, U256::from(holds as u8));
}

fn framedataload_op<DB: Database>(c: Ictx<'_, DB>) {
    let a = active_or_halt!(c);
    popn!([offset, index], c.interpreter);
    let tx = decode(&a.raw).expect("the transaction decoded when it began");
    let data = match framedata(&tx, a.cur, &to_core(index)) {
        Ok(d) => d,
        Err(Halt) => {
            c.interpreter.halt(InstructionResult::OpcodeNotFound);
            return;
        }
    };
    // As CALLDATALOAD: bytes past the end read as zeros.
    let offset = as_usize_saturated!(offset);
    let mut word = [0u8; 32];
    if offset < data.len() {
        let n = (data.len() - offset).min(32);
        word[..n].copy_from_slice(&data[offset..offset + n]);
    }
    push!(c.interpreter, U256::from_be_bytes(word));
}

fn framedatacopy_op<DB: Database>(c: Ictx<'_, DB>) {
    let a = active_or_halt!(c);
    popn!([memory_offset, data_offset, len, index], c.interpreter);
    let tx = decode(&a.raw).expect("the transaction decoded when it began");
    let data = match framedata(&tx, a.cur, &to_core(index)) {
        Ok(d) => d,
        Err(Halt) => {
            c.interpreter.halt(InstructionResult::OpcodeNotFound);
            return;
        }
    };
    let len = as_usize_or_fail!(c.interpreter, len);
    // As CALLDATACOPY: 3 per word and the memory expansion, on top of the instruction's own 3.
    let Some(memory_offset) = copy_cost_and_memory_resize(c.interpreter, c.host.gas_params(), memory_offset, len) else {
        return;
    };
    let data_offset = as_usize_saturated!(data_offset);
    c.interpreter.memory.set_data(memory_offset, data_offset, len, data);
}

fn approve_op<DB: Database>(c: Ictx<'_, DB>) {
    let (host, interp) = (c.host, c.interpreter);
    let Some(active) = host.chain.active.as_deref() else {
        interp.halt(InstructionResult::OpcodeNotFound);
        return;
    };
    if host.chain.pure_ctx {
        interp.halt(InstructionResult::OpcodeNotFound);
        return;
    }
    popn!([offset, length, scope], interp);
    // The region becomes the return data, as RETURN's: its expansion is the instruction's only gas.
    let len = as_usize_or_fail!(interp, length);
    let mut output = Bytes::new();
    if len != 0 {
        let off = as_usize_or_fail!(interp, offset);
        if !interp.resize_memory(host.gas_params(), off, len) {
            return;
        }
        output = interp.memory.slice_len(off, len).to_vec().into();
    }

    let tx = decode(&active.raw).expect("the transaction decoded when it began");
    let cur = active.cur;
    let frame_flags = tx.frames()[cur].flags;
    let resolved = tx.resolved_target(cur);
    let sender = Address::from(tx.sender);
    let max_cost = active.max_cost;
    let address = interp.input.target_address();

    let journal = &mut host.journaled_state;
    let approval = read_approval(journal);
    let (payer_balance, sender_dead) = match approve_facts(journal, Address::from(resolved), sender) {
        Ok(x) => x,
        Err(e) => {
            *host.error() = Err(e.into());
            interp.halt_fatal();
            return;
        }
    };
    let outcome = core_approve(
        &approval,
        &ApproveInput {
            scope: to_core(scope),
            address: address.0 .0,
            frame_flags,
            resolved_target: resolved,
            sender: sender.0 .0,
            payer_balance: to_core(payer_balance),
            sender_dead,
            max_cost: to_core(max_cost),
        },
    );
    match outcome {
        ApproveOutcome::Revert => {
            interp.bytecode.set_action(InterpreterAction::new_return(InstructionResult::Revert, Bytes::new(), interp.gas));
        }
        ApproveOutcome::Grant { next, extra_gas, increment_sender_nonce, collect_max_cost } => {
            // The new-account charge, before any effect: a frame that cannot pay it halts with none applied.
            gas!(interp, extra_gas);
            let journal = &mut host.journaled_state;
            if let Err(e) = apply_grant(journal, &next, Address::from(resolved), sender, max_cost, increment_sender_nonce, collect_max_cost) {
                *host.error() = Err(e.into());
                interp.halt_fatal();
                return;
            }
            interp.bytecode.set_action(InterpreterAction::new_return(InstructionResult::Return, output, interp.gas));
        }
    }
}

/// The balance of the frame's resolved target, and whether the sender is dead (EIP-161: no code, nonce 0, balance 0).
pub fn approve_facts<J: JournalTr>(journal: &mut J, resolved: Address, sender: Address) -> Result<(U256, bool), <J::Database as revm::context_interface::Database>::Error> {
    let payer_balance = journal.load_account(resolved)?.data.info.balance;
    let s = journal.load_account_with_code(sender)?.data;
    let dead = is_dead(s.info.nonce, &to_core(s.info.balance), !s.info.is_empty_code_hash());
    Ok((payer_balance, dead))
}

/// The effects of a granted approval, journaled: the sender's nonce, the payer's balance, the approval context.
pub fn apply_grant<J: JournalTr>(
    journal: &mut J,
    next: &Approval,
    payer: Address,
    sender: Address,
    max_cost: U256,
    increment_sender_nonce: bool,
    collect_max_cost: bool,
) -> Result<(), <J::Database as revm::context_interface::Database>::Error> {
    if increment_sender_nonce {
        let mut acct = journal.load_account_mut(sender)?.data;
        acct.bump_nonce();
    }
    if collect_max_cost {
        let mut acct = journal.load_account_mut(payer)?.data;
        acct.decr_balance(max_cost);
    }
    write_approval(journal, next);
    Ok(())
}

/// `GASPRICE` in a frame transaction returns the transaction's one value in every frame, which can be above 128 bits.
fn gasprice_op<DB: Database>(c: Ictx<'_, DB>) {
    match c.host.chain.active.as_deref() {
        Some(a) if !c.host.chain.pure_ctx => push!(c.interpreter, a.gas_price),
        Some(_) => c.interpreter.halt(InstructionResult::OpcodeNotFound),
        None => Stock::<DB, 0x3a>::INSTRUCTION.execute(c),
    }
}

/// Each instruction the pure context bans, as the stock one outside it.
fn banned_in_pure<const OP: usize, DB: Database>(c: Ictx<'_, DB>) {
    if c.host.chain.pure_ctx {
        c.interpreter.halt(InstructionResult::OpcodeNotFound);
        return;
    }
    Stock::<DB, OP>::INSTRUCTION.execute(c)
}

/// `CALL`, `CALLCODE` and `DELEGATECALL`: halt in the pure context, and are `call_op` outside it.
fn banned_call_in_pure<const OP: usize, DB: Database>(c: Ictx<'_, DB>) {
    if c.host.chain.pure_ctx {
        c.interpreter.halt(InstructionResult::OpcodeNotFound);
        return;
    }
    call_op::<DB, OP>(c)
}

/// `STATICCALL`: in the pure context only to an active precompile.
fn staticcall_op<DB: Database>(c: Ictx<'_, DB>) {
    if c.host.chain.pure_ctx {
        // Operands from the top: gas, address.
        let allowed = c.interpreter.stack.data().iter().rev().nth(1).is_some_and(|a| {
            let b = a.to_be_bytes::<32>();
            let addr = Address::from_slice(&b[12..]);
            b[..12].iter().all(|x| *x == 0) && c.host.chain.precompiles.contains(&addr)
        });
        if !allowed {
            c.interpreter.halt(InstructionResult::OpcodeNotFound);
            return;
        }
    }
    call_op::<DB, 0xfa>(c)
}

/// A call instruction: the stock one, but a call to a protocol verifier does not follow a delegation held at its address.
fn call_op<DB: Database, const OP: usize>(c: Ictx<'_, DB>) {
    // Operands from the top: gas, address.
    let to = c.interpreter.stack.data().iter().rev().nth(1).map(|a| Address::from_slice(&a.to_be_bytes::<32>()[12..]));
    if to.is_some_and(|a| a == Address::from(MLDSA65_VERIFIER) || a == Address::from(MLDSA87_VERIFIER)) {
        return verifier_call::<DB, OP>(c);
    }
    Stock::<DB, OP>::INSTRUCTION.execute(c)
}

/// A protocol verifier is an address, not an account: a delegation designation held at it is not followed, so the call neither reads nor
/// charges the access of the delegate, and the callee (the verifier's own address, which the precompile provider halts) consumes the gas
/// forwarded. The stock `CALL`, `CALLCODE`, `DELEGATECALL` and `STATICCALL` of revm, with the one change that the target's code is not loaded.
fn verifier_call<DB: Database, const OP: usize>(mut c: Ictx<'_, DB>) {
    use revm::{
        context_interface::host::LoadError,
        interpreter::{
            instructions::contract::get_memory_input_and_out_ranges, interpreter_action::FrameInput, CallInput, CallInputs, CallScheme,
            CallValue,
        },
    };
    let has_value = OP == 0xf1 || OP == 0xf2;
    let (local_gas_limit, to, value) = if has_value {
        popn!([gas, to, value], c.interpreter);
        (gas, to, value)
    } else {
        popn!([gas, to], c.interpreter);
        (gas, to, U256::ZERO)
    };
    let to = Address::from_slice(&to.to_be_bytes::<32>()[12..]);
    let local_gas_limit = u64::try_from(local_gas_limit).unwrap_or(u64::MAX);
    let has_transfer = !value.is_zero();
    if OP == 0xf1 && c.interpreter.runtime_flag.is_static() && has_transfer {
        c.interpreter.halt(InstructionResult::CallNotAllowedInsideStatic);
        return;
    }
    let Some((input, return_memory_offset)) = get_memory_input_and_out_ranges(c.interpreter, c.host.gas_params()) else {
        return;
    };
    macro_rules! spend {
        ($cost:expr) => {
            if !c.interpreter.gas.record_cost($cost) {
                c.interpreter.halt_oog();
                return;
            }
        };
    }
    if has_transfer {
        spend!(c.host.gas_params().transfer_value_cost());
    }
    let additional_cold = c.host.gas_params().cold_account_additional_cost();
    let remaining = c.interpreter.gas.remaining();
    let account = match c.host.load_account_info_skip_cold_load(to, false, remaining < additional_cold) {
        Ok(a) => a,
        Err(LoadError::ColdLoadSkipped) => {
            c.interpreter.halt_oog();
            return;
        }
        Err(LoadError::DBError) => {
            c.interpreter.halt_fatal();
            return;
        }
    };
    let mut cost = 0;
    if account.is_cold {
        cost += additional_cold;
    }
    if OP == 0xf1 && account.is_empty {
        cost += c.host.gas_params().new_account_cost(true, has_transfer);
    }
    spend!(cost);
    let reduced = c.host.gas_params().call_stipend_reduction(c.interpreter.gas.remaining());
    let mut gas_limit = core::cmp::min(reduced, local_gas_limit);
    spend!(gas_limit);
    if has_transfer {
        gas_limit = gas_limit.saturating_add(c.host.gas_params().call_stipend());
    }
    let this = c.interpreter.input.target_address();
    let (target_address, caller, value, scheme, is_static) = match OP {
        0xf1 => (to, this, CallValue::Transfer(value), CallScheme::Call, c.interpreter.runtime_flag.is_static()),
        0xf2 => (this, this, CallValue::Transfer(value), CallScheme::CallCode, c.interpreter.runtime_flag.is_static()),
        0xf4 => (this, c.interpreter.input.caller_address(), CallValue::Apparent(c.interpreter.input.call_value()), CallScheme::DelegateCall, c.interpreter.runtime_flag.is_static()),
        _ => (to, this, CallValue::Transfer(U256::ZERO), CallScheme::StaticCall, true),
    };
    c.interpreter.bytecode.set_action(InterpreterAction::NewFrame(FrameInput::Call(Box::new(CallInputs {
        input: CallInput::SharedBuffer(input),
        gas_limit,
        target_address,
        caller,
        bytecode_address: to,
        known_bytecode: (revm::primitives::KECCAK_EMPTY, revm::bytecode::Bytecode::default()),
        value,
        scheme,
        is_static,
        return_memory_offset,
        reservoir: c.interpreter.gas.reservoir(),
    }))));
}

/// The instruction table: the stock one, plus, once frame transactions are in force, the six instructions, `GASPRICE`
/// and the pure-context gating. Before that the table is the stock one, so the blocks before it run as they did.
pub fn instructions<DB: Database>(spec: revm::primitives::hardfork::SpecId, frames_in_force: bool) -> EthInstructions<EthInterpreter, OstiaCtx<DB>> {
    let mut t = EthInstructions::new_mainnet_with_spec(spec);
    if !frames_in_force {
        return t;
    }
    let info = |op: u8| OPS.iter().find(|o| o.opcode == op).expect("one of the six").gas;
    t.insert_instruction(OP_APPROVE, Instruction::new(approve_op::<DB>, info(OP_APPROVE)));
    t.insert_instruction(OP_TXPARAM, Instruction::new(txparam_op::<DB>, info(OP_TXPARAM)));
    t.insert_instruction(OP_FRAMEDATALOAD, Instruction::new(framedataload_op::<DB>, info(OP_FRAMEDATALOAD)));
    t.insert_instruction(OP_FRAMEDATACOPY, Instruction::new(framedatacopy_op::<DB>, info(OP_FRAMEDATACOPY)));
    t.insert_instruction(OP_FRAMEPARAM, Instruction::new(frameparam_op::<DB>, info(OP_FRAMEPARAM)));
    t.insert_instruction(OP_HASCLAIM, Instruction::new(hasclaim_op::<DB>, info(OP_HASCLAIM)));

    macro_rules! swap {
        ($op:literal, $f:expr) => {{
            let g = t.instruction_table[$op].static_gas();
            t.insert_instruction($op, Instruction::new($f, g));
        }};
    }
    // ADDRESS to CALLER, EXTCODESIZE, EXTCODECOPY, EXTCODEHASH, BLOCKHASH to SLOTNUM, SLOAD, TLOAD.
    swap!(0x30, banned_in_pure::<0x30, DB>);
    swap!(0x31, banned_in_pure::<0x31, DB>);
    swap!(0x32, banned_in_pure::<0x32, DB>);
    swap!(0x33, banned_in_pure::<0x33, DB>);
    swap!(0x3b, banned_in_pure::<0x3b, DB>);
    swap!(0x3c, banned_in_pure::<0x3c, DB>);
    swap!(0x3f, banned_in_pure::<0x3f, DB>);
    swap!(0x40, banned_in_pure::<0x40, DB>);
    swap!(0x41, banned_in_pure::<0x41, DB>);
    swap!(0x42, banned_in_pure::<0x42, DB>);
    swap!(0x43, banned_in_pure::<0x43, DB>);
    swap!(0x44, banned_in_pure::<0x44, DB>);
    swap!(0x45, banned_in_pure::<0x45, DB>);
    swap!(0x46, banned_in_pure::<0x46, DB>);
    swap!(0x47, banned_in_pure::<0x47, DB>);
    swap!(0x48, banned_in_pure::<0x48, DB>);
    swap!(0x49, banned_in_pure::<0x49, DB>);
    swap!(0x4a, banned_in_pure::<0x4a, DB>);
    swap!(0x4b, banned_in_pure::<0x4b, DB>);
    swap!(0x54, banned_in_pure::<0x54, DB>);
    swap!(0x5c, banned_in_pure::<0x5c, DB>);
    swap!(0x3a, gasprice_op::<DB>);
    swap!(0xf1, banned_call_in_pure::<0xf1, DB>);
    swap!(0xf2, banned_call_in_pure::<0xf2, DB>);
    swap!(0xf4, banned_call_in_pure::<0xf4, DB>);
    swap!(0xfa, staticcall_op::<DB>);
    t
}
