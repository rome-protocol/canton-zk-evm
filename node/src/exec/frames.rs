// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The frame loop of the node: the handler of type `0x06`.
//!
//! `ostia-frames` decides: which rule refuses a transaction, what each frame costs, who pays, what is skipped or unrolled, and the numbers of the settlement. This file
//! runs the frames in evm2: one transaction, one journal for all frames (so `SSTORE`'s original value, the set of accounts created, the refund counter and the
//! deletions are the transaction's, as the EIP's gas rules need), a checkpoint for each frame and one for each atomic batch, and one commit after settlement.
//!
//! A frame is a call from `ENTRY_POINT` (or from the sender, in a SENDER frame) that this loop dispatches itself, in the EIP's order: the resolved target's access is
//! charged from the frame's own gas, then the value's balance check and the new-account charge, then a protocol verifier (a proof frame evaluates it natively, any other
//! frame halts), the delegation's access charge, an active precompile, the default code of an account whose own code is empty, or the code.

use alloy_primitives::{Address, Bytes, Log, U256};
use evm2::interpreter::Word;
use evm2::{
    bytecode::Bytecode,
    env::TxEnvExt,
    evm::StateCheckpoint,
    interpreter::{GasTracker, Host, InstrStop, Message, MessageKind},
    registry::{HandlerError, HandlerResult, TxRequest},
    Evm, EvmFeatures, HostError, TxResult,
};
use ostia_frames::{
    Anchors, Begin, DefaultCode, End, Fees, FrameLoop, FrameResult, Mode, ProofEval, Rules, ATOMIC_BATCH_FLAG, ENTRY_POINT,
};

use super::ops::{approve_apply, approve_decision, from_core, read_approval, to_core};
use super::{ActiveTx, FrameOutcome, FrameTxExt, OstiaTypes};
use crate::frame_tx::{keccak_parts, FrameTransaction};

/// The activation the frame handler follows: the genesis' `ostiaFrames`, `ostiaMlDsa` and `ostiaSlhDsa`. A block takes the rule set of its time.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameSettings {
    pub frames: Option<ostia_frames::Settings>,
    pub mldsa: Option<ostia_frames::MlDsaSchedule>,
    pub slhdsa: Option<ostia_slhdsa::Settings>,
}

/// A rule of the frame transaction that refuses it. The text is the rule's name (`ostia_frames::Error`'s variant), as the guest's rejection says it.
#[derive(Debug, thiserror::Error)]
#[error("{0:?}")]
pub struct RuleError(pub ostia_frames::Error);

fn rule(e: ostia_frames::Error) -> HandlerError {
    HandlerError::external(RuleError(e))
}

/// What the handler computes once, before any frame runs.
pub(crate) struct Prepared {
    rules: Rules,
    anchors: Anchors,
    fees: Fees,
}

const WARM_ACCESS: u64 = ostia_frames::WARM_ACCESS_GAS;

fn core_u256(v: U256) -> ostia_frames::U256 {
    to_core(&v)
}

/// The static rules, the start checks and the fees. Nothing of the transaction's own is written: the sender's nonce rises at `APPROVE`.
pub(crate) fn prepare(settings: &FrameSettings, req: &mut TxRequest<'_, '_, OstiaTypes, FrameTransaction>) -> HandlerResult<Prepared> {
    let host = &mut *req.host;
    let timestamp = u64::try_from(host.block().timestamp).unwrap_or(u64::MAX);
    let rules = ostia_frames::rules_at(settings.frames.as_ref(), settings.mldsa.map(|m| m.at(timestamp)).as_ref(), settings.slhdsa.as_ref(), timestamp).ok_or(HandlerError::UnsupportedTransactionType(ostia_frames::FRAME_TX_TYPE))?;
    let tx: &FrameTransaction = req.tx.inner();
    let sender = tx.sender();
    let chain_id = host.version().chain_id;
    let base_fee = core_u256(host.block().basefee);
    let nonce = host.state_mut().account(&sender)?.nonce();
    let (anchors, fees) = tx
        .with_fields(|t| {
            let anchors = ostia_frames::static_checks(t, &rules)?;
            ostia_frames::check_start(t, chain_id, nonce)?;
            let fees = ostia_frames::fees(t, &anchors, &base_fee)?;
            Ok::<_, ostia_frames::Error>((anchors, fees))
        })
        .map_err(rule)?;
    // The sender, the coinbase and the active precompiles are warm from the start (EIP-2929, EIP-3651); a frame's target is not.
    evm2::ethereum::warm_base_accounts(host, alloy_primitives::TxKind::Create);
    host.state_mut().account(&sender)?.warm();
    Ok(Prepared { rules, anchors, fees })
}

