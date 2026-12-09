//! The guest's block executor: Ethereum's, with a transaction of type `0x06` run through the frame loop and its receipt in
//! the EIP's own shape.
//!
//! canton-zk-evm change (new file). A copy in structure of `alloy-evm`'s `EthBlockExecutor` (the system calls at the
//! start of a block, the requests, the withdrawals and the balance increments at its end are its code's own, through the same
//! functions), with the two places that differ: a type `0x06` transaction goes to `OstiaEvm::transact_frame_tx`, which also
//! decides whether it fits what is left of the block's gas (`fits_block`), and its receipt is the frame receipt.

use std::{borrow::Cow, cmp::min};

use alloy_consensus::{Transaction, TxType};
use alloy_evm::{
    block::{
        state_changes::{balance_increment_state, post_block_balance_increments},
        BlockExecutionError, BlockExecutionResult, BlockExecutor, BlockExecutorFactory, BlockValidationError, ExecutableTx,
        GasOutput, OnStateHook, StateChangePostBlockSource, StateChangeSource, StateDB, SystemCaller, TxResult,
    },
    eth::{dao_fork, eip6110, spec::EthExecutorSpec, EthBlockExecutionCtx},
    Evm, EvmFactory, RecoveredTx,
};
use alloy_eips::{eip7685::Requests, Encodable2718};
use alloy_hardforks::EthereumHardfork;
use reth_ethereum_primitives::Receipt as EthReceipt;
use revm::{
    context::Block,
    context_interface::result::{HaltReason, ResultAndState},
    database::DatabaseCommitExt,
    Inspector,
};

use super::{
    evm::OstiaEvm,
    factory::OstiaGuestFactory,
    ops::OstiaCtx,
    receipt::OstiaReceipt,
    run::FrameOutcome,
    tx::OstiaTx,
};

/// What a transaction left, before it is committed.
#[derive(Debug)]
pub enum OstiaTxResult {
    /// Types 0 to 4.
    Eth {
        /// The result and the state changes.
        result: ResultAndState<HaltReason>,
        /// Blob gas used.
        blob_gas_used: u64,
        /// The type.
        tx_type: TxType,
    },
    /// Type `0x06`.
    Frame(Box<FrameOutcome>),
}

impl TxResult for OstiaTxResult {
    type HaltReason = HaltReason;

    fn result(&self) -> &ResultAndState<HaltReason> {
        match self {
            Self::Eth { result, .. } => result,
            Self::Frame(o) => &o.result,
        }
    }

    fn into_result(self) -> ResultAndState<HaltReason> {
        match self {
            Self::Eth { result, .. } => result,
            Self::Frame(o) => o.result,
        }
    }
}

/// The block executor.
#[expect(missing_debug_implementations)]
pub struct OstiaBlockExecutor<'a, DB: StateDB, I, Spec> {
    spec: Spec,
    ctx: EthBlockExecutionCtx<'a>,
    evm: OstiaEvm<DB, I>,
    system_caller: SystemCaller<Spec>,
    receipts: Vec<OstiaReceipt>,
    cumulative_tx_gas_used: u64,
    blob_gas_used: u64,
}

impl<'a, DB: StateDB, I, Spec: Clone> OstiaBlockExecutor<'a, DB, I, Spec> {
    /// A new executor.
    pub fn new(evm: OstiaEvm<DB, I>, ctx: EthBlockExecutionCtx<'a>, spec: Spec) -> Self {
        let n = ctx.tx_count_hint.unwrap_or_default();
        Self {
            evm,
            ctx,
            receipts: Vec::with_capacity(n),
            cumulative_tx_gas_used: 0,
            blob_gas_used: 0,
            system_caller: SystemCaller::new(spec.clone()),
            spec,
        }
    }
}

