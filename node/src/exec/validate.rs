// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The simulation of a frame transaction's validation prefix, for the pool (EIP-8141, "Validation Trace Rules" and "Banned Opcodes").
//!
//! The prefix runs through the node's own frame loop on a state the caller gives (the latest state, read only), with an inspector that watches every instruction and
//! stops the run at the first trace rule that is broken: that call, and every call and create after it, fails with its gas spent. The loop stops as soon as a payer is set and
//! the frame that set it has succeeded (the EIP's rule 7), so the frames of the execution body never run, and a frame of the prefix that fails refuses the transaction. What
//! the simulation changes is in the EVM's own journal and is dropped with it.

use alloy_consensus::transaction::Recovered;
use alloy_primitives::{Address, U256};
use evm2::{
    interpreter::{GasTracker, InstrStop, Interpreter, Message, MessageResult},
    registry::HandlerError,
    utils::WordExt,
    Evm, Inspector, InspectorConfig, OpcodeSet,
};
use ostia_frames::EXPIRY_VERIFIER;

use super::{frames::RuleError, OstiaEnvelope, OstiaTypes};
use crate::frame_tx::FrameTransaction;

const GASPRICE: u8 = 0x3a;
const BLOCKHASH: u8 = 0x40;
const COINBASE: u8 = 0x41;
const TIMESTAMP: u8 = 0x42;
const NUMBER: u8 = 0x43;
const PREVRANDAO: u8 = 0x44;
const GASLIMIT: u8 = 0x45;
const BASEFEE: u8 = 0x48;
const BLOBBASEFEE: u8 = 0x4a;
const SLOTNUM: u8 = 0x4b;
const BALANCE: u8 = 0x31;
const SELFBALANCE: u8 = 0x47;
const EXTCODESIZE: u8 = 0x3b;
const EXTCODECOPY: u8 = 0x3c;
const EXTCODEHASH: u8 = 0x3f;
const SLOAD: u8 = 0x54;
const SSTORE: u8 = 0x55;
const GAS: u8 = 0x5a;
const CREATE: u8 = 0xf0;
const CALL: u8 = 0xf1;
const CALLCODE: u8 = 0xf2;
const DELEGATECALL: u8 = 0xf4;
const CREATE2: u8 = 0xf5;
const SETDELEGATE: u8 = 0xf6;
const STATICCALL: u8 = 0xfa;
const INVALID: u8 = 0xfe;
const SELFDESTRUCT: u8 = 0xff;

/// The trace rule that a validation prefix broke.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum TraceViolation {
    #[error("banned opcode 0x{0:02x} in the validation prefix")]
    BannedOpcode(u8),
    #[error("state write (opcode 0x{0:02x}) outside the deploy frame's allowances")]
    WriteOutsideDeploy(u8),
    #[error("storage read outside the sender (the storage of {0})")]
    StorageOutsideSender(Address),
    #[error("call or code read of {0}, which is neither an existing contract nor a precompile, or uses a delegation")]
    CallTarget(Address),
    #[error("a contract is created at {0}, which is not the sender")]
    CreateElsewhere(Address),
}

/// A rule of the validation that the frame loop itself enforces during a simulation.
#[derive(Debug, thiserror::Error)]
pub enum ValidationRule {
    #[error("the deploy frame installed no code at the sender")]
    DeployInstallsNoCode,
    #[error("frame {0} of the validation prefix failed")]
    PrefixFrameFailed(usize),
    #[error("a payer is set at frame {0} of the validation prefix, before its last frame")]
    PayerBeforeLastFrame(usize),
    #[error("the last frame of the validation prefix did not set the payer with the sender approved")]
    PrefixDoesNotApprove,
}

/// Where the frames of the prefix are: the inspector needs the deploy frame (the one frame that may write) and the expiry frame (where `TIMESTAMP` is allowed).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PrefixPlan {
    pub sender: Address,
    pub payer: Address,
    pub deploy: Option<usize>,
    pub expiry: Option<usize>,
    /// The number of frames in the prefix: the simulation ends after the frame at `len - 1`, which must approve the payer.
    pub len: usize,
    /// The proof frames' claims were checked before the simulation: it does not run the verifiers again.
    pub claims_verified: bool,
}

/// What an accepted simulation read that a later head can change: the slots of the sender's storage.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct PrefixReport {
    pub storage_reads: Vec<U256>,
}

/// Why a simulation did not accept the prefix.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SimError {
    /// A trace rule was broken.
    Trace(TraceViolation),
    /// The prefix does not approve: the text is the rule of the frame loop that refused it.
    Prefix(String),
    /// The simulation could not run (the state could not be read).
    Internal(String),
}

