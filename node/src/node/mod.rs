// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The node on its own primitives: reth's node builder with [`OstiaPrimitives`] (the five Ethereum transaction types and type `0x06`), the node's EVM
//! ([`OstiaEvmConfig`]), engine types, RPC types and pool, and reth's own network, consensus and Engine API.
//!
//! This is reth's `EthereumNode` with the primitives replaced: its pool takes a frame transaction under the rules of `frame_pool` (through the validator in `validator`),
//! and its payload builder (`payload`) builds a block from the pool.

pub mod engine;
pub mod frame_pool;
pub mod payload;
pub mod pool;
pub mod rpc;
pub mod testing;
pub mod validator;

use crate::{config::OstiaEvmConfig, frame_factory::FrameEvmFactory, primitives::{OstiaPrimitives, OstiaTx}};
use engine::{OstiaEngineTypes, OstiaEngineValidator};
use pool::OstiaPoolBuilder;
use reth_chainspec::{ChainSpec, ChainSpecProvider};
use reth_ethereum_consensus::EthBeaconConsensus;
use reth_ethereum_payload_builder as _;
use reth_node_api::{AddOnsContext, FullNodeComponents, FullNodeTypes, NodeAddOns, NodeTypes};
use reth_rpc_api::servers::TestingApiServer;
use reth_rpc_eth_api::helpers::config::{EthConfigApiServer, EthConfigHandler};
use reth_rpc_server_types::RethRpcModule;
use reth_node_builder::{
    components::{ComponentsBuilder, ConsensusBuilder, ExecutorBuilder},
    rpc::{BasicEngineApiBuilder, BasicEngineValidatorBuilder, EngineValidatorAddOn, EthApiBuilder, Identity, PayloadValidatorBuilder, RethRpcAddOns, RpcAddOns, RpcHandle},
    BuilderContext, Node, NodeAdapter, PayloadBuilderConfig,
};
use reth_node_ethereum::node::EthereumNetworkBuilder;
use reth_storage_api::EthStorage;
use std::sync::Arc;

/// The node's types.
#[derive(Debug, Default, Clone, Copy)]
pub struct OstiaNode;

impl NodeTypes for OstiaNode {
    type Primitives = OstiaPrimitives;
    type ChainSpec = ChainSpec;
    type Storage = EthStorage<OstiaTx>;
    type Payload = OstiaEngineTypes;
}

/// Builds the node's EVM: [`OstiaEvmConfig`] on the factory the genesis describes (`ostiaMlDsa` and `ostiaFrames`; an invalid field stops the node).
#[derive(Debug, Default, Clone, Copy)]
pub struct OstiaFrameExecutorBuilder;

impl<Node> ExecutorBuilder<Node> for OstiaFrameExecutorBuilder
where
    Node: FullNodeTypes<Types = OstiaNode>,
{
    type EVM = OstiaEvmConfig<ChainSpec>;

    async fn build_evm(self, ctx: &BuilderContext<Node>) -> eyre::Result<Self::EVM> {
        eyre::ensure!(!ctx.config().jit.enabled, "the Ostia node does not run the evm2 JIT");
        let chain_spec: Arc<ChainSpec> = ctx.chain_spec();
        let factory = FrameEvmFactory::from_chain_spec(&chain_spec)?;
        let mut evm_config = OstiaEvmConfig::new(chain_spec, factory);
        if let Some(cache) = ctx.sender_recovery_cache() {
            evm_config = evm_config.with_sender_recovery_cache(cache.clone());
        }
        Ok(evm_config)
    }
}

/// reth's beacon consensus over the node's primitives.
#[derive(Debug, Default, Clone, Copy)]
pub struct OstiaConsensusBuilder;

impl<Node> ConsensusBuilder<Node> for OstiaConsensusBuilder
where
    Node: FullNodeTypes<Types = OstiaNode>,
{
    type Consensus = Arc<EthBeaconConsensus<ChainSpec>>;

    async fn build_consensus(self, ctx: &BuilderContext<Node>) -> eyre::Result<Self::Consensus> {
        Ok(Arc::new(EthBeaconConsensus::new(ctx.chain_spec())))
    }
}

/// Builds the validator of the Engine API's payloads.
#[derive(Debug, Default, Clone)]
pub struct OstiaEngineValidatorBuilder;

impl<Node> PayloadValidatorBuilder<Node> for OstiaEngineValidatorBuilder
where
    Node: FullNodeComponents<Types = OstiaNode>,
{
    type Validator = OstiaEngineValidator<ChainSpec>;

    async fn build(self, ctx: &AddOnsContext<'_, Node>) -> eyre::Result<Self::Validator> {
        Ok(OstiaEngineValidator::new(ctx.config.chain.clone()))
    }
}

/// Builds the `eth_` API over the node's RPC types.
#[derive(Debug, Default)]
pub struct OstiaEthApiBuilder;

impl<N> EthApiBuilder<N> for OstiaEthApiBuilder
where
    N: FullNodeComponents<Types = OstiaNode, Evm = OstiaEvmConfig<ChainSpec>>,
{
    type EthApi = reth_rpc::EthApi<reth_node_builder::rpc::RpcNodeCoreFor<N>, rpc::OstiaRpcConverter>;

    async fn build_eth_api(self, ctx: reth_node_builder::rpc::EthApiCtx<'_, N>) -> eyre::Result<Self::EthApi> {
        let converter = rpc::rpc_converter(ctx.components.provider().chain_spec());
        Ok(ctx.eth_api_builder().map_converter(|_| converter).build())
    }
}