impl<DB, I, Spec> BlockExecutor for OstiaBlockExecutor<'_, DB, I, Spec>
where
    DB: StateDB,
    I: Inspector<OstiaCtx<DB>>,
    Spec: EthExecutorSpec,
{
    type Transaction = OstiaTx;
    type Receipt = OstiaReceipt;
    type Evm = OstiaEvm<DB, I>;
    type Result = OstiaTxResult;

    fn apply_pre_execution_changes(&mut self) -> Result<(), BlockExecutionError> {
        self.system_caller.apply_blockhashes_contract_call(self.ctx.parent_hash, &mut self.evm)?;
        self.system_caller.apply_beacon_root_contract_call(self.ctx.parent_beacon_block_root, &mut self.evm)?;
        Ok(())
    }

    fn execute_transaction_without_commit(&mut self, tx: impl ExecutableTx<Self>) -> Result<Self::Result, BlockExecutionError> {
        let (tx_env, recovered) = tx.into_parts();
        let (tx, signer) = (recovered.tx(), *recovered.signer());
        match tx {
            OstiaTx::Eth(t) => {
                // The sum of the transaction's gas limit and the gas used before it must be no greater than the block's gas limit.
                let block_available_gas = self.evm.block().gas_limit() - self.cumulative_tx_gas_used;
                let mut max_tx_gas_usage = t.gas_limit();
                if let Some(cap) = self.evm.cfg_env().tx_gas_limit_cap {
                    max_tx_gas_usage = min(max_tx_gas_usage, cap);
                }
                if max_tx_gas_usage > block_available_gas {
                    return Err(BlockValidationError::TransactionGasLimitMoreThanAvailableBlockGas {
                        transaction_gas_limit: t.gas_limit(),
                        block_available_gas,
                    }
                    .into());
                }
                let result = self.evm.transact(tx_env).map_err(|err| BlockExecutionError::evm(err, tx.trie_hash()))?;
                Ok(OstiaTxResult::Eth { result, blob_gas_used: t.blob_gas_used().unwrap_or_default(), tx_type: t.tx_type() })
            }
            OstiaTx::Frame(f) => {
                let outcome = self
                    .evm
                    .transact_frame_tx(f, signer, self.cumulative_tx_gas_used)
                    .map_err(|err| BlockExecutionError::evm(err, tx.trie_hash()))?;
                Ok(OstiaTxResult::Frame(Box::new(outcome)))
            }
        }
    }

    fn commit_transaction(&mut self, output: Self::Result) -> Result<GasOutput, BlockExecutionError> {
        let (state, gas_used) = match output {
            OstiaTxResult::Eth { result: ResultAndState { result, state }, blob_gas_used, tx_type } => {
                self.system_caller.on_state(StateChangeSource::Transaction(self.receipts.len()), &state);
                let gas_used = result.gas().tx_gas_used();
                self.cumulative_tx_gas_used += gas_used;
                if self.spec.is_cancun_active_at_timestamp(self.evm.block().timestamp().saturating_to()) {
                    self.blob_gas_used = self.blob_gas_used.saturating_add(blob_gas_used);
                }
                self.receipts.push(OstiaReceipt::Eth(EthReceipt {
                    tx_type,
                    success: result.is_success(),
                    cumulative_gas_used: self.cumulative_tx_gas_used,
                    logs: result.into_logs(),
                }));
                (state, gas_used)
            }
            OstiaTxResult::Frame(outcome) => {
                let FrameOutcome { result: ResultAndState { state, .. }, mut receipt, gas_used } = *outcome;
                self.system_caller.on_state(StateChangeSource::Transaction(self.receipts.len()), &state);
                // The block counts what the payer is charged (Osaka's rule, not the figure before the refund).
                self.cumulative_tx_gas_used += gas_used;
                receipt.cumulative_gas_used = self.cumulative_tx_gas_used;
                self.receipts.push(OstiaReceipt::Frame(receipt));
                (state, gas_used)
            }
        };
        self.evm.db_mut().commit(state);
        Ok(GasOutput::new(gas_used))
    }

    fn finish(mut self) -> Result<(Self::Evm, BlockExecutionResult<OstiaReceipt>), BlockExecutionError> {
        let requests = if self.spec.is_prague_active_at_timestamp(self.evm.block().timestamp().saturating_to()) {
            // Collect all EIP-6110 deposits, from the logs of every receipt, a frame transaction's included.
            let deposit_requests = eip6110::parse_deposits_from_receipts(&self.spec, &self.receipts)?;
            let mut requests = Requests::default();
            if !deposit_requests.is_empty() {
                requests.push_request_with_type(eip6110::DEPOSIT_REQUEST_TYPE, deposit_requests);
            }
            self.system_caller.append_post_execution_changes(&mut self.evm, &mut requests)?;
            requests
        } else {
            Requests::default()
        };

        let mut balance_increments =
            post_block_balance_increments(&self.spec, self.evm.block(), self.ctx.ommers, self.ctx.withdrawals.as_deref());

        // Irregular state change at Ethereum DAO hardfork.
        if self.spec.ethereum_fork_activation(EthereumHardfork::Dao).transitions_at_block(self.evm.block().number().saturating_to()) {
            let drained_balance: u128 = self
                .evm
                .db_mut()
                .drain_balances(dao_fork::DAO_HARDFORK_ACCOUNTS)
                .map_err(|_| BlockValidationError::IncrementBalanceFailed)?
                .into_iter()
                .sum();
            *balance_increments.entry(dao_fork::DAO_HARDFORK_BENEFICIARY).or_default() += drained_balance;
        }
        self.evm.db_mut().increment_balances(balance_increments.clone()).map_err(|_| BlockValidationError::IncrementBalanceFailed)?;

        // Call the state hook with the changes due to balance increments.
        self.system_caller.try_on_state_with(|| {
            balance_increment_state(&balance_increments, self.evm.db_mut()).map(|state| {
                (StateChangeSource::PostBlock(StateChangePostBlockSource::BalanceIncrements), Cow::Owned(state))
            })
        })?;

        let gas_used = self.cumulative_tx_gas_used;
        Ok((
            self.evm,
            BlockExecutionResult { receipts: self.receipts, requests, gas_used, blob_gas_used: self.blob_gas_used },
        ))
    }

    fn set_state_hook(&mut self, hook: Option<Box<dyn OnStateHook>>) {
        self.system_caller.with_state_hook(hook);
    }

    fn evm_mut(&mut self) -> &mut Self::Evm {
        &mut self.evm
    }

    fn evm(&self) -> &Self::Evm {
        &self.evm
    }

    fn receipts(&self) -> &[Self::Receipt] {
        &self.receipts
    }
}

