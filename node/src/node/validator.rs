// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The node's transaction validator: reth's own for the stock types, and the rules of [`super::frame_pool`] for a type `0x06` transaction.
//!
//! reth's validator checks the sender against EIP-3607 and refuses any sender that has code, which is every sender of a frame transaction, so a frame transaction cannot go
//! through it. This wrapper hands each transaction to the validator that knows its type; the stock types are validated exactly as reth validates them.

use super::{
    frame_pool::{self, AccountView, AdmitError, Head, Refusal, StateView},
    pool::OstiaPooledTransaction,
};
use crate::{activation::ChainSettings, primitives::{OstiaBlock, OstiaTx}};
use alloy_consensus::{BlockHeader, Transaction};
use alloy_primitives::{Address, KECCAK256_EMPTY};
use reth_chainspec::{ChainSpecProvider, EthChainSpec, EthereumHardforks};
use reth_evm::ConfigureEvm;
use reth_primitives_traits::SealedBlock;
use reth_storage_api::{errors::provider::ProviderError, AccountReader, BlockReaderIdExt, StateProvider, StateProviderFactory};
use reth_transaction_pool::{
    error::{InvalidPoolTransactionError, PoolTransactionError},
    validate::ValidTransaction,
    EthTransactionValidator, PoolTransaction, TransactionOrigin, TransactionValidationOutcome, TransactionValidator,
};
use std::any::Any;

/// The pool's refusal of a frame transaction, as the pool's own error.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct FrameRefusal(pub Refusal);

impl PoolTransactionError for FrameRefusal {
    /// A refusal on the rules of the transaction itself is a bad transaction; one that depends on the chain's state (a nonce, a balance, the block time) is not.
    fn is_bad_transaction(&self) -> bool {
        matches!(
            self.0,
            Refusal::Static(_) | Refusal::Prefix(_) | Refusal::VerifyGas { .. } | Refusal::ClaimFails { .. } | Refusal::ProofVerifierNotProtocol { .. } | Refusal::ChainId { .. }
        )
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The latest state as the pool's rules read it.
struct Latest<'a>(&'a dyn StateProvider);

impl StateView for Latest<'_> {
    type Error = ProviderError;

    fn account(&self, address: Address) -> Result<AccountView, ProviderError> {
        Ok(self.0.basic_account(&address)?.map_or_else(AccountView::default, |account| AccountView {
            nonce: account.nonce,
            balance: account.balance,
            has_code: account.bytecode_hash.is_some_and(|hash| hash != KECCAK256_EMPTY),
            code_hash: account.bytecode_hash,
        }))
    }
}

/// reth's validator for the stock types and the frame rules for type `0x06`.
pub struct OstiaValidator<Client, Evm> {
    stock: EthTransactionValidator<Client, OstiaPooledTransaction, Evm>,
    settings: ChainSettings,
    max_tx_input_bytes: usize,
}

impl<Client, Evm> std::fmt::Debug for OstiaValidator<Client, Evm> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OstiaValidator").field("settings", &self.settings).field("max_tx_input_bytes", &self.max_tx_input_bytes).finish_non_exhaustive()
    }
}

impl<Client, Evm> OstiaValidator<Client, Evm> {
    pub const fn new(stock: EthTransactionValidator<Client, OstiaPooledTransaction, Evm>, settings: ChainSettings, max_tx_input_bytes: usize) -> Self {
        Self { stock, settings, max_tx_input_bytes }
    }
}

impl<Client, Evm> OstiaValidator<Client, Evm>
where
    Client: ChainSpecProvider<ChainSpec: EthChainSpec + EthereumHardforks> + StateProviderFactory + BlockReaderIdExt<Header = alloy_consensus::Header>,
    Evm: ConfigureEvm,
{
    /// A type `0x06` transaction through the frame rules, over the latest state and the latest block.
    fn validate_frame(&self, mut transaction: OstiaPooledTransaction) -> TransactionValidationOutcome<OstiaPooledTransaction> {
        let hash = *transaction.hash();
        let error = |e: ProviderError| TransactionValidationOutcome::Error(hash, Box::new(e));
        let OstiaTx::Frame(frame) = transaction.consensus_ref().into_inner().clone() else {
            unreachable!("only a type 0x06 transaction is validated here")
        };
        let state = match self.stock.client().latest() {
            Ok(state) => state,
            Err(e) => return error(e),
        };
        let header = match self.stock.client().latest_header() {
            Ok(Some(header)) => header,
            Ok(None) => return error(ProviderError::HeaderNotFound(alloy_eips::BlockHashOrNumber::Number(0))),
            Err(e) => return error(e),
        };
        let head = Head { timestamp: header.timestamp(), base_fee: header.base_fee_per_gas().unwrap_or_default(), gas_limit: header.gas_limit() };
        match frame_pool::admit(&frame, head, &self.settings, self.stock.chain_id(), self.max_tx_input_bytes, &Latest(state.as_ref())) {
            Ok(admission) => {
                // The pool compares a sender's balance with the cost of the sender's transactions, now and at each new head: the balance given is the sender's. A sender
                // that pays for itself costs `max_fee` and the value; a sponsored one costs its sender only the value (the sponsor's `max_fee` was checked above).
                if admission.prefix.payer != frame.sender() {
                    transaction.set_cost(Transaction::value(&frame));
                }
                TransactionValidationOutcome::Valid {
                    balance: admission.sender_balance,
                    state_nonce: admission.sender_nonce,
                    bytecode_hash: admission.sender_code_hash,
                    transaction: ValidTransaction::Valid(transaction),
                    // Ostia has no public mempool: nothing is announced to a peer.
                    propagate: false,
                    authorities: None,
                }
            }
            Err(AdmitError::Refused(refusal)) => TransactionValidationOutcome::Invalid(transaction, InvalidPoolTransactionError::Other(Box::new(FrameRefusal(refusal)))),
            Err(AdmitError::State(e)) => error(e),
        }
    }
}

impl<Client, Evm> TransactionValidator for OstiaValidator<Client, Evm>
where
    Client: ChainSpecProvider<ChainSpec: EthChainSpec + EthereumHardforks> + StateProviderFactory + BlockReaderIdExt<Header = alloy_consensus::Header>,
    Evm: ConfigureEvm<Primitives = crate::primitives::OstiaPrimitives>,
{
    type Transaction = OstiaPooledTransaction;
    type Block = OstiaBlock;

    async fn validate_transaction(&self, origin: TransactionOrigin, transaction: Self::Transaction) -> TransactionValidationOutcome<Self::Transaction> {
        if transaction.is_frame() {
            self.validate_frame(transaction)
        } else {
            self.stock.validate_transaction(origin, transaction).await
        }
    }

    async fn validate_transactions(
        &self,
        transactions: impl IntoIterator<Item = (TransactionOrigin, Self::Transaction), IntoIter: Send> + Send,
    ) -> Vec<TransactionValidationOutcome<Self::Transaction>> {
        let transactions: Vec<_> = transactions.into_iter().collect();
        if transactions.iter().all(|(_, tx)| !tx.is_frame()) {
            // The stock batch shares one state provider across the transactions.
            return self.stock.validate_transactions(transactions).await;
        }
        let mut outcomes = Vec::with_capacity(transactions.len());
        for (origin, transaction) in transactions {
            outcomes.push(self.validate_transaction(origin, transaction).await);
        }
        outcomes
    }

    fn on_new_head_block(&self, new_tip_block: &SealedBlock<Self::Block>) {
        self.stock.on_new_head_block(new_tip_block)
    }
}
