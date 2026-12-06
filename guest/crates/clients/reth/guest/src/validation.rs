use std::sync::Arc;

use alloy_primitives::B256;
use alloy_rpc_types_debug::ExecutionWitness;

use reth_chainspec::ChainSpec;
use reth_ethereum_primitives::Block;
use reth_evm_ethereum::EthEvmConfig;
use reth_primitives_traits::RecoveredBlock;

use crate::mldsa::{settings_of, OstiaGuestFactory};
use stateless_reth::{
    recover_block_with_public_keys, stateless_validation_recovered_with_trie,
    validation::StatelessValidationError, UncompressedPublicKey,
};
use stateless_reth_tries::zeth::SparseState;

/// Verifies transaction signatures against provided public keys.
pub fn verify_signatures(
    block: Block,
    chain_spec: Arc<ChainSpec>,
    public_keys: Vec<UncompressedPublicKey>,
) -> Result<RecoveredBlock<Block>, StatelessValidationError> {
    // Recover block with public keys while validating signatures
    let recovered_block = recover_block_with_public_keys(block, public_keys, &*chain_spec)?;

    Ok(recovered_block)
}

/// Performs stateless validation of a block using pre-verified signatures.
pub fn validate_block_stateless(
    recovered_block: RecoveredBlock<Block>,
    witness: ExecutionWitness,
    chain_spec: Arc<ChainSpec>,
) -> Result<B256, StatelessValidationError> {
    // canton-zk-evm change: the EVM factory adds the ML-DSA precompiles from the chain config's time (see README.md).
    // The settings are the built-in config's; `run` has already checked that the input's config is that one.
    let settings = cze_rules::mldsa_settings(&cze_rules::chain_config())
        .expect("The chain config's ostiaMlDsa is not valid")
        .map(|s| settings_of(&s));
    let evm_config =
        EthEvmConfig::new_with_evm_factory(chain_spec.clone(), OstiaGuestFactory::new(settings));

    // Perform stateless validation
    let out = stateless_validation_recovered_with_trie::<SparseState, _, _>(
        recovered_block,
        witness,
        chain_spec,
        evm_config,
    )?;

    Ok(out.block_hash)
}
