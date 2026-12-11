//! A frame transaction, run on the guest's EVM: the adapter rules of the design (AR1 to AR24), around the core crate's
//! decisions.
//!
//! canton-zk-evm change (new file). Everything that decides validity, gas and payment is the core crate's: `static_checks`,
//! `check_start`, `sig_hash`, `fees`, `FrameLoop`, `eval_proof_frame`, `default_code`, `approve`, `settle`. What is here
//! runs a frame in the EVM, through revm's own frame machinery, in **one** journal for the whole transaction, so that an
//! SSTORE's original value, the set of accounts created, the refund counter and the scheduled deletions are the
//! transaction's and not a frame's (AR39).
//!
//! One frame, in order: its own transient storage (AR5), its caller and so `ORIGIN` (AR4); a checkpoint; the entry access
//! charge of the resolved target from the frame's own limit (AR11); then, for a frame with value, the balance check
//! (AR17), the new-account charge (AR9) and, for a delegating target, the delegate's access charge (AR18); then the code.
//! A frame that fails takes its journal checkpoint back, its warm accesses with it.

use alloy_evm::Database;
use alloy_primitives::{Address, Bytes, Log, U256, KECCAK256_EMPTY};
use ostia_frames::{
    check_start, claim_set, decode, default_code, eval_proof_frame, fees, is_dead, protocol_verifier, resolve_claim, settle, sig_hash,
    fits_block, static_checks, unroll_receipts, value_charge, ApproveInput, ApproveOutcome, Begin, DefaultCode, End, FrameLoop, FrameReceipt as CoreReceipt, FrameResult as LoopResult,
    FrameTx, Mode, ProofEval, Rules, Status, ATOMIC_BATCH_FLAG, FRAME_TX_TYPE,
};
use revm::{
    context::{result::{ExecutionResult, Output, SuccessReason}, LocalContextTr, TxEnv},
    context_interface::{
        journaled_state::{JournalCheckpoint, JournalLoadError},
        result::{EVMError, HaltReason, InvalidTransaction, ResultAndState, ResultGas},
        Cfg, ContextTr, JournalTr,
    },
    handler::{EthFrame, Handler, MainnetHandler, PrecompileProvider, FrameResult},
    interpreter::{interpreter_action::FrameInit, CallInput, CallInputs, CallScheme, CallValue, FrameInput, SharedMemory},
    primitives::AddressSet,
};

use super::{
    chain::{entry_point, read_approval, Active},
    error::{adapter_name, rule_name, AdapterRule},
    evm::OstiaEvm,
    ops::{apply_grant, approve_facts, pure_instructions, OstiaCtx},
    receipt::{FrameEntry, FrameReceipt},
    tx::{keccak_parts, FrameTransaction},
};

const WARM_ACCESS: u64 = 100;
const COLD_ACCOUNT_ACCESS: u64 = 2_600;
const COLD_ADDITIONAL: u64 = COLD_ACCOUNT_ACCESS - WARM_ACCESS;

fn to_core(v: U256) -> ostia_frames::U256 {
    ostia_frames::U256::from_be_bytes(&v.to_be_bytes::<32>())
}

fn from_core(v: ostia_frames::U256) -> U256 {
    U256::from_be_bytes(v.to_be_bytes())
}

/// What a frame transaction left: the state and the result for the block executor, and the receipt.
#[derive(Debug)]
pub struct FrameOutcome {
    /// The result and the state changes.
    pub result: ResultAndState<HaltReason>,
    /// Its receipt, but for the cumulative gas, which the block executor sets.
    pub receipt: FrameReceipt,
    /// The gas the payer is charged, which the block counts.
    pub gas_used: u64,
}

/// What a frame leaves, before the loop's own bookkeeping.
struct FrameRun {
    ok: bool,
    gas_used: u64,
    refund: i64,
    logs: Vec<Log>,
}

struct Batch {
    cp: JournalCheckpoint,
    refund: i64,
}

/// An error of the core crate as the invalid-transaction error that names the rule.
fn rule<E>(e: ostia_frames::Error) -> EVMError<E> {
    EVMError::Transaction(InvalidTransaction::Str(rule_name(&e).into()))
}

fn adapter<E>(r: AdapterRule) -> EVMError<E> {
    EVMError::Transaction(InvalidTransaction::Str(adapter_name(r).into()))
}

