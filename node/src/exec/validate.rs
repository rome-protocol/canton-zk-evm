// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The simulation of a frame transaction's validation prefix, for the pool (EIP-8141, "Validation Trace Rules" and "Banned Opcodes").
//!
//! The prefix runs through the node's own frame loop on a state the caller gives (the latest state, read only), with an inspector that watches every instruction and
//! records the first trace rule that is broken. The loop stops as soon as a payer is set and the frame that set it has succeeded (the EIP's rule 7), so the frames of the
//! execution body never run. What the simulation changes is in the EVM's own journal and is dropped with it.

use alloy_consensus::transaction::Recovered;
use alloy_primitives::Address;
use evm2::{
    interpreter::{Interpreter, Message, MessageResult},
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
}

/// Where the frames of the prefix are: the inspector needs the deploy frame (the one frame that may write) and the expiry frame (where `TIMESTAMP` is allowed).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PrefixPlan {
    pub sender: Address,
    pub payer: Address,
    pub deploy: Option<usize>,
    pub expiry: Option<usize>,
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

/// The inspector that enforces the trace rules: it records the first violation and lets the run go on (a prefix that broke a rule is refused whatever it does next).
pub struct TraceRules {
    plan: PrefixPlan,
    pub violation: Option<TraceViolation>,
}

impl TraceRules {
    pub const fn new(plan: PrefixPlan) -> Self {
        Self { plan, violation: None }
    }

    fn violate(&mut self, violation: TraceViolation) {
        self.violation.get_or_insert(violation);
    }

    /// Whether a call or a code read may name `target`: the sender (default-code behaviour included), an active precompile, or an existing contract that does not delegate.
    fn target_ok(&self, interp: &mut Interpreter<'_, '_, OstiaTypes>, target: Address) -> bool {
        if target == self.plan.sender {
            return true;
        }
        let host = interp.host();
        if host.precompiles().contains(&target) {
            return true;
        }
        let Ok(mut account) = host.state_mut().account(&target) else { return false };
        match account.load_code() {
            Ok(code) => !code.is_empty() && code.eip7702_address().is_none(),
            Err(_) => false,
        }
    }
}

impl Inspector<OstiaTypes> for TraceRules {
    fn inspector_config(&self) -> InspectorConfig {
        let opcodes = [
            GASPRICE, BLOCKHASH, COINBASE, TIMESTAMP, NUMBER, PREVRANDAO, GASLIMIT, BASEFEE, BLOBBASEFEE, SLOTNUM, BALANCE, SELFBALANCE, EXTCODESIZE, EXTCODECOPY, EXTCODEHASH, SLOAD, SSTORE, GAS,
            CREATE, CALL, CALLCODE, DELEGATECALL, CREATE2, SETDELEGATE, STATICCALL, INVALID, SELFDESTRUCT,
        ];
        InspectorConfig::without_steps().with_steps(opcodes.into_iter().collect::<OpcodeSet>())
    }

    fn step(&mut self, interp: &mut Interpreter<'_, '_, OstiaTypes>) {
        if self.violation.is_some() {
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
                }
            }
            EXTCODESIZE | EXTCODECOPY | EXTCODEHASH => {
                if let Some(word) = interp.stack().peek(0) {
                    let target = word.to_address();
                    if !self.target_ok(interp, target) {
                        self.violate(TraceViolation::CallTarget(target));
                    }
                }
            }
            CALL | CALLCODE => {
                if let (Some(word), Some(value)) = (interp.stack().peek(1), interp.stack().peek(2)) {
                    let target = word.to_address();
                    if !value.is_zero() {
                        self.violate(TraceViolation::WriteOutsideDeploy(opcode));
                    } else if !self.target_ok(interp, target) {
                        self.violate(TraceViolation::CallTarget(target));
                    }
                }
            }
            DELEGATECALL | STATICCALL => {
                if let Some(word) = interp.stack().peek(1) {
                    let target = word.to_address();
                    if !self.target_ok(interp, target) {
                        self.violate(TraceViolation::CallTarget(target));
                    }
                }
            }
            _ => {}
        }
    }

    fn create(&mut self, _interp: &mut Interpreter<'_, '_, OstiaTypes>, message: &mut Message<OstiaTypes>) -> Option<MessageResult<OstiaTypes>> {
        // `destination` is the address the contract is created at.
        if message.destination != self.plan.sender {
            self.violate(TraceViolation::CreateElsewhere(message.destination));
        }
        None
    }
}

/// Runs the validation prefix of `tx` on `evm` (which holds the state it is validated against, and is dropped after: nothing of what it runs is kept) and enforces the trace
/// rules. The prefix must approve a payer, which is `plan.payer`.
pub fn simulate_prefix(evm: &mut Evm<'_, OstiaTypes>, tx: &FrameTransaction, plan: PrefixPlan) -> Result<(), SimError> {
    evm.ext_mut().begin_validation(plan.deploy.is_some());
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
    if let Some(violation) = rules.violation {
        return Err(SimError::Trace(violation));
    }
    match payer {
        Ok(payer) if payer == plan.payer => Ok(()),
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
        Err(other @ (HandlerError::Database(_) | HandlerError::Fatal(_))) => Err(SimError::Internal(other.to_string())),
        Err(other) => Err(SimError::Prefix(other.to_string())),
    }
}
