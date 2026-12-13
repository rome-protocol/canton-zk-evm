//! The guest's precompile provider: the stock set, plus the two protocol verifiers' addresses as what they are, claim-only.
//!
//! canton-zk-evm change (new file). `0x7713` and `0x7714` are not precompiles: not in the warm set (an ordinary access
//! charge applies to them outside a proof frame), and any call to one halts in the called context, consuming the gas it
//! was given. A proof frame that targets one never reaches the provider: the core crate evaluates the claim itself.
//! Before the first rule set's time the provider holds no verifier: the addresses are ordinary accounts.

use alloy_evm::precompiles::PrecompilesMap;
use alloy_primitives::{Address, Bytes};
use ostia_frames::{protocol_verifier, Rules};
use alloy_evm::Database;
use revm::{
    context::Cfg,
    handler::PrecompileProvider,
    interpreter::{CallInputs, Gas, InstructionResult, InterpreterResult},
};

use super::ops::OstiaCtx;

/// The provider.
#[derive(Debug, Clone)]
pub struct OstiaPrecompiles {
    /// The stock precompiles and the ML-DSA ones (`0x12` to `0x14`, by the chain's settings).
    pub map: PrecompilesMap,
    /// The rules in force at the block, from the first rule set's time.
    pub rules: Option<Rules>,
}

impl OstiaPrecompiles {
    /// With the rules in force at the block, if any.
    pub fn new(map: PrecompilesMap, rules: Option<Rules>) -> Self {
        Self { map, rules }
    }

    /// True for an address that the rules in force hold as a protocol verifier.
    pub fn is_verifier(&self, a: &Address) -> bool {
        self.rules.as_ref().is_some_and(|rules| protocol_verifier(rules, &a.0 .0).is_some())
    }
}

impl<DB: Database> PrecompileProvider<OstiaCtx<DB>> for OstiaPrecompiles {
    type Output = InterpreterResult;

    fn set_spec(&mut self, _spec: <<OstiaCtx<DB> as revm::context_interface::ContextTr>::Cfg as Cfg>::Spec) -> bool {
        false
    }

    fn run(&mut self, context: &mut OstiaCtx<DB>, inputs: &CallInputs) -> Result<Option<InterpreterResult>, String> {
        if self.is_verifier(&inputs.bytecode_address) {
            return Ok(Some(InterpreterResult {
                result: InstructionResult::PrecompileOOG,
                gas: Gas::new_spent(inputs.gas_limit),
                output: Bytes::new(),
            }));
        }
        <PrecompilesMap as PrecompileProvider<OstiaCtx<DB>>>::run(&mut self.map, context, inputs)
    }

    fn warm_addresses(&self) -> Box<impl Iterator<Item = Address>> {
        Box::new(self.map.addresses().copied())
    }

    fn contains(&self, address: &Address) -> bool {
        self.map.get(address).is_some()
    }
}