impl<DB: Database, I> OstiaEvm<DB, I> {
    /// Runs a frame transaction, from `sender` (the block's sender for it), and returns what it left, or the invalid-transaction
    /// error that names the rule it broke. The journal is clean afterwards either way.
    pub fn transact_frame_tx(&mut self, ftx: &FrameTransaction, sender: Address, block_gas_used: u64) -> Result<FrameOutcome, EVMError<DB::Error>> {
        match self.run_frame_tx(ftx, sender, block_gas_used) {
            Ok(o) => Ok(o),
            Err(e) => {
                self.reset();
                Err(e)
            }
        }
    }

    fn reset(&mut self) {
        let ctx = &mut self.inner.ctx;
        ctx.chain.active = None;
        ctx.journaled_state.discard_tx();
        ctx.local.clear();
        self.inner.frame_stack.clear();
    }

    fn active(&self) -> &Active {
        self.inner.ctx.chain.active.as_deref().expect("a frame transaction is running")
    }

    fn active_mut(&mut self) -> &mut Active {
        self.inner.ctx.chain.active.as_deref_mut().expect("a frame transaction is running")
    }

    fn run_frame_tx(&mut self, ftx: &FrameTransaction, sender: Address, block_gas_used: u64) -> Result<FrameOutcome, EVMError<DB::Error>> {
        let Some(rules) = self.frames else {
            return Err(adapter(AdapterRule::NotActive));
        };
        if let Some(e) = ftx.decode_error() {
            return Err(rule(e));
        }
        let raw = ftx.raw().clone();
        let tx = decode(&raw).map_err(rule)?;
        if Address::from(tx.sender) != sender {
            return Err(adapter(AdapterRule::SenderMismatch));
        }
        let anchors = static_checks(&tx, &rules).map_err(rule)?;
        // The transaction's whole reservation must fit what is left of the block's gas (AR21).
        if !fits_block(&anchors, self.inner.ctx.block.gas_limit, block_gas_used) {
            return Err(adapter(AdapterRule::BlockGasReservation));
        }

        // The accesses a transaction begins with (EIP-2929, EIP-3651): the precompiles and the coinbase are warm. The sender is,
        // once it is loaded. The verifiers are not warm (`warm_addresses` leaves them out).
        let (coinbase, base_fee, chain_id) = {
            let ctx = &mut self.inner.ctx;
            let spec = ctx.cfg.spec;
            ctx.journaled_state.set_spec_id(spec);
            let warm: Vec<Address> = <_ as PrecompileProvider<OstiaCtx<DB>>>::warm_addresses(&self.inner.precompiles).collect();
            if ctx.journaled_state.precompile_addresses().is_empty() {
                ctx.journaled_state.warm_precompiles(warm.iter().copied().collect::<AddressSet>());
            }
            ctx.chain.precompiles = warm;
            let coinbase = ctx.block.beneficiary;
            ctx.journaled_state.warm_coinbase_account(coinbase);
            (coinbase, ostia_frames::U256::from_u64(ctx.block.basefee), ctx.cfg.chain_id)
        };

        // The whole transaction environment is this transaction's: revm sets it only when it starts a type 0 to 4 transaction or a
        // system call, so what is left in it is the last one's (its blob hashes, for one: `BLOBHASH` reads them, and is 0 here, AR23).
        // `GASPRICE` is the transaction's own figure (`Active::gas_price`), not this field's.
        self.inner.ctx.tx = TxEnv { tx_type: FRAME_TX_TYPE, caller: sender, ..Default::default() };

        let sender_nonce = self.inner.ctx.journaled_state.load_account(sender).map_err(EVMError::Database)?.data.info.nonce;
        check_start(&tx, chain_id, sender_nonce).map_err(rule)?;
        let sig = sig_hash(&tx, keccak_parts).map_err(rule)?;
        let claims = claim_set(&tx, &sig);
        let fees = fees(&tx, &anchors, &base_fee).map_err(rule)?;

        // SAFETY: `tx` borrows only from the buffer of `raw`. `Bytes::clone` shares that buffer, so the clone kept in `Active::_raw`, which is never replaced or
        // mutated, keeps it alive for as long as the `Active` lives, and `Active::tx()` hands the transaction out with the lifetime of a borrow of the `Active`.
        let decoded = unsafe { core::mem::transmute::<FrameTx<'_>, FrameTx<'static>>(tx) };
        self.inner.ctx.chain.active = Some(Box::new(Active {
            _raw: raw.clone(),
            tx: decoded,
            sig_hash: sig,
            claims,
            lp: FrameLoop::new(),
            cur: 0,
            gas_price: from_core(fees.gas_price),
            max_cost: from_core(fees.max_cost),
            sender,
        }));

        let n = tx.frames().len();
        let mut frame_logs: Vec<Vec<Log>> = Vec::with_capacity(n);
        let mut refund: i64 = 0;
        let mut batch: Option<Batch> = None;
        for i in 0..n {
            let begin = self.active_mut().lp.begin_frame(&tx, i).map_err(rule)?;
            let Begin::Run { open_batch } = begin else {
                frame_logs.push(Vec::new());
                continue;
            };
            if open_batch {
                batch = Some(Batch { cp: self.inner.ctx.journaled_state.checkpoint(), refund });
            }
            self.active_mut().cur = i;
            let run = self.run_frame(&tx, i, &rules, sender)?;

            // The approval context as the journal holds it after the frame: its effects stay with a frame that held, go with one that did not.
            let approval = read_approval(&mut self.inner.ctx.journaled_state);
            let lp = &mut self.active_mut().lp;
            lp.set_approval(approval);
            let end = lp
                .end_frame(&tx, i, if run.ok { LoopResult::Success } else { LoopResult::Failure }, run.gas_used)
                .map_err(rule)?;
            if run.ok {
                refund += run.refund;
                frame_logs.push(run.logs);
            } else {
                frame_logs.push(Vec::new());
            }
            match end {
                End::Continue => {
                    if batch.is_some() && tx.frames()[i].flags & ATOMIC_BATCH_FLAG == 0 {
                        self.inner.ctx.journaled_state.checkpoint_commit();
                        batch = None;
                    }
                }
                End::Unroll { first_frame } => {
                    let b = batch.take().expect("a batch is open when one unrolls");
                    self.inner.ctx.journaled_state.checkpoint_revert(b.cp);
                    refund = b.refund;
                    self.unroll_logs(&mut frame_logs[..=i], first_frame);
                }
            }
        }

        let payer = self.active().lp.finish().map_err(rule)?;
        let settlement = settle(&tx, &anchors, &fees, self.active().lp.used(), refund.max(0) as u64, &base_fee).map_err(rule)?;
        let payer_addr = Address::from(payer);
        {
            let journal = &mut self.inner.ctx.journaled_state;
            journal.balance_incr(payer_addr, from_core(settlement.payer_refund)).map_err(EVMError::Database)?;
            journal.balance_incr(coinbase, from_core(settlement.priority_fee_paid)).map_err(EVMError::Database)?;
        }

        // The receipt: each frame's status and gas as the loop recorded them, its logs as it left them.
        let used = self.active().lp.used().to_vec();
        let mut entries = Vec::with_capacity(n);
        let mut logs = Vec::new();
        for (u, l) in used.iter().zip(frame_logs) {
            entries.push(FrameEntry {
                status: match u.status {
                    Status::Failure => 0,
                    Status::Success => 1,
                    Status::Skipped => 2,
                },
                gas_used: u.gas_used,
                log_count: l.len(),
            });
            logs.extend(l);
        }
        let receipt = FrameReceipt { cumulative_gas_used: 0, payer: payer_addr, frames: entries, logs: logs.clone() };

        let ctx = &mut self.inner.ctx;
        ctx.chain.active = None;
        let _ = ctx.journaled_state.take_logs();
        ctx.journaled_state.commit_tx();
        ctx.local.clear();
        self.inner.frame_stack.clear();
        let state = self.inner.ctx.journaled_state.finalize();
        let gas_used = ostia_frames::block_gas_used(&settlement);
        let result = ExecutionResult::Success {
            reason: SuccessReason::Stop,
            gas: ResultGas::new_with_state_gas(gas_used, 0, 0, 0),
            logs,
            output: Output::Call(Bytes::new()),
        };
        Ok(FrameOutcome { result: ResultAndState::new(result, state), receipt, gas_used })
    }

