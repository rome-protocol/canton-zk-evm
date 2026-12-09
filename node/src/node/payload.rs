// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The payload service of the node: a service that builds no payload. The blocks of the chain are built by the builder from the transactions it sends
//! (`testing_buildBlockV1`) and imported through the Engine API, so nothing asks this service for a payload; a payload builder over the node's pool, which the pool's rules for a
//! frame transaction come with, is the next part of the build.

use super::engine::OstiaEngineTypes;
use reth_node_api::{FullNodeTypes, NodeTypes};
use reth_node_builder::{components::PayloadServiceBuilder, BuilderContext};
use reth_payload_builder::{PayloadBuilderError, PayloadBuilderHandle, PayloadServiceCommand};
use reth_payload_builder_primitives::Events;
use reth_payload_primitives::PayloadTypes;
use reth_transaction_pool::TransactionPool;
use std::{
    future::Future,
    pin::Pin,
    task::{Context, Poll},
};
use tokio::sync::{broadcast, mpsc};

/// The service behind the payload builder handle: it answers every request the Engine API's launch and calls make, holds no payload and builds none. A request to build
/// one is refused with an error, so a consensus client that asks for one hears so; a subscription to the service's events is taken (the node's launch makes one and stops without it).
#[derive(Debug)]
pub struct OstiaPayloadService<T: PayloadTypes> {
    commands: mpsc::UnboundedReceiver<PayloadServiceCommand<T>>,
    events: broadcast::Sender<Events<T>>,
}

impl<T: PayloadTypes> OstiaPayloadService<T> {
    pub fn new() -> (Self, PayloadBuilderHandle<T>) {
        let (service_tx, commands) = mpsc::unbounded_channel();
        let (events, _) = broadcast::channel(16);
        (Self { commands, events }, PayloadBuilderHandle::new(service_tx))
    }
}

#[derive(Debug, thiserror::Error)]
#[error("this node builds no payload: blocks are built by the builder (testing_buildBlockV1) and imported through the Engine API")]
struct BuildsNoPayload;

impl<T: PayloadTypes> Future for OstiaPayloadService<T> {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();
        loop {
            let Some(command) = std::task::ready!(this.commands.poll_recv(cx)) else { return Poll::Ready(()) };
            match command {
                PayloadServiceCommand::BuildNewPayload(_, _, tx) => {
                    let _ = tx.send(Err(PayloadBuilderError::other(BuildsNoPayload)));
                }
                PayloadServiceCommand::BestPayload(_, tx) => {
                    let _ = tx.send(None);
                }
                PayloadServiceCommand::PayloadTimestamp(_, tx) => {
                    let _ = tx.send(None);
                }
                PayloadServiceCommand::Resolve(_, _, tx) => {
                    let _ = tx.send(None);
                }
                PayloadServiceCommand::Subscribe(tx) => {
                    let _ = tx.send(this.events.subscribe());
                }
            }
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct OstiaPayloadServiceBuilder;

impl<Node, Pool, Evm> PayloadServiceBuilder<Node, Pool, Evm> for OstiaPayloadServiceBuilder
where
    Node: FullNodeTypes<Types: NodeTypes<Payload = OstiaEngineTypes>>,
    Pool: TransactionPool,
    Evm: Send,
{
    async fn spawn_payload_builder_service(self, ctx: &BuilderContext<Node>, _pool: Pool, _evm_config: Evm) -> eyre::Result<PayloadBuilderHandle<OstiaEngineTypes>> {
        let (service, handle) = OstiaPayloadService::<OstiaEngineTypes>::new();
        ctx.task_executor().spawn_critical_task("payload builder service", Box::pin(service));
        Ok(handle)
    }
}