/// The inspector that enforces the trace rules: at the first rule that is broken it stops the run (the instruction that broke it halts its frame, and every call and create
/// after it fails with its gas spent), so a transaction that breaks a rule costs no more than the work up to it.
pub struct TraceRules {
    plan: PrefixPlan,
    pub violation: Option<TraceViolation>,
    /// A failure to read the state: not a rule of the transaction, so it is no refusal of it.
    pub fault: Option<String>,
    /// The slots of the sender's storage that the prefix read.
    pub storage_reads: Vec<U256>,
}

/// The result of a call or create that the inspector stops: it failed and spent all its gas.
fn halted(message: &Message<OstiaTypes>) -> MessageResult<OstiaTypes> {
    let mut result = MessageResult::<OstiaTypes>::default();
    result.stop = InstrStop::OutOfGas;
    result.gas = GasTracker::new_spent_with_reservoir(message.gas_limit, message.reservoir);
    result
}

impl TraceRules {
    pub const fn new(plan: PrefixPlan) -> Self {
        Self { plan, violation: None, fault: None, storage_reads: Vec::new() }
    }

    fn violate(&mut self, violation: TraceViolation) {
        self.violation.get_or_insert(violation);
    }

    fn fail(&mut self, fault: String) {
        self.fault.get_or_insert(fault);
    }

    /// Whether a rule was broken or the state could not be read: the run is over.
    fn stopped(&self) -> bool {
        self.violation.is_some() || self.fault.is_some()
    }

    /// Whether a call or a code read may name `target`: the sender (default-code behaviour included), an active precompile, or an existing contract that does not delegate.
    /// An error is a failure to read the state.
    fn target_ok(&self, interp: &mut Interpreter<'_, '_, OstiaTypes>, target: Address) -> Result<bool, String> {
        if target == self.plan.sender {
            return Ok(true);
        }
        let host = interp.host();
        if host.precompiles().contains(&target) {
            return Ok(true);
        }
        let mut account = host.state_mut().account(&target).map_err(|e| format!("{e:?}"))?;
        let code = account.load_code().map_err(|e| format!("{e:?}"))?;
        Ok(!code.is_empty() && code.eip7702_address().is_none())
    }

    fn check_target(&mut self, interp: &mut Interpreter<'_, '_, OstiaTypes>, target: Address) {
        match self.target_ok(interp, target) {
            Ok(true) => {}
            Ok(false) => self.violate(TraceViolation::CallTarget(target)),
            Err(fault) => self.fail(fault),
        }
    }

    /// The frame that is running stops here, with its gas spent.
    fn halt(interp: &mut Interpreter<'_, '_, OstiaTypes>) {
        interp.gas_mut().set_remaining(0);
        interp.set_stop(InstrStop::OutOfGas);
    }
}

impl Inspector<OstiaTypes> for TraceRules {
    fn inspector_config(&self) -> InspectorConfig {
        if self.stopped() {
            // Every instruction of every frame that is left is halted.
            return InspectorConfig::new();
        }
        let opcodes = [
            GASPRICE, BLOCKHASH, COINBASE, TIMESTAMP, NUMBER, PREVRANDAO, GASLIMIT, BASEFEE, BLOBBASEFEE, SLOTNUM, BALANCE, SELFBALANCE, EXTCODESIZE, EXTCODECOPY, EXTCODEHASH, SLOAD, SSTORE, GAS,
            CREATE, CALL, CALLCODE, DELEGATECALL, CREATE2, SETDELEGATE, STATICCALL, INVALID, SELFDESTRUCT,
        ];
        InspectorConfig::without_steps().with_steps(opcodes.into_iter().collect::<OpcodeSet>())
    }