/// One frame's result.
struct FrameRun {
    ok: bool,
    /// Execution gas used (a halt: the whole limit).
    gas_used: u64,
    /// The refund counter's change: the frame's own, when it succeeded.
    refund: i64,
    logs: Vec<Log>,
}

impl FrameRun {
    fn failed(gas_used: u64) -> Self {
        Self { ok: false, gas_used, refund: 0, logs: Vec::new() }
    }
}

fn act<'e>(host: &'e mut Evm<'_, OstiaTypes>) -> &'e mut ActiveTx {
    host.ext_mut().active.as_deref_mut().expect("a frame transaction is running")
}

pub(crate) fn execute(
    settings: &FrameSettings,
    req: TxRequest<'_, '_, OstiaTypes, FrameTransaction>,
    prepared: Prepared,
) -> HandlerResult<TxResult<OstiaTypes>> {
    let TxRequest { tx, host, .. } = req;
    // The frames run below one parent, so a tracer shows one root; every depth check counts from the starting depth.
    let depth = host.initial_call_depth();
    host.set_initial_call_depth(depth + 1);
    let result = run(settings, host, tx.inner(), prepared);
    host.set_initial_call_depth(depth);
    // The context is the handler's to release, on success and on error.
    host.ext_mut().active = None;
    host.ext_mut().tstore_slots.clear();
    host.ext_mut().validation = None;
    result
}

