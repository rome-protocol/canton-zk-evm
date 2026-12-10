// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The EVM factory of the node on its own primitives: evm2's Ethereum rules on the node's type family (`exec::OstiaTypes`), whose registry carries the frame handler of
//! type `0x06`. 0x12 and 0x13 are served from the settings' time and 0x14 from its own, as by `OstiaEvmFactory`, and from the first frame rule set's time the claim-only
//! verifier addresses (`0x7713`, `0x7714`) are in the precompile provider, where any call to them halts.

use alloy_primitives::Address;
use evm2::{
    evm::{
        precompile::{PrecompileOutput, PrecompileProvider},
        PrewarmSet,
    },
    interpreter::{GasTracker, Message},
    precompiles::{MovePrecompileError, PrecompileId},
    Evm, PrecompileError, Precompiles, SpecId,
};
use ostia_frames::MlDsaSchedule;
use ostia_mldsa::Settings;
use reth_evm::precompile_cache::{CachedPrecompileProvider, PrecompileCacheMap, PrecompileCachePolicy};
use reth_evm_ethereum::EvmFactory;

use crate::{
    evm::{served_at, MlDsaPrecompiles, PureViolation, VERIFIERS},
    exec::{self, FrameCtx, FrameSettings, OstiaTypes},
};

impl PureViolation for FrameCtx {
    fn record_violation(&mut self) {
        self.pure_violation = true;
    }
}

/// The node's EVM factory on its own primitives.
#[derive(Debug, Clone)]
pub struct FrameEvmFactory {
    settings: Option<MlDsaSchedule>,
    frames: Option<ostia_frames::Settings>,
    /// The result cache of the stock precompiles once the provider is swapped (the factory's own cache is behind the provider that the swap replaces).
    cache: PrecompileCacheMap<SpecId>,
}

impl FrameEvmFactory {
    /// With the genesis' `ostiaMlDsa` settings and none for frames.
    pub fn new(settings: Option<Settings>) -> Self {
        Self::from_schedule(settings.map(MlDsaSchedule::single))
    }

    /// With the genesis' `ostiaMlDsa` price schedule and none for frames.
    pub fn from_schedule(settings: Option<MlDsaSchedule>) -> Self {
        Self { settings, frames: None, cache: PrecompileCacheMap::default() }
    }

    /// The factory with the genesis' `ostiaFrames` settings.
    pub fn with_frames(mut self, frames: Option<ostia_frames::Settings>) -> Self {
        self.frames = frames;
        self
    }

    /// The factory a chain's genesis describes: its `ostiaMlDsa` and `ostiaFrames`. An invalid field is an error.
    pub fn from_chain_spec(chain_spec: &reth_chainspec::ChainSpec) -> eyre::Result<Self> {
        let settings = crate::chain_spec_settings(chain_spec)?;
        Ok(Self::from_schedule(settings.mldsa).with_frames(settings.frames))
    }

    fn frame_settings(&self) -> FrameSettings {
        FrameSettings { frames: self.frames, mldsa: self.settings }
    }
}

impl EvmFactory for FrameEvmFactory {
    type Types = OstiaTypes;
    type SpecId = SpecId;

    fn spec_id(&self, spec: SpecId) -> SpecId {
        spec
    }

    fn tx_registry(&self, _spec: SpecId) -> evm2::registry::TxRegistry<OstiaTypes, evm2::TxResult<OstiaTypes>> {
        exec::registry(self.frame_settings())
    }

    fn precompiles(&self, spec: SpecId) -> Precompiles<OstiaTypes> {
        Precompiles::<OstiaTypes>::base(spec)
    }

    fn precompile_cache_policy(&self, _spec: SpecId) -> PrecompileCachePolicy {
        PrecompileCachePolicy::All
    }

    fn configure_evm(&self, evm: &mut Evm<'_, OstiaTypes>) {
        let time = u64::try_from(evm.block().timestamp).unwrap_or(u64::MAX);
        let settings = self.settings.map(|m| m.at(time));
        let served = settings.map(|s| served_at(&s, time)).unwrap_or_default();
        let verifiers = ostia_frames::rules_at(self.frames.as_ref(), settings.as_ref(), time).is_some();
        if served.is_empty() && !verifiers {
            return;
        }
        let spec = evm.spec_id();
        let stock = CachedPrecompileProvider::new(Precompiles::<OstiaTypes>::base(spec), self.cache.clone(), spec, PrecompileCachePolicy::All, false);
        // The settings are read only for the addresses that are served; with none served they are never read.
        let settings = settings.unwrap_or(Settings { time: u64::MAX, base44: 0, base65: 0, per_word: 0, l87: None });
        evm.set_precompiles(FramePrecompiles(MlDsaPrecompiles { inner: stock, settings, served, verifiers: if verifiers { VERIFIERS.to_vec() } else { Vec::new() }, pure: false }));
    }
}

/// The precompiles of a block that holds frame transactions: `MlDsaPrecompiles`, with one change for an RPC state override (`movePrecompileToAddress`). A claim-only verifier
/// address is not a precompile and a call to it halts in the callee, so a precompile moved onto it would never answer: the move is refused, as the other clients refuse it.
/// The error is the one the trait has, a move of something that is not a precompile, naming the destination.
pub(crate) struct FramePrecompiles(pub(crate) MlDsaPrecompiles<OstiaTypes>);

impl PrecompileProvider<OstiaTypes> for FramePrecompiles {
    fn addresses(&self) -> Vec<Address> {
        self.0.addresses()
    }

    fn warm_addresses(&self, warm: &mut PrewarmSet) {
        self.0.warm_addresses(warm)
    }

    fn precompile_ids(&self) -> Vec<(Address, PrecompileId)> {
        self.0.precompile_ids()
    }

    fn contains(&self, address: &Address) -> bool {
        self.0.contains(address)
    }

    fn move_precompiles(&mut self, moves: &[(Address, Address)]) -> Result<(), MovePrecompileError> {
        if let Some((_, to)) = moves.iter().find(|(from, to)| from != to && self.0.verifiers.contains(to)) {
            return Err(MovePrecompileError::NotAPrecompile(*to));
        }
        self.0.move_precompiles(moves)
    }

    fn execute(&mut self, evm: &mut Evm<'_, OstiaTypes>, message: &Message<OstiaTypes>, gas: &mut GasTracker) -> Option<Result<PrecompileOutput, PrecompileError>> {
        self.0.execute(evm, message, gas)
    }
}

/// The precompiles of the pure-context EVM of a contract verifier at block time `time`: the active ones, and a record of any call to another account.
pub(crate) fn pure_precompiles(spec: SpecId, settings: Option<MlDsaSchedule>, time: u64) -> impl PrecompileProvider<OstiaTypes> + 'static {
    let settings = settings.map(|m| m.at(time));
    let served: Vec<Address> = settings.map(|s| served_at(&s, time)).unwrap_or_default();
    let stock = CachedPrecompileProvider::new(Precompiles::<OstiaTypes>::base(spec), PrecompileCacheMap::default(), spec, PrecompileCachePolicy::All, false);
    let settings = settings.unwrap_or(Settings { time: u64::MAX, base44: 0, base65: 0, per_word: 0, l87: None });
    MlDsaPrecompiles { inner: stock, settings, served, verifiers: Vec::new(), pure: true }
}