/// What the binary's commands other than `node` (`stage`, `re-execute`, `import`) need: the node's EVM and consensus, built from the genesis exactly as the node builds
/// them, so that they read and execute blocks as the node does. An invalid `ostiaMlDsa` or `ostiaFrames` is an error, as it is for the node.
pub fn cli_components(chain_spec: Arc<ChainSpec>) -> eyre::Result<(OstiaEvmConfig<ChainSpec>, Arc<EthBeaconConsensus<ChainSpec>>)> {
    let factory = FrameEvmFactory::from_chain_spec(&chain_spec)?;
    let consensus = Arc::new(EthBeaconConsensus::new(chain_spec.clone()));
    Ok((OstiaEvmConfig::new(chain_spec, factory), consensus))
}

impl OstiaNode {
    pub fn components<N>() -> ComponentsBuilder<N, OstiaPoolBuilder, payload::OstiaPayloadServiceBuilder, EthereumNetworkBuilder, OstiaFrameExecutorBuilder, OstiaConsensusBuilder>
    where
        N: FullNodeTypes<Types = OstiaNode>,
    {
        ComponentsBuilder::default()
            .node_types::<N>()
            .pool(OstiaPoolBuilder)
            .executor(OstiaFrameExecutorBuilder)
            .payload(payload::payload_service())
            .network(EthereumNetworkBuilder::default())
            .consensus(OstiaConsensusBuilder)
    }
}

/// The add-ons: reth's RPC servers (`eth_`, `debug_`, `trace_` and the rest) and the Engine API over the node's types, `eth_config` (EIP-7910, merged into the `eth`
/// module as reth's own add-ons do), and the `testing_` namespace, which the builder uses to build each block from the transactions it sends (it is served only where
/// `--http.api` or `--ws.api` names it).
pub struct OstiaAddOns<N: FullNodeComponents<Types = OstiaNode, Evm = OstiaEvmConfig<ChainSpec>>> {
    inner: RpcAddOns<N, OstiaEthApiBuilder, OstiaEngineValidatorBuilder, BasicEngineApiBuilder<OstiaEngineValidatorBuilder>, BasicEngineValidatorBuilder<OstiaEngineValidatorBuilder>>,
}

impl<N> Default for OstiaAddOns<N>
where
    N: FullNodeComponents<Types = OstiaNode, Evm = OstiaEvmConfig<ChainSpec>>,
{
    fn default() -> Self {
        Self {
            inner: RpcAddOns::new(
                OstiaEthApiBuilder,
                OstiaEngineValidatorBuilder,
                BasicEngineApiBuilder::default(),
                BasicEngineValidatorBuilder::default(),
                Default::default(),
                Identity::new(),
            ),
        }
    }
}

impl<N> NodeAddOns<N> for OstiaAddOns<N>
where
    N: FullNodeComponents<Types = OstiaNode, Evm = OstiaEvmConfig<ChainSpec>>,
{
    type Handle = RpcHandle<N, <OstiaEthApiBuilder as EthApiBuilder<N>>::EthApi>;

    async fn launch_add_ons(self, ctx: AddOnsContext<'_, N>) -> eyre::Result<Self::Handle> {
        let eth_config = EthConfigHandler::new(ctx.node.provider().clone(), ctx.node.evm_config().clone());
        let skip_invalid = ctx.config.rpc.testing_skip_invalid_transactions;
        let gas_limit_override = ctx.config.rpc.testing_gas_limit;
        let desired_gas_limit = ctx.config.builder.gas_limit_for(ctx.config.chain.chain());
        let engine_handle = ctx.beacon_engine_handle.clone();
        self.inner
            .launch_add_ons_with(ctx, move |container| {
                container.modules.merge_if_module_configured(RethRpcModule::Eth, eth_config.into_rpc())?;
                let mut testing = testing::OstiaTestingApi::new(container.registry.eth_api().clone(), container.registry.evm_config().clone(), desired_gas_limit, engine_handle);
                if skip_invalid {
                    testing = testing.with_skip_invalid_transactions();
                }
                if let Some(limit) = gas_limit_override {
                    testing = testing.with_gas_limit_override(limit);
                }
                container.modules.merge_if_module_configured(RethRpcModule::Testing, testing.into_rpc())?;
                Ok(())
            })
            .await
    }
}

impl<N> RethRpcAddOns<N> for OstiaAddOns<N>
where
    N: FullNodeComponents<Types = OstiaNode, Evm = OstiaEvmConfig<ChainSpec>>,
{
    type EthApi = <OstiaEthApiBuilder as EthApiBuilder<N>>::EthApi;

    fn hooks_mut(&mut self) -> &mut reth_node_builder::rpc::RpcHooks<N, Self::EthApi> {
        self.inner.hooks_mut()
    }
}

impl<N> EngineValidatorAddOn<N> for OstiaAddOns<N>
where
    N: FullNodeComponents<Types = OstiaNode, Evm = OstiaEvmConfig<ChainSpec>>,
{
    type ValidatorBuilder = BasicEngineValidatorBuilder<OstiaEngineValidatorBuilder>;

    fn engine_validator_builder(&self) -> Self::ValidatorBuilder {
        self.inner.engine_validator_builder()
    }
}

impl<N> Node<N> for OstiaNode
where
    N: FullNodeTypes<Types = Self>,
{
    type ComponentsBuilder = ComponentsBuilder<N, OstiaPoolBuilder, payload::OstiaPayloadServiceBuilder, EthereumNetworkBuilder, OstiaFrameExecutorBuilder, OstiaConsensusBuilder>;
    type AddOns = OstiaAddOns<NodeAdapter<N>>;

    fn components_builder(&self) -> Self::ComponentsBuilder {
        Self::components()
    }

    fn add_ons(&self) -> Self::AddOns {
        OstiaAddOns::default()
    }
}
