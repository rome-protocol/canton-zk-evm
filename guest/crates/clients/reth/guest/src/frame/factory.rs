//! The guest's EVM factory: the stock precompiles, the ML-DSA and SLH-DSA ones the chain's settings give a block's time, and,
//! from the first frame rule set's time, frame transactions.
//!
//! canton-zk-evm change (new file; the ML-DSA part is the factory that was in `mldsa.rs`). 0x12 and 0x13 are served from the
//! chain config's `ostiaMlDsa.time` and 0x14 from its `time87`: `ostia_mldsa::serves` decides. 0x15 to 0x17 are served from
//! `ostiaSlhDsa.time`: `ostia_slhdsa::serves` decides. A rule set of `ostiaFrames` is in force from its time:
//! `ostia_frames::rules_at` decides. With none of them in the config the EVM is the stock one.

use alloy_evm::{precompiles::PrecompilesMap, Database, EvmEnv, EvmFactory};
use ostia_frames::MlDsaSchedule;
use ostia_mldsa::{Settings, ADDR_MLDSA44, ADDR_MLDSA65, ADDR_MLDSA87};
use ostia_slhdsa::{ADDR_SLHDSA128S, ADDR_SLHDSA192S, ADDR_SLHDSA256S};
use revm::{
    context::{BlockEnv, TxEnv},
    context_interface::result::{EVMError, HaltReason},
    inspector::NoOpInspector,
    precompile::{PrecompileSpecId, Precompiles},
    primitives::hardfork::SpecId,
    Inspector,
};

use super::{evm::OstiaEvm, ops::OstiaCtx};
use crate::mldsa::{precompile, slhdsa_precompile};

/// The guest's EVM factory.
#[derive(Debug, Clone, Default)]
pub struct OstiaGuestFactory {
    settings: Option<MlDsaSchedule>,
    slhdsa: Option<ostia_slhdsa::Settings>,
    frames: Option<ostia_frames::Settings>,
}

impl OstiaGuestFactory {
    /// With the chain's ML-DSA settings, and no frame rule set.
    pub fn new(settings: Option<Settings>) -> Self {
        Self::from_schedule(settings.map(MlDsaSchedule::single), None)
    }

    /// With the chain's ML-DSA price schedule (`ostiaMlDsa` with its price list) and its SLH-DSA settings (`ostiaSlhDsa`), and no frame rule set. Each block is priced by the entry of its time.
    pub fn from_schedule(settings: Option<MlDsaSchedule>, slhdsa: Option<ostia_slhdsa::Settings>) -> Self {
        Self { settings, slhdsa, frames: None }
    }

    /// With the chain's `ostiaFrames`.
    pub fn with_frames(mut self, frames: Option<ostia_frames::Settings>) -> Self {
        self.frames = frames;
        self
    }

    fn build<DB: Database, I>(&self, db: DB, env: EvmEnv, inspector: I, inspect: bool) -> OstiaEvm<DB, I> {
        // A block time as u64; a time above u64 (not a real block) counts as the largest.
        let time = u64::try_from(env.block_env.timestamp).unwrap_or(u64::MAX);
        let mut precompiles = PrecompilesMap::from_static(Precompiles::new(PrecompileSpecId::from_spec_id(env.cfg_env.spec)));
        let settings = self.settings.map(|m| m.at(time));
        if let Some(s) = settings {
            let served = [ADDR_MLDSA44, ADDR_MLDSA65, ADDR_MLDSA87]
                .into_iter()
                .filter(|addr| ostia_mldsa::serves(*addr, Some(&s), time))
                .map(|addr| precompile(addr, s));
            precompiles.extend_precompiles(served);
        }
        if let Some(s) = self.slhdsa {
            let served = [ADDR_SLHDSA128S, ADDR_SLHDSA192S, ADDR_SLHDSA256S]
                .into_iter()
                .filter(|addr| ostia_slhdsa::serves(*addr, Some(&s), time))
                .map(|addr| slhdsa_precompile(addr, s));
            precompiles.extend_precompiles(served);
        }
        let frames = ostia_frames::rules_at(self.frames.as_ref(), settings.as_ref(), self.slhdsa.as_ref(), time);
        OstiaEvm::new(db, env, inspector, inspect, precompiles, frames)
    }
}

impl EvmFactory for OstiaGuestFactory {
    type Evm<DB: Database, I: Inspector<OstiaCtx<DB>>> = OstiaEvm<DB, I>;
    type Context<DB: Database> = OstiaCtx<DB>;
    type Tx = TxEnv;
    type Error<DBError: core::error::Error + Send + Sync + 'static> = EVMError<DBError>;
    type HaltReason = HaltReason;
    type Spec = SpecId;
    type BlockEnv = BlockEnv;
    type Precompiles = PrecompilesMap;

    fn create_evm<DB: Database>(&self, db: DB, evm_env: EvmEnv) -> Self::Evm<DB, NoOpInspector> {
        self.build(db, evm_env, NoOpInspector, false)
    }

    fn create_evm_with_inspector<DB: Database, I: Inspector<Self::Context<DB>>>(&self, db: DB, evm_env: EvmEnv, inspector: I) -> Self::Evm<DB, I> {
        self.build(db, evm_env, inspector, true)
    }
}