fn run(settings: &FrameSettings, host: &mut Evm<'_, OstiaTypes>, tx: &FrameTransaction, prepared: Prepared) -> HandlerResult<TxResult<OstiaTypes>> {
    let Prepared { rules, anchors, fees } = prepared;
    let raw = tx.as_bytes().clone();
    let txd = ostia_frames::decode(&raw).expect("the bytes decoded when the transaction was made");
    let n = txd.count();
    let sig_hash = tx.sig_hash().0;
    let sender = Address::from(txd.sender);
    let base_fee = core_u256(host.block().basefee);

    host.ext_mut().active = Some(Box::new(ActiveTx::new(raw.clone(), sig_hash, ostia_frames::claim_set(&txd, &sig_hash), sender, fees.max_cost)));
    *host.tx_env_mut() = TxEnvExt {
        origin: Address::from(ENTRY_POINT),
        gas_price: from_core(&fees.gas_price),
        chain_id: U256::from(host.version().chain_id),
        ..TxEnvExt::default()
    };

    let features = host.version().features;
    let mut outcomes: Vec<FrameOutcome> = Vec::with_capacity(n);
    let mut refund_counter: i64 = 0;
    // The atomic batch that is open: the checkpoint at its entry and the refund counter then.
    let mut batch: Option<(StateCheckpoint, i64)> = None;

    for i in 0..n {
        let frame = txd.frames()[i];
        match act(host).lp.begin_frame(&txd, i).map_err(rule)? {
            Begin::Skip => {
                // A frame of the validation prefix that does not run leaves the prefix unapproved.
                if host.ext().validation.is_some_and(|validation| i < validation.len) {
                    return Err(HandlerError::external(super::validate::ValidationRule::PrefixFrameFailed(i)));
                }
                outcomes.push(FrameOutcome { status: 2, gas_used: 0, logs: Vec::new() });
                continue;
            }
            Begin::Run { open_batch } => {
                if open_batch {
                    batch = Some((host.state().checkpoint(), refund_counter));
                }
            }
        }
        let target = Address::from(txd.resolved_target(i));
        {
            let a = act(host);
            a.cur = i;
            a.cur_flags = frame.flags;
            a.cur_target = target;
            a.cur_is_proof = frame.mode == Mode::Proof;
        }

        let run = if frame.mode == Mode::Proof { proof_frame(settings, host, &txd, i, &rules, &sig_hash)? } else { call_frame(host, &txd, i, &rules)? };

        if run.ok {
            let approval = read_approval(host);
            act(host).lp.set_approval(approval);
        }
        let result = if run.ok { FrameResult::Success } else { FrameResult::Failure };
        let end = act(host).lp.end_frame(&txd, i, result, run.gas_used).map_err(rule)?;
        let gas_used = act(host).lp.gas_used(i).unwrap_or(run.gas_used);
        // A frame of the validation prefix that fails refuses the transaction (EIP-8141, "Validation Trace Rules"); the deploy frame is no exception.
        if !run.ok && host.ext().validation.is_some() {
            return Err(HandlerError::external(super::validate::ValidationRule::PrefixFrameFailed(i)));
        }
        outcomes.push(FrameOutcome { status: run.ok as u8, gas_used, logs: run.logs });
        if run.ok {
            refund_counter = refund_counter.saturating_add(run.refund);
        }
        match end {
            End::Continue => {
                if run.ok && frame.flags & ATOMIC_BATCH_FLAG == 0 {
                    batch = None;
                }
            }
            End::Unroll { first_frame } => {
                // State, logs, warmth and the refund counter go back to the batch's entry; the executed frames keep their status and gas, with no logs.
                if let Some((checkpoint, counter)) = batch.take() {
                    host.state_mut().rollback(checkpoint, features);
                    refund_counter = counter;
                }
                for o in outcomes.iter_mut().skip(first_frame) {
                    o.logs.clear();
                }
            }
        }
        clear_transient(host);

        // A simulation of the validation prefix ends after its last frame, which must have set the payer with the sender approved: no frame after the prefix runs
        // (EIP-8141, "Mempool", rules 3, 4 and 7).
        if run.ok {
            if let Some(validation) = host.ext().validation {
                let approval = act(host).lp.approval();
                if i + 1 < validation.len {
                    if approval.payer.is_some() {
                        return Err(HandlerError::external(super::validate::ValidationRule::PayerBeforeLastFrame(i)));
                    }
                } else {
                    let payer = match approval.payer {
                        Some(payer) if approval.sender_approved => payer,
                        _ => return Err(HandlerError::external(super::validate::ValidationRule::PrefixDoesNotApprove)),
                    };
                    if validation.deploy && host.state_mut().account(&sender)?.is_empty_code_hash() {
                        return Err(HandlerError::external(super::validate::ValidationRule::DeployInstallsNoCode));
                    }
                    return Ok(TxResult::<OstiaTypes> {
                        status: true,
                        stop: InstrStop::Stop,
                        output: Bytes::new(),
                        ext: FrameTxExt { payer: Address::from(payer), frames: outcomes },
                        ..TxResult::<OstiaTypes>::default()
                    });
                }
            }
        }
    }

    let (payer, used) = {
        let a = act(host);
        (a.lp.finish().map_err(rule)?, a.lp.used().to_vec())
    };
    let settlement = ostia_frames::settle(&txd, &anchors, &fees, &used, refund_counter.max(0) as u64, &base_fee).map_err(rule)?;
    // The payer gets what it was collected over the cost, the coinbase the tip, and the base fee is burned.
    if host.feature(EvmFeatures::FEE_CHARGE) {
        let payer = Address::from(payer);
        let refund = from_core(&settlement.payer_refund);
        host.state_mut().account(&payer)?.add_balance(refund);
        let coinbase = host.block().beneficiary;
        let tip = from_core(&settlement.priority_fee_paid);
        host.state_mut().account(&coinbase)?.add_balance(tip);
    }

    Ok(TxResult::<OstiaTypes> {
        status: outcomes.iter().all(|o| o.status != 0),
        total_gas_spent: settlement.gas_used_before_refund,
        refunded: settlement.applied_refund,
        floor_gas: anchors.calldata_floor,
        stop: InstrStop::Stop,
        output: Bytes::new(),
        ext: FrameTxExt { payer: Address::from(payer), frames: outcomes },
        ..TxResult::<OstiaTypes>::default()
    })
}