/// The block executor factory.
#[derive(Debug, Clone)]
pub struct OstiaExecutorFactory<Spec> {
    spec: Spec,
    evm_factory: OstiaGuestFactory,
}

impl<Spec> OstiaExecutorFactory<Spec> {
    /// A new factory.
    pub const fn new(spec: Spec, evm_factory: OstiaGuestFactory) -> Self {
        Self { spec, evm_factory }
    }

    /// The chain spec.
    pub const fn spec(&self) -> &Spec {
        &self.spec
    }
}

impl<Spec> BlockExecutorFactory for OstiaExecutorFactory<Spec>
where
    Spec: EthExecutorSpec + 'static,
    Self: 'static,
{
    type EvmFactory = OstiaGuestFactory;
    type ExecutionCtx<'a> = EthBlockExecutionCtx<'a>;
    type Transaction = OstiaTx;
    type Receipt = OstiaReceipt;

    fn evm_factory(&self) -> &Self::EvmFactory {
        &self.evm_factory
    }

    fn create_executor<'a, DB, I>(
        &'a self,
        evm: <OstiaGuestFactory as EvmFactory>::Evm<DB, I>,
        ctx: Self::ExecutionCtx<'a>,
    ) -> impl alloy_evm::block::BlockExecutorFor<'a, Self, DB, I>
    where
        DB: StateDB + 'a,
        I: Inspector<<OstiaGuestFactory as EvmFactory>::Context<DB>> + 'a,
    {
        OstiaBlockExecutor::new(evm, ctx, &self.spec)
    }
}