    /// After an unroll: the logs of the frames from `first_frame` to the failed one (the last of `frame_logs`) go, as the core crate's
    /// `unroll_receipts` decides for the receipt's frames: the frame's log list becomes the empty one.
    fn unroll_logs(&self, frame_logs: &mut [Vec<Log>], first_frame: usize) {
        let lists: Vec<Vec<u8>> = frame_logs
            .iter()
            .map(|logs| {
                let mut out = Vec::new();
                alloy_rlp::encode_list::<Log, Log>(logs, &mut out);
                out
            })
            .collect();
        let used = self.active().lp.used();
        let mut receipts: Vec<CoreReceipt<'_>> = lists
            .iter()
            .zip(used)
            .map(|(l, u)| CoreReceipt { status: u.status, gas_used_execution: u.gas_used, gas_used_state: 0, logs_rlp: l })
            .collect();
        unroll_receipts(&mut receipts, first_frame);
        let emptied: Vec<bool> = receipts.iter().map(|r| r.logs_rlp == [0xc0]).collect();
        for (logs, empty) in frame_logs.iter_mut().zip(emptied) {
            if empty {
                logs.clear();
            }
        }
    }

    /// One frame, under its own journal checkpoint: committed if the frame held, taken back if not.
    fn run_frame(&mut self, tx: &FrameTx<'_>, i: usize, rules: &Rules, sender: Address) -> Result<FrameRun, EVMError<DB::Error>> {
        let f = tx.frames()[i];
        {
            let ctx = &mut self.inner.ctx;
            // Transient storage does not cross frames (AR5); the approval context, which lives in `ENTRY_POINT`'s, does.
            let ep = entry_point();
            ctx.journaled_state.inner.transient_storage.retain(|(a, _), _| *a == ep);
            // `ORIGIN` is the frame's caller at every depth (AR4).
            ctx.tx.caller = if f.mode == Mode::Sender { sender } else { ep };
        }
        let cp = self.inner.ctx.journaled_state.checkpoint();
        let logs_before = self.inner.ctx.journaled_state.logs().len();
        let (ok, gas_used, refund) = self.dispatch(tx, i, rules)?;
        let journal = &mut self.inner.ctx.journaled_state;
        let logs = if ok { journal.logs()[logs_before..].to_vec() } else { Vec::new() };
        // A proof frame changes nothing and warms nothing for a later frame: its own access sets go when it exits (AR2), so its
        // checkpoint is always taken back.
        if ok && tx.frames()[i].mode != Mode::Proof {
            journal.checkpoint_commit();
        } else {
            journal.checkpoint_revert(cp);
        }
        Ok(FrameRun { ok, gas_used, refund, logs })
    }

