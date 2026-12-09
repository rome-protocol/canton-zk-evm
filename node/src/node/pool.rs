// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The node's pooled transaction and its pool.
//!
//! reth's `EthPooledTransaction` implements `PoolTransaction` only for its stock transaction, so the node has its own, over [`OstiaTx`]. The pool this slice builds is
//! reth's no-op pool: the blocks of the chain are built from the transactions the builder sends (`testing_buildBlockV1`) and imported through the Engine API, never from
//! a pool. The pool's own rules for a type `0x06` transaction (the EIP's acceptance algorithm, one pending transaction per sender, a validator that does not refuse
//! a sender with code) are the next part of the build, with the payload builder.

use crate::primitives::{OstiaPrimitives, OstiaTx};
use alloy_consensus::{transaction::Recovered, InMemorySize, Transaction, Typed2718};
use alloy_eips::eip4844::BlobTransactionValidationError;
use alloy_eips::{eip2930::AccessList, eip7594::BlobTransactionSidecarVariant, eip7702::SignedAuthorization, Encodable2718};
use alloy_primitives::{Address, Bytes, TxHash, TxKind, B256, U256};
use reth_node_api::{FullNodeTypes, NodeTypes};
use reth_node_builder::{components::PoolBuilder, BuilderContext};
use reth_transaction_pool::{
    noop::NoopTransactionPool, EthBlobTransactionSidecar, EthPoolTransaction, PoolTransaction,
};
use std::{convert::Infallible, sync::Arc};

/// A transaction in the pool: the recovered transaction, its cost and its encoded length.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OstiaPooledTransaction {
    transaction: Recovered<OstiaTx>,
    cost: U256,
    encoded_length: usize,
}

impl OstiaPooledTransaction {
    pub fn new(transaction: Recovered<OstiaTx>, encoded_length: usize) -> Self {
        let cost = U256::from(transaction.max_fee_per_gas()).saturating_mul(U256::from(transaction.gas_limit())).saturating_add(transaction.value());
        Self { transaction, cost, encoded_length }
    }
}

impl Typed2718 for OstiaPooledTransaction {
    fn ty(&self) -> u8 {
        self.transaction.ty()
    }
}

impl InMemorySize for OstiaPooledTransaction {
    fn size(&self) -> usize {
        self.transaction.size()
    }
}

impl Transaction for OstiaPooledTransaction {
    fn chain_id(&self) -> Option<u64> {
        self.transaction.chain_id()
    }
    fn nonce(&self) -> u64 {
        self.transaction.nonce()
    }
    fn gas_limit(&self) -> u64 {
        self.transaction.gas_limit()
    }
    fn gas_price(&self) -> Option<u128> {
        self.transaction.gas_price()
    }
    fn max_fee_per_gas(&self) -> u128 {
        self.transaction.max_fee_per_gas()
    }
    fn max_priority_fee_per_gas(&self) -> Option<u128> {
        self.transaction.max_priority_fee_per_gas()
    }
    fn max_fee_per_blob_gas(&self) -> Option<u128> {
        self.transaction.max_fee_per_blob_gas()
    }
    fn priority_fee_or_price(&self) -> u128 {
        self.transaction.priority_fee_or_price()
    }
    fn effective_gas_price(&self, base_fee: Option<u64>) -> u128 {
        self.transaction.effective_gas_price(base_fee)
    }
    fn is_dynamic_fee(&self) -> bool {
        self.transaction.is_dynamic_fee()
    }
    fn kind(&self) -> TxKind {
        self.transaction.kind()
    }
    fn is_create(&self) -> bool {
        self.transaction.is_create()
    }
    fn value(&self) -> U256 {
        self.transaction.value()
    }
    fn input(&self) -> &Bytes {
        self.transaction.input()
    }
    fn access_list(&self) -> Option<&AccessList> {
        self.transaction.access_list()
    }
    fn blob_versioned_hashes(&self) -> Option<&[B256]> {
        self.transaction.blob_versioned_hashes()
    }
    fn authorization_list(&self) -> Option<&[SignedAuthorization]> {
        self.transaction.authorization_list()
    }
}

impl PoolTransaction for OstiaPooledTransaction {
    type TryFromConsensusError = Infallible;
    type Consensus = OstiaTx;
    /// The node keeps no blob sidecar in its pool: a pooled transaction is its consensus form.
    type Pooled = OstiaTx;

    fn consensus_ref(&self) -> Recovered<&OstiaTx> {
        self.transaction.as_recovered_ref()
    }

    fn into_consensus(self) -> Recovered<OstiaTx> {
        self.transaction
    }

    fn from_pooled(pooled: Recovered<OstiaTx>) -> Self {
        let encoded_length = pooled.encode_2718_len();
        Self::new(pooled, encoded_length)
    }

    fn hash(&self) -> &TxHash {
        use alloy_consensus::transaction::TxHashRef;
        self.transaction.inner().tx_hash()
    }

    fn sender(&self) -> Address {
        self.transaction.signer()
    }

    fn sender_ref(&self) -> &Address {
        self.transaction.signer_ref()
    }

    fn cost(&self) -> &U256 {
        &self.cost
    }

    fn encoded_length(&self) -> usize {
        self.encoded_length
    }
}

impl EthPoolTransaction for OstiaPooledTransaction {
    fn take_blob(&mut self) -> EthBlobTransactionSidecar {
        EthBlobTransactionSidecar::None
    }

    fn try_into_pooled_eip4844(self, _sidecar: Arc<BlobTransactionSidecarVariant>) -> Option<Recovered<OstiaTx>> {
        None
    }

    fn try_from_eip4844(_tx: Recovered<OstiaTx>, _sidecar: BlobTransactionSidecarVariant) -> Option<Self> {
        None
    }

    fn validate_blob(&self, _blob: &BlobTransactionSidecarVariant, _settings: &alloy_eips::eip4844::env_settings::KzgSettings) -> Result<(), BlobTransactionValidationError> {
        Err(BlobTransactionValidationError::NotBlobTransaction(self.ty()))
    }
}

/// Builds the node's pool: reth's no-op pool over [`OstiaPooledTransaction`] (see the module's header).
#[derive(Debug, Default, Clone, Copy)]
pub struct OstiaPoolBuilder;

impl<Types, Node, Evm> PoolBuilder<Node, Evm> for OstiaPoolBuilder
where
    Types: NodeTypes<Primitives = OstiaPrimitives>,
    Node: FullNodeTypes<Types = Types>,
    Evm: Send + 'static,
{
    type Pool = NoopTransactionPool<OstiaPooledTransaction>;

    async fn build_pool(self, _ctx: &BuilderContext<Node>, _evm_config: Evm) -> eyre::Result<Self::Pool> {
        Ok(NoopTransactionPool::new())
    }
}
