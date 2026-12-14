//! The guest's EVM: revm 38 with the frame transaction's context in its `chain`, the stock instruction table until frame
//! transactions are in force, and the precompile provider of `precompiles.rs`.
//!
//! canton-zk-evm change (new file). Types 0 to 4 run through revm's own handler, unchanged; a frame transaction runs
//! through `transact_frame_tx` (`run.rs`).

use alloy_evm::{precompiles::PrecompilesMap, Database, Evm, EvmEnv};
use alloy_primitives::{Address, Bytes};
use ostia_frames::{Rules, FRAME_TX_TYPE};
use revm::{
    context::{BlockEnv, CfgEnv, Evm as RevmEvm, FrameStack, TxEnv},
    context_interface::result::{EVMError, HaltReason, ResultAndState},
    handler::{instructions::EthInstructions, EthFrame},
    interpreter::interpreter::EthInterpreter,
    primitives::hardfork::SpecId,
    Context, ExecuteEvm, InspectEvm, Inspector, SystemCallEvm,
};

use super::{
    chain::FrameChain,
    ops::{instructions, OstiaCtx},
    precompiles::OstiaPrecompiles,
};

/// The revm EVM type of the guest.
pub type Inner<DB, I> = RevmEvm<OstiaCtx<DB>, I, EthInstructions<EthInterpreter, OstiaCtx<DB>>, OstiaPrecompiles, EthFrame<EthInterpreter>>;

/// The guest's EVM.
#[expect(missing_debug_implementations)]
pub struct OstiaEvm<DB: Database, I> {
    pub(super) inner: Inner<DB, I>,
    inspect: bool,
    /// The rule set in force at this block's time, if frame transactions are.
    pub(super) frames: Option<Rules>,
}

impl<DB: Database, I> OstiaEvm<DB, I> {
    /// A new EVM for a block: `precompiles` is the stock set with the ML-DSA ones the chain's settings give this block's
    /// time; `frames` is the rule set in force at the block's time, if one is.
    pub fn new(db: DB, env: EvmEnv, inspector: I, inspect: bool, precompiles: PrecompilesMap, frames: Option<Rules>) -> Self {
        let spec = env.cfg_env.spec;
        let mut ctx = Context::<BlockEnv, TxEnv, CfgEnv, DB, revm::context::Journal<DB>, FrameChain>::new(db, spec)
            .with_block(env.block_env)
            .with_cfg(env.cfg_env);
        ctx.chain.rules = frames;
        let inner = RevmEvm {
            ctx,
            inspector,
            instruction: instructions::<DB>(spec, frames.is_some()),
            precompiles: OstiaPrecompiles::new(precompiles, frames),
            frame_stack: FrameStack::new_prealloc(8),
        };
        Self { inner, inspect, frames }
    }

    /// The EVM context.
    pub fn ctx(&self) -> &OstiaCtx<DB> {
        &self.inner.ctx
    }

    /// The EVM context, mutable.
    pub fn ctx_mut(&mut self) -> &mut OstiaCtx<DB> {
        &mut self.inner.ctx
    }

    /// The rule set in force, if any.
    pub fn frame_rules(&self) -> Option<&Rules> {
        self.frames.as_ref()
    }
}

impl<DB, I> Evm for OstiaEvm<DB, I>
where
    DB: Database,
    I: Inspector<OstiaCtx<DB>>,
{
    type DB = DB;
    type Tx = TxEnv;
    type Error = EVMError<DB::Error>;
    type HaltReason = HaltReason;
    type Spec = SpecId;
    type BlockEnv = BlockEnv;
    type Precompiles = PrecompilesMap;
    type Inspector = I;

    fn block(&self) -> &BlockEnv {
        &self.inner.ctx.block
    }

    fn cfg_env(&self) -> &CfgEnv<SpecId> {
        &self.inner.ctx.cfg
    }

    fn chain_id(&self) -> u64 {
        self.inner.ctx.cfg.chain_id
    }

    fn transact_raw(&mut self, tx: TxEnv) -> Result<ResultAndState<HaltReason>, Self::Error> {
        if tx.tx_type == FRAME_TX_TYPE {
            // A frame transaction carries its frames, which a `TxEnv` cannot: it runs through `transact_frame_tx`.
            return Err(EVMError::Custom("a frame transaction runs through transact_frame_tx".to_string()));
        }
        if self.inspect {
            self.inner.inspect_tx(tx)
        } else {
            self.inner.transact(tx)
        }
    }

    fn transact_system_call(&mut self, caller: Address, contract: Address, data: Bytes) -> Result<ResultAndState<HaltReason>, Self::Error> {
        self.inner.system_call_with_caller(caller, contract, data)
    }

    fn finish(self) -> (DB, EvmEnv) {
        let Context { block: block_env, cfg: cfg_env, journaled_state, .. } = self.inner.ctx;
        (journaled_state.database, EvmEnv { block_env, cfg_env })
    }

    fn set_inspector_enabled(&mut self, enabled: bool) {
        self.inspect = enabled;
    }

    fn components(&self) -> (&DB, &I, &PrecompilesMap) {
        (&self.inner.ctx.journaled_state.database, &self.inner.inspector, &self.inner.precompiles.map)
    }

    fn components_mut(&mut self) -> (&mut DB, &mut I, &mut PrecompilesMap) {
        (&mut self.inner.ctx.journaled_state.database, &mut self.inner.inspector, &mut self.inner.precompiles.map)
    }
}
