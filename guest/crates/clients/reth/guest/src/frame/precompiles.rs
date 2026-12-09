//! The guest's precompile provider: the stock set, plus the two protocol verifiers' addresses as what they are, claim-only.
//!
//! canton-zk-evm change (new file). `0x7713` and `0x7714` are not precompiles: not in the warm set (an ordinary access
//! charge applies to them outside a proof frame), and any call to one halts in the called context, consuming the gas it
//! was given. A proof frame that targets one never reaches the provider: the core crate evaluates the claim itself.
//! Before the first rule set's time the provider holds no verifier: the addresses are ordinary accounts.

use alloy_evm::precompiles::PrecompilesMap;
use alloy_primitives::{Address, Bytes};
use ostia_frames::{MLDSA65_VERIFIER, MLDSA87_VERIFIER};
use revm::{
    context::{Cfg, ContextTr as _},
    context_interface::Database,
    handler::PrecompileProvider,
    interpreter::{CallInputs, Gas, InstructionResult, InterpreterResult},
};

use super::ops::OstiaCtx;

/// The provider.
#[derive(Debug, Clone)]
pub struct OstiaPrecompiles {
    /// The stock precompiles and the ML-DSA ones (`0x12` to `0x14`, by the chain's settings).
    pub map: PrecompilesMap,
    /// The verifier addresses, from the first rule set's time.
    pub verifiers: Option<[Address; 2]>,
}

impl OstiaPrecompiles {
    /// With the verifiers in force or not.
    pub fn new(map: PrecompilesMap, verifiers_in_force: bool) -> Self {
        let verifiers = verifiers_in_force.then(|| [Address::from(MLDSA65_VERIFIER), Address::from(MLDSA87_VERIFIER)]);
        Self { map, verifiers }
    }

    /// True for `0x7713` and `0x7714` while they are in force.
    pub fn is_verifier(&self, a: &Address) -> bool {
        self.verifiers.is_some_and(|v| v.contains(a))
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