    fn step(&mut self, interp: &mut Interpreter<'_, '_, OstiaTypes>) {
        if self.stopped() {
            Self::halt(interp);
            return;
        }
        let opcode = interp.opcode();
        let frame = interp.host().ext().active.as_ref().map(|a| a.cur);
        let in_deploy = frame.is_some() && frame == self.plan.deploy;
        let destination = interp.message().destination;
        match opcode {
            GASPRICE | BLOCKHASH | COINBASE | NUMBER | PREVRANDAO | GASLIMIT | BASEFEE | BLOBBASEFEE | SLOTNUM | BALANCE | SELFBALANCE | INVALID | SELFDESTRUCT => {
                self.violate(TraceViolation::BannedOpcode(opcode))
            }
            TIMESTAMP => {
                // Allowed in the expiry verifier frame, which runs the code at EXPIRY_VERIFIER.
                let expiry = frame.is_some() && frame == self.plan.expiry && interp.message().code_address == Address::from(EXPIRY_VERIFIER);
                if !expiry {
                    self.violate(TraceViolation::BannedOpcode(opcode));
                }
            }
            GAS => {
                // Only as the way to pass gas to a call: the next instruction is a call.
                let next = interp.original_bytecode_slice().get(interp.pc() + 1).copied();
                if !matches!(next, Some(CALL | CALLCODE | DELEGATECALL | STATICCALL)) {
                    self.violate(TraceViolation::BannedOpcode(opcode));
                }
            }
            CREATE | CREATE2 | SETDELEGATE => {
                if !in_deploy {
                    self.violate(TraceViolation::BannedOpcode(opcode));
                }
            }
            SSTORE => {
                if !(in_deploy && destination == self.plan.sender) {
                    self.violate(TraceViolation::WriteOutsideDeploy(opcode));
                }
            }
            SLOAD => {
                if destination != self.plan.sender {
                    self.violate(TraceViolation::StorageOutsideSender(destination));
                } else if let Some(slot) = interp.stack().peek(0) {
                    if !self.storage_reads.contains(&slot) {
                        self.storage_reads.push(slot);
                    }
                }
            }
            EXTCODESIZE | EXTCODECOPY | EXTCODEHASH => {
                if let Some(word) = interp.stack().peek(0) {
                    self.check_target(interp, word.to_address());
                }
            }
            CALL | CALLCODE => {
                if let (Some(word), Some(value)) = (interp.stack().peek(1), interp.stack().peek(2)) {
                    if !value.is_zero() {
                        self.violate(TraceViolation::WriteOutsideDeploy(opcode));
                    } else {
                        self.check_target(interp, word.to_address());
                    }
                }
            }
            DELEGATECALL | STATICCALL => {
                if let Some(word) = interp.stack().peek(1) {
                    self.check_target(interp, word.to_address());
                }
            }
            _ => {}
        }
        if self.stopped() {
            Self::halt(interp);
        }
    }

    fn call(&mut self, _interp: &mut Interpreter<'_, '_, OstiaTypes>, message: &mut Message<OstiaTypes>) -> Option<MessageResult<OstiaTypes>> {
        self.stopped().then(|| halted(message))
    }

    fn create(&mut self, _interp: &mut Interpreter<'_, '_, OstiaTypes>, message: &mut Message<OstiaTypes>) -> Option<MessageResult<OstiaTypes>> {
        // `destination` is the address the contract is created at.
        if message.destination != self.plan.sender {
            self.violate(TraceViolation::CreateElsewhere(message.destination));
        }
        self.stopped().then(|| halted(message))
    }
}

/// Runs the validation prefix of `tx` on `evm` (which holds the state it is validated against, and is dropped after: nothing of what it runs is kept) and enforces the trace
/// rules. The prefix must approve a payer, which is `plan.payer`.
pub fn simulate_prefix(evm: &mut Evm<'_, OstiaTypes>, tx: &FrameTransaction, plan: PrefixPlan) -> Result<PrefixReport, SimError> {
    evm.ext_mut().begin_validation(plan.deploy.is_some(), plan.len, plan.claims_verified);
    let mut rules = TraceRules::new(plan);
    let recovered = Recovered::new_unchecked(OstiaEnvelope::Frame(tx.clone()), plan.sender);
    let payer = {
        let outcome = evm.transact_with_inspector(&recovered, &mut rules);
        match outcome {
            Ok(executed) => {
                let payer = executed.result().ext.payer;
                let _ = executed.discard();
                Ok(payer)
            }
            Err(e) => Err(e),
        }
    };
    evm.ext_mut().end_validation();
    // A failure of the node's own state or code outranks everything else: it says nothing of the transaction.
    if let Some(fault) = rules.fault {
        return Err(SimError::Internal(fault));
    }
    let payer = match payer {
        Err(HandlerError::External(e)) if e.downcast_ref::<RuleError>().is_none() && e.downcast_ref::<ValidationRule>().is_none() => return Err(SimError::Internal(e.to_string())),
        Err(other @ (HandlerError::Database(_) | HandlerError::Fatal(_))) => return Err(SimError::Internal(other.to_string())),
        other => other,
    };
    if let Some(violation) = rules.violation {
        return Err(SimError::Trace(violation));
    }
    match payer {
        Ok(payer) if payer == plan.payer => Ok(PrefixReport { storage_reads: rules.storage_reads }),
        Ok(payer) => Err(SimError::Prefix(format!("the prefix approved {payer} as the payer, not {}", plan.payer))),
        Err(HandlerError::External(e)) => {
            if let Some(rule) = e.downcast_ref::<RuleError>() {
                Err(SimError::Prefix(format!("{:?}", rule.0)))
            } else if let Some(rule) = e.downcast_ref::<ValidationRule>() {
                Err(SimError::Prefix(rule.to_string()))
            } else {
                Err(SimError::Internal(e.to_string()))
            }
        }
        Err(other) => Err(SimError::Prefix(other.to_string())),
    }
}
