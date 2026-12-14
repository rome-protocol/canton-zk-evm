// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! What the genesis' chain config says about when the node's rules start: `ostiaMlDsa` (the ML-DSA precompiles, and the list of later prices it may carry), `ostiaSlhDsa` (the SLH-DSA precompiles) and `ostiaFrames` (the frame rule sets).

use reth_chainspec::{ChainSpec, EthChainSpec};
use serde_json::Value;

/// The activation settings of a chain: each is `None` when its field is not in the genesis.
#[derive(Clone, Copy, Debug)]
pub struct ChainSettings {
    pub mldsa: Option<ostia_frames::MlDsaSchedule>,
    pub slhdsa: Option<ostia_slhdsa::Settings>,
    pub frames: Option<ostia_frames::Settings>,
}

/// Reads `ostiaMlDsa`, `ostiaSlhDsa` and `ostiaFrames` from a chain config object. An invalid field is an error that names it; the node stops at its start.
pub fn chain_settings(config: &Value) -> eyre::Result<ChainSettings> {
    let mldsa = ostia_frames::mldsa_schedule_from_config(config).map_err(|err| eyre::eyre!("the genesis' ostiaMlDsa is not valid: {err:?}"))?;
    let slhdsa = ostia_slhdsa::settings_from_config(config).map_err(|err| eyre::eyre!("the genesis' ostiaSlhDsa is not valid: {err:?}"))?;
    let frames = ostia_frames::settings_from_config(config, mldsa.as_ref(), slhdsa.as_ref()).map_err(|err| eyre::eyre!("the genesis' ostiaFrames is not valid: {err:?}"))?;
    Ok(ChainSettings { mldsa, slhdsa, frames })
}

/// The same, from the chain spec the node was started with.
pub fn chain_spec_settings(chain_spec: &ChainSpec) -> eyre::Result<ChainSettings> {
    chain_settings(&serde_json::to_value(&chain_spec.genesis().config)?)
}