/// Transient storage is discarded between frames: every slot that `TSTORE` wrote while the frame ran is set back to zero, one write for each, and the writes are journaled
/// like any other, so a rollback to a checkpoint before the frame (an unrolled batch) puts the journal back exactly as it was.
fn clear_transient(host: &mut Evm<'_, OstiaTypes>) {
    for (address, key) in std::mem::take(&mut host.ext_mut().tstore_slots) {
        host.state_mut().tstore(&address, &key, &Word::ZERO);
    }
}

fn proof_frame(settings: &FrameSettings, host: &mut Evm<'_, OstiaTypes>, txd: &ostia_frames::FrameTx<'_>, i: usize, rules: &Rules, sig_hash: &[u8; 32]) -> HandlerResult<FrameRun> {
    let limit = txd.frames()[i].exec_limit;
    // The pool checked the claims once, before it simulated: the simulation charges the frame its limit and does not run the verifier again.
    if host.ext().validation.is_some_and(|validation| validation.claims_verified) {
        return Ok(FrameRun { ok: true, gas_used: limit, refund: 0, logs: Vec::new() });
    }
    let holds = match super::claims::eval_proof_frame(rules, txd, i, sig_hash, keccak_parts) {
        ProofEval::Holds => true,
        ProofEval::Fails => false,
        ProofEval::ContractVerifier => super::pure::verify(settings, host, txd, i, sig_hash)?,
    };
    // A proof frame is charged its whole limit, whatever its verifier used.
    Ok(FrameRun { ok: holds, gas_used: limit, refund: 0, logs: Vec::new() })
}

fn host_error(e: HostError) -> HandlerResult<()> {
    match e {
        // An exceptional halt of the frame itself.
        HostError::Halt(_) => Ok(()),
        HostError::Execution(e) => Err(e.into()),
    }
}

/// The charge of an account's access in the frame's own gas: warm, or cold (EIP-2929).
fn access_cost(host: &Evm<'_, OstiaTypes>, is_cold: bool) -> u64 {
    WARM_ACCESS + if is_cold { host.version().gas_params.cold_account_additional_cost() } else { 0 }
}