    /// The frame's execution: whether it held, the execution gas it used, and the refund it earned.
    fn dispatch(&mut self, tx: &FrameTx<'_>, i: usize, rules: &Rules) -> Result<(bool, u64, i64), EVMError<DB::Error>> {
        let f = tx.frames()[i];
        let target = Address::from(tx.resolved_target(i));
        let limit = f.exec_limit;
        let sig = self.active().sig_hash;

        if f.mode == Mode::Proof {
            let ok = match eval_proof_frame(rules, tx, i, &sig, keccak_parts) {
                ProofEval::Holds => true,
                ProofEval::Fails => false,
                ProofEval::ContractVerifier => self.contract_verifier(tx, i, target, limit, &sig)?,
            };
            // A proof frame is charged its whole limit, whatever its verifier used.
            return Ok((ok, limit, 0));
        }
        // The entry access charge of the resolved target, from the frame's own limit, before the balance check and the dispatch (AR11).
        // A cold account that the limit cannot pay for is not read (a branch of the witness that a frame which cannot use it would cost the proof).
        let Some(cold) = self.access(target, limit < COLD_ACCOUNT_ACCESS)? else {
            return Ok((false, limit, 0));
        };
        let entry = if cold { COLD_ACCOUNT_ACCESS } else { WARM_ACCESS };
        let Some(mut left) = limit.checked_sub(entry) else {
            return Ok((false, limit, 0));
        };
        let info = self.inner.ctx.journaled_state.load_account_with_code(target).map_err(EVMError::Database)?.data.info.clone();
        let is_precompile = self.inner.precompiles.map.get(&target).is_some();
        let has_code = !info.is_empty_code_hash();
        let value = from_core(f.value);
        let caller = self.inner.ctx.tx.caller;

        if !value.is_zero() {
            // The balance check: a frame that cannot pay its value reverts, consuming what it has been charged (AR17).
            let balance = self.inner.ctx.journaled_state.load_account(caller).map_err(EVMError::Database)?.data.info.balance;
            if balance < value {
                return Ok((false, limit - left, 0));
            }
            // A value for a dead account is charged as a new account (P2, AR9 i), before the code runs.
            let dead = is_dead(info.nonce, &to_core(info.balance), has_code);
            let charge = value_charge(&f.value, dead);
            let Some(l) = left.checked_sub(charge) else {
                return Ok((false, limit, 0));
            };
            left = l;
        }

        // A protocol verifier is claim-only: any other frame that targets one halts (AR1), after the entry charge and the value's steps (the
        // EIP's order, as the node's).
        if protocol_verifier(rules, &target.0 .0).is_some() {
            return Ok((false, limit, 0));
        }

        // An account with no code, not a precompile: the default code (AR22).
        if !has_code && !is_precompile {
            return self.default_code_frame(tx, i, target, caller, value, limit, left);
        }

        // Delegated code (EIP-7702): the delegate's access is a second charge, taken here and not by the top-level call (AR18). A
        // delegation to a protocol verifier resolves to empty code (AR1); a delegate with no code is empty code.
        let mut known = (info.code_hash(), info.code.clone().unwrap_or_default());
        if let Some(delegate) = known.1.eip7702_address() {
            let Some(delegate_cold) = self.access(delegate, left < WARM_ACCESS + COLD_ADDITIONAL)? else {
                return Ok((false, limit, 0));
            };
            let charge = WARM_ACCESS + if delegate_cold { COLD_ADDITIONAL } else { 0 };
            let Some(l) = left.checked_sub(charge) else {
                return Ok((false, limit, 0));
            };
            left = l;
            let d = self.inner.ctx.journaled_state.load_account_with_code(delegate).map_err(EVMError::Database)?.data.info.clone();
            known = if protocol_verifier(rules, &delegate.0 .0).is_some() {
                (KECCAK256_EMPTY, Default::default())
            } else {
                (d.code_hash(), d.code.unwrap_or_default())
            };
        }

        let inputs = CallInputs {
            input: CallInput::Bytes(Bytes::copy_from_slice(f.data)),
            return_memory_offset: 0..0,
            gas_limit: left,
            reservoir: 0,
            bytecode_address: target,
            known_bytecode: known,
            target_address: target,
            caller,
            value: CallValue::Transfer(value),
            scheme: CallScheme::Call,
            // A VERIFY frame runs as a STATICCALL; only APPROVE changes state there.
            is_static: f.mode == Mode::Verify,
        };
        let (result, gas) = self.call(inputs)?;
        let ok = result.is_ok();
        let used = if result.is_ok_or_revert() { limit - gas.remaining() } else { limit };
        Ok((ok, used, if ok { gas.refunded() } else { 0 }))
    }

