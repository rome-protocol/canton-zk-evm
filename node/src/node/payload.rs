// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The payload service of the node: a service that builds no payload. The blocks of the chain are built by the builder from the transactions it sends
//! (`testing_buildBlockV1`) and imported through the Engine API, so nothing asks this service for a payload; a payload builder over the node's pool, which the pool's rules for a
//! frame transaction come with, is the next part of the build.

use super::engine::OstiaEngineTypes;
use reth_node_api::{FullNodeTypes, NodeTypes};
use reth_node_builder::{components::PayloadServiceBuilder, BuilderContext};
use reth_payload_builder::{noop::NoopPayloadBuilderService, PayloadBuilderHandle};
use reth_transaction_pool::TransactionPool;

#[derive(Debug, Default, Clone, Copy)]
pub struct OstiaPayloadServiceBuilder;

impl<Node, Pool, Evm> PayloadServiceBuilder<Node, Pool, Evm> for OstiaPayloadServiceBuilder
where
    Node: FullNodeTypes<Types: NodeTypes<Payload = OstiaEngineTypes>>,
    Pool: TransactionPool,
    Evm: Send,
{
    async fn spawn_payload_builder_service(self, ctx: &BuilderContext<Node>, _pool: Pool, _evm_config: Evm) -> eyre::Result<PayloadBuilderHandle<OstiaEngineTypes>> {
        let (service, handle) = NoopPayloadBuilderService::<OstiaEngineTypes>::new();
        ctx.task_executor().spawn_critical_task("payload builder service", Box::pin(service));
        Ok(handle)
    }
}
