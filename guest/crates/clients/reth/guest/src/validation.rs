use std::sync::Arc;

use alloy_primitives::B256;
use alloy_rpc_types_debug::ExecutionWitness;

use reth_chainspec::ChainSpec;
use reth_primitives_traits::RecoveredBlock;

use crate::frame::{OstiaBlock, OstiaEvmConfig, OstiaGuestFactory};
use stateless_reth::{
    recover_block_with_optional_keys, stateless_validation_recovered_with_trie, validation::StatelessValidationError,
    UncompressedPublicKey,
};
use stateless_reth_tries::zeth::SparseState;

/// Verifies transaction signatures against provided public keys.
///
/// canton-zk-evm change: one optional key for each transaction. A transaction of types 0 to 4 needs its key and its signature
/// must verify against it; a frame transaction (type `0x06`) has no signature and takes no key, and its sender is its field.
pub fn verify_signatures(
    block: OstiaBlock,
    chain_spec: Arc<ChainSpec>,
    public_keys: Vec<Option<UncompressedPublicKey>>,
) -> Result<RecoveredBlock<OstiaBlock>, StatelessValidationError> {
    // Recover block with public keys while validating signatures
    let recovered_block = recover_block_with_optional_keys(block, public_keys, &*chain_spec)?;

    Ok(recovered_block)
}

/// Performs stateless validation of a block using pre-verified signatures.
pub fn validate_block_stateless(
    recovered_block: RecoveredBlock<OstiaBlock>,
    witness: ExecutionWitness,
    chain_spec: Arc<ChainSpec>,
) -> Result<B256, StatelessValidationError> {
    // The settings are the built-in config's; `run` has already checked that the input's config is that one.
    validate_block_stateless_for(recovered_block, witness, chain_spec, &cze_rules::chain_config())
}

/// The same for the settings of `config`, which the guest takes from its built-in chain config (the tests give their own).
pub fn validate_block_stateless_for(
    recovered_block: RecoveredBlock<OstiaBlock>,
    witness: ExecutionWitness,
    chain_spec: Arc<ChainSpec>,
    config: &alloy_genesis::ChainConfig,
) -> Result<B256, StatelessValidationError> {
    // canton-zk-evm change: the EVM factory adds the ML-DSA and SLH-DSA precompiles from the chain config's times, and frame transactions
    // from the time of its first `ostiaFrames` rule set (see README.md).
    let settings = cze_rules::mldsa_schedule(config).expect("The chain config's ostiaMlDsa is not valid");
    let slhdsa = cze_rules::slhdsa_settings(config).expect("The chain config's ostiaSlhDsa is not valid");
    let frames = cze_rules::frames_settings(config).expect("The chain config's ostiaFrames is not valid");
    let evm_config = OstiaEvmConfig::new(chain_spec.clone(), OstiaGuestFactory::from_schedule(settings, slhdsa).with_frames(frames));

    // Perform stateless validation
    let out = stateless_validation_recovered_with_trie::<SparseState, _, _>(recovered_block, witness, chain_spec, evm_config)?;

    Ok(out.block_hash)
}