/// A DEFAULT, VERIFY or SENDER frame.
fn call_frame(host: &mut Evm<'_, OstiaTypes>, txd: &ostia_frames::FrameTx<'_>, i: usize, rules: &Rules) -> HandlerResult<FrameRun> {
    let f = txd.frames()[i];
    let limit = f.exec_limit;
    let target = Address::from(txd.resolved_target(i));
    let sender = Address::from(txd.sender);
    let caller = if f.mode == Mode::Sender { sender } else { Address::from(ENTRY_POINT) };
    host.tx_env_mut().origin = caller;
    let features = host.version().features;
    let checkpoint = host.state().checkpoint();
    let log_start = host.logs().len();
    let mut gas = GasTracker::new(limit);

    // The frame fails and its state, warmth and logs go back to its entry. A halt consumes the whole limit.
    macro_rules! fail {
        (halt) => {{
            host.state_mut().rollback(checkpoint, features);
            return Ok(FrameRun::failed(limit));
        }};
        (revert) => {{
            host.state_mut().rollback(checkpoint, features);
            return Ok(FrameRun::failed(limit - gas.remaining()));
        }};
    }

    // 1. The resolved target's access, from the frame's own gas, before the balance check and before dispatch. A cold account that the frame cannot pay for is not read.
    let cold_access = access_cost(host, true);
    let load = match Host::load_account(host, &target, true, gas.remaining() < cold_access) {
        Ok(load) => load,
        Err(e) => {
            host_error(e)?;
            fail!(halt)
        }
    };
    if gas.spend(access_cost(host, load.is_cold)).is_err() {
        fail!(halt);
    }
    // 2. The value: the balance check (a frame that cannot cover it reverts, keeping what it was charged), then the new-account charge.
    if !f.value.is_zero() {
        let balance = host.state_mut().account(&caller)?.balance();
        if balance < from_core(&f.value) {
            fail!(revert);
        }
        let dead = ostia_frames::is_dead(load.nonce, &to_core(&load.balance), !load.code.is_empty());
        if gas.spend(ostia_frames::value_charge(&f.value, dead)).is_err() {
            fail!(halt);
        }
    }
    // A protocol verifier is claim-only: a frame that is not a proof frame halts, after the value's steps (the EIP's order).
    if ostia_frames::protocol_verifier(rules, &target.0).is_some() {
        fail!(halt);
    }
    // The default code is for an account whose own code is empty (its code hash is the empty one): an account that delegates is not that, whatever its delegate
    // resolves to (EIP-8141, "Protocol Verifiers": the delegating account "executes that empty code, not ... the default account code").
    let has_own_code = !load.code.is_empty();
    // 3. A delegation: the delegate's access is charged, and an active precompile or a protocol verifier as the delegate resolves to empty code.
    let mut code = load.code.clone();
    let mut code_address = target;
    if let Some(delegate) = code.eip7702_address() {
        let dload = match Host::load_account(host, &delegate, true, gas.remaining() < cold_access) {
            Ok(load) => load,
            Err(e) => {
                host_error(e)?;
                fail!(halt)
            }
        };
        if gas.spend(access_cost(host, dload.is_cold)).is_err() {
            fail!(halt);
        }
        if ostia_frames::protocol_verifier(rules, &delegate.0).is_some() || host.precompiles().contains(&delegate) {
            code = Bytecode::default();
        } else {
            code = dload.code;
            code_address = delegate;
        }
    }
    // 4. Dispatch.
    let is_precompile = host.precompiles().contains(&target);
    if f.mode == Mode::Verify && !is_precompile && !has_own_code {
        // The default code of an account with no code: the core decides.
        let decision = {
            let a = act(host);
            ostia_frames::default_code(Mode::Verify, f.flags, f.data.len(), &a.claims, &target.0, &a.sig_hash)
        };
        match decision {
            DefaultCode::Revert | DefaultCode::Return => fail!(revert),
            DefaultCode::Approve(scope) => {
                let outcome = match approve_decision(host, &U256::from(scope), target) {
                    Ok(o) => o,
                    Err(_) => fail!(halt),
                };
                match outcome {
                    ostia_frames::ApproveOutcome::Revert => fail!(revert),
                    ostia_frames::ApproveOutcome::Grant { next, extra_gas, increment_sender_nonce, collect_max_cost } => {
                        if gas.spend(extra_gas).is_err() || approve_apply(host, &next, increment_sender_nonce, collect_max_cost).is_err() {
                            fail!(halt);
                        }
                    }
                }
                return Ok(FrameRun { ok: true, gas_used: limit - gas.remaining(), refund: 0, logs: host.logs()[log_start..].to_vec() });
            }
        }
    }
    let mut message = Message::<OstiaTypes> {
        kind: if f.mode == Mode::Verify { MessageKind::StaticCall } else { MessageKind::Call },
        depth: host.initial_call_depth(),
        gas_limit: gas.remaining(),
        destination: target,
        call_target: target,
        caller,
        input: Bytes::copy_from_slice(f.data).into(),
        value: from_core(&f.value),
        code,
        code_address,
        ..Message::<OstiaTypes>::default()
    };
    let result = host.execute_message(&mut message)?;
    gas.spend_all();
    gas.merge_child_gas(result.gas, result.stop);
    let ok = result.stop.is_success();
    if !ok {
        host.state_mut().rollback(checkpoint, features);
        return Ok(FrameRun::failed(limit - gas.remaining()));
    }
    Ok(FrameRun { ok, gas_used: limit - gas.remaining(), refund: gas.refunded(), logs: host.logs()[log_start..].to_vec() })
}