    /// The default code of an account with no code (E, "Default code"): decided by the core crate.
    #[allow(clippy::too_many_arguments)]
    fn default_code_frame(
        &mut self,
        tx: &FrameTx<'_>,
        i: usize,
        target: Address,
        caller: Address,
        value: U256,
        limit: u64,
        left: u64,
    ) -> Result<(bool, u64, i64), EVMError<DB::Error>> {
        let f = tx.frames()[i];
        let decision = {
            let a = self.active();
            default_code(f.mode, f.flags, f.data.len(), &a.claims, &target.0 .0, &a.sig_hash)
        };
        match decision {
            DefaultCode::Revert => Ok((false, limit - left, 0)),
            DefaultCode::Return => {
                // As a call of empty code: the value moves, and nothing runs.
                if !value.is_zero() {
                    let journal = &mut self.inner.ctx.journaled_state;
                    if journal.transfer_loaded(caller, target, value).is_some() {
                        return Ok((false, limit - left, 0));
                    }
                }
                Ok((true, limit - left, 0))
            }
            DefaultCode::Approve(scope) => {
                let (resolved, sender, max_cost) = {
                    let a = self.active();
                    (tx.resolved_target(i), a.sender, a.max_cost)
                };
                let journal = &mut self.inner.ctx.journaled_state;
                let approval = read_approval(journal);
                let (payer_balance, sender_dead) = approve_facts(journal, Address::from(resolved), sender).map_err(EVMError::Database)?;
                let outcome = ostia_frames::approve(
                    &approval,
                    &ApproveInput {
                        scope: ostia_frames::U256::from_u64(scope as u64),
                        address: resolved,
                        frame_flags: f.flags,
                        resolved_target: resolved,
                        sender: sender.0 .0,
                        payer_balance: to_core(payer_balance),
                        sender_dead,
                        max_cost: to_core(max_cost),
                    },
                );
                match outcome {
                    ApproveOutcome::Revert => Ok((false, limit - left, 0)),
                    ApproveOutcome::Grant { next, extra_gas, increment_sender_nonce, collect_max_cost } => {
                        // The charge before any effect: a frame that cannot pay it halts with none applied.
                        let Some(l) = left.checked_sub(extra_gas) else {
                            return Ok((false, limit, 0));
                        };
                        apply_grant(journal, &next, Address::from(resolved), sender, max_cost, increment_sender_nonce, collect_max_cost)
                            .map_err(EVMError::Database)?;
                        Ok((true, limit - l, 0))
                    }
                }
            }
        }
    }

