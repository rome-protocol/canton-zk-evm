//! The guest's EVM configuration: the same block environment as Ethereum's, the guest's primitives, executor and EVM.
//!
//! canton-zk-evm change (new file). `evm_env` and `context_for_block` are `EthEvmConfig`'s; the guest only validates a
//! block, so the methods that would build the next one say they do not.

use std::{borrow::Cow, fmt, sync::Arc};

use alloy_consensus::Header;
use alloy_evm::{eth::EthBlockExecutionCtx, EvmEnv};
use reth_chainspec::EthChainSpec;
use reth_evm::{
    execute::{BlockAssembler, BlockAssemblerInput, BlockExecutionError},
    ConfigureEvm, NextBlockEnvAttributes,
};
use reth_primitives_traits::{SealedBlock, SealedHeader};
use revm::primitives::hardfork::SpecId;

use super::{
    executor::OstiaExecutorFactory,
    factory::OstiaGuestFactory,
    primitives::{OstiaBlock, OstiaPrimitives},
};

/// The guest never builds a block.
#[derive(Debug, Clone, Copy)]
pub struct NotBuilt;

impl fmt::Display for NotBuilt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the guest validates blocks and does not build them")
    }
}

impl std::error::Error for NotBuilt {}

/// A block assembler that does not assemble.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoAssembler;

impl BlockAssembler<OstiaExecutorFactory<Arc<reth_chainspec::ChainSpec>>> for NoAssembler {
    type Block = OstiaBlock;

    fn assemble_block(
        &self,
        _input: BlockAssemblerInput<'_, '_, OstiaExecutorFactory<Arc<reth_chainspec::ChainSpec>>, Header>,
    ) -> Result<OstiaBlock, BlockExecutionError> {
        Err(BlockExecutionError::other(NotBuilt))
    }
}

/// The guest's EVM configuration.
#[derive(Debug, Clone)]
pub struct OstiaEvmConfig {
    executor_factory: OstiaExecutorFactory<Arc<reth_chainspec::ChainSpec>>,
}

impl OstiaEvmConfig {
    /// For a chain spec and the factory of the chain's EVM.
    pub fn new(chain_spec: Arc<reth_chainspec::ChainSpec>, evm_factory: OstiaGuestFactory) -> Self {
        Self { executor_factory: OstiaExecutorFactory::new(chain_spec, evm_factory) }
    }

    fn chain_spec(&self) -> &Arc<reth_chainspec::ChainSpec> {
        self.executor_factory.spec()
    }
}

impl ConfigureEvm for OstiaEvmConfig {
    type Primitives = OstiaPrimitives;
    type Error = NotBuilt;
    type NextBlockEnvCtx = NextBlockEnvAttributes;
    type BlockExecutorFactory = OstiaExecutorFactory<Arc<reth_chainspec::ChainSpec>>;
    type BlockAssembler = NoAssembler;

    fn block_executor_factory(&self) -> &Self::BlockExecutorFactory {
        &self.executor_factory
    }

    fn block_assembler(&self) -> &Self::BlockAssembler {
        &NoAssembler
    }

    fn evm_env(&self, header: &Header) -> Result<EvmEnv<SpecId>, Self::Error> {
        let spec = self.chain_spec();
        Ok(EvmEnv::for_eth_block(header, spec, spec.chain().id(), spec.blob_params_at_timestamp(header.timestamp)))
    }

    fn next_evm_env(&self, _parent: &Header, _attributes: &NextBlockEnvAttributes) -> Result<EvmEnv, Self::Error> {
        Err(NotBuilt)
    }

    fn context_for_block<'a>(&self, block: &'a SealedBlock<OstiaBlock>) -> Result<EthBlockExecutionCtx<'a>, Self::Error> {
        Ok(EthBlockExecutionCtx {
            tx_count_hint: Some(block.body().transactions.len()),
            parent_hash: block.header().parent_hash,
            parent_beacon_block_root: block.header().parent_beacon_block_root,
            ommers: &block.body().ommers,
            withdrawals: block.body().withdrawals.as_ref().map(|w| Cow::Borrowed(w.as_slice())),
            extra_data: block.header().extra_data.clone(),
            slot_number: block.header().slot_number,
        })
    }

    fn context_for_next_block(
        &self,
        _parent: &SealedHeader,
        _attributes: Self::NextBlockEnvCtx,
    ) -> Result<EthBlockExecutionCtx<'_>, Self::Error> {
        Err(NotBuilt)
    }
}