    /// A contract verifier in a proof frame (AR15, AR3): called in the pure context on `key || msg || proof`; the claim holds
    /// if and only if the call succeeds. Its entry access is always cold (AR2); the frame warms nothing for a later one.
    fn contract_verifier(&mut self, tx: &FrameTx<'_>, i: usize, target: Address, limit: u64, sig: &[u8; 32]) -> Result<bool, EVMError<DB::Error>> {
        let Some(left) = limit.checked_sub(COLD_ACCOUNT_ACCESS) else {
            return Ok(false);
        };
        // An active precompile is not a verifier: it does not take `key || msg || proof`.
        if self.inner.precompiles.map.get(&target).is_some() {
            return Ok(false);
        }
        let info = self.inner.ctx.journaled_state.load_account_with_code(target).map_err(EVMError::Database)?.data.info.clone();
        let code = info.code.clone().unwrap_or_default();
        // No code is not a verifier, and a delegation indicator can change.
        if code.is_empty() || code.eip7702_address().is_some() {
            return Ok(false);
        }
        let (key, msg, proof) = resolve_claim(&tx.frames()[i], sig);
        let mut input = Vec::with_capacity(64 + proof.len());
        input.extend_from_slice(&key);
        input.extend_from_slice(&msg);
        input.extend_from_slice(proof);
        let inputs = CallInputs {
            input: CallInput::Bytes(input.into()),
            return_memory_offset: 0..0,
            gas_limit: left,
            reservoir: 0,
            bytecode_address: target,
            known_bytecode: (info.code_hash(), code),
            target_address: target,
            caller: entry_point(),
            value: CallValue::Transfer(U256::ZERO),
            scheme: CallScheme::Call,
            is_static: true,
        };
        // The pure context is its own instruction table: the allow-list of the core crate, and nothing else, runs in it. It is in force for this call and no other.
        let pure = pure_instructions::<DB>(self.inner.ctx.cfg.spec);
        let normal = core::mem::replace(&mut self.inner.instruction, pure);
        let r = self.call(inputs);
        self.inner.instruction = normal;
        Ok(r?.0.is_ok())
    }

    /// Loads an account's info, warming it, and says whether the access was cold; nothing is read when the access is cold and `skip_cold` (the frame cannot pay it): `None`.
    fn access(&mut self, address: Address, skip_cold: bool) -> Result<Option<bool>, EVMError<DB::Error>> {
        match self.inner.ctx.journaled_state.load_account_info_skip_cold_load(address, false, skip_cold) {
            Ok(load) => Ok(Some(load.is_cold)),
            Err(JournalLoadError::ColdLoadSkipped) => Ok(None),
            Err(JournalLoadError::DBError(e)) => Err(EVMError::Database(e)),
        }
    }

    /// One call, through revm's own frame loop, at depth 0. Every frame, a proof frame to a contract verifier included, starts with empty memory, as the
    /// node's: revm clears the shared buffer once for a transaction, so the buffer is emptied here (no interpreter is live) and a frame does not see what the one before it left.
    fn call(&mut self, inputs: CallInputs) -> Result<(revm::interpreter::InstructionResult, revm::interpreter::Gas), EVMError<DB::Error>> {
        let ctx = &mut self.inner.ctx;
        ctx.local.shared_memory_buffer().borrow_mut().clear();
        let mut memory = SharedMemory::new_with_buffer(ctx.local.shared_memory_buffer().clone());
        memory.set_memory_limit(ctx.cfg().memory_limit());
        let init = FrameInit { depth: 0, memory, frame_input: FrameInput::Call(Box::new(inputs)) };
        let mut handler = MainnetHandler::<_, EVMError<DB::Error, InvalidTransaction>, EthFrame>::default();
        let result = handler.run_exec_loop(&mut self.inner, init)?;
        // A database error that an instruction met is held in the context.
        if let Err(e) = core::mem::replace(&mut self.inner.ctx.error, Ok(())) {
            return Err(e.into());
        }
        match result {
            FrameResult::Call(o) => Ok((o.result.result, o.result.gas)),
            FrameResult::Create(_) => unreachable!("a frame is a call"),
        }
    }
}
