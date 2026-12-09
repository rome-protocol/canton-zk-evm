// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The node's `ConfigureEvm`: reth's `EthEvmConfig` for the node's primitives. reth's own is written for `EthPrimitives` and cannot be made generic from outside, so
//! this is its copy with the node's transaction, receipt and block types, and with the receipt builder of `receipt` here: a type `0x06` receipt takes the payer and the
//! frames' own results from the transaction result's extension.

use std::{any::Any, borrow::Cow, convert::Infallible, sync::Arc};

use alloy_consensus::{BlockHeader, EthereumReceipt, Header, TxType};
use alloy_eips::{eip4895::Withdrawal, eip7840::BlobParams};
use alloy_primitives::{Address, Bytes, B256, U256};
use evm2::{
    env::{BlockEnv, BlockEnvExt},
    EvmTypes, SpecId, TxResult,
};
use reth_chainspec::{ChainSpec, EthChainSpec, EthereumHardforks, Hardforks};
use alloy_eips::eip2718::Decodable2718;
use alloy_rpc_types_engine::ExecutionData;
use reth_evm::{ConfigureEngineEvm, ExecutableTxIterator, ExecutionCtxFor, ConfigureEvm, EvmEnvFor, NextBlockEnvAttributes, ReceiptBuilder, ReceiptBuilderCtx, SenderRecoveryCache};
use reth_evm_ethereum::{spec_id_by_timestamp_and_block_number, EthBlockAssembler, EthBlockExecutionCtx, EthBlockExecutorFactory, EthEvmEnv, EvmFactory};
use reth_primitives_traits::{SealedBlock, SealedHeader, SignedTransaction};
use reth_storage_errors::any::AnyError;

use crate::{
    frame_factory::FrameEvmFactory,
    exec::FrameTxExt,
    primitives::{OstiaBlock, OstiaPrimitives, OstiaTx, OstiaTxType},
    receipt::{FrameGasUsed, FramePayload, FrameReceipt, FrameReceiptItem, OstiaReceipt},
};

/// Builds the node's receipts from evm2's transaction results: the stock receipt for types 0 to 4, the EIP's own shape for type `0x06`.
#[derive(Debug, Clone, Copy, Default)]
pub struct OstiaReceiptBuilder;

impl ReceiptBuilder for OstiaReceiptBuilder {
    type Transaction = OstiaTx;
    type Receipt = OstiaReceipt;

    fn build_receipt<T: EvmTypes>(&self, ctx: ReceiptBuilderCtx<OstiaTxType, TxResult<T>>) -> OstiaReceipt {
        let ReceiptBuilderCtx { tx_type, result, cumulative_gas_used } = ctx;
        let ty = alloy_consensus::Typed2718::ty(&tx_type);
        if ty == ostia_frames::FRAME_TX_TYPE {
            let ext = (&result.ext as &dyn Any).downcast_ref::<FrameTxExt>().expect("the result of a frame transaction carries its frames");
            let frame_receipts = ext
                .frames
                .iter()
                .map(|f| FrameReceiptItem { status: f.status, gas_used: FrameGasUsed { execution: f.gas_used, state: 0 }, logs: f.logs.clone() })
                .collect();
            return OstiaReceipt::Frame(FrameReceipt::new(FramePayload { cumulative_gas_used, payer: ext.payer, frame_receipts }));
        }
        OstiaReceipt::Eth(EthereumReceipt {
            tx_type: TxType::try_from(ty).expect("a transaction type of Ethereum's"),
            success: result.status,
            cumulative_gas_used,
            logs: result.logs,
        })
    }
}

/// The node's EVM configuration.
#[derive(Debug, Clone)]
pub struct OstiaEvmConfig<C = ChainSpec> {
    pub executor_factory: EthBlockExecutorFactory<OstiaReceiptBuilder, C, FrameEvmFactory>,
    pub block_assembler: EthBlockAssembler<C>,
    pub sender_recovery_cache: Option<SenderRecoveryCache>,
}

impl<C> OstiaEvmConfig<C> {
    pub fn new(chain_spec: Arc<C>, factory: FrameEvmFactory) -> Self {
        Self {
            block_assembler: EthBlockAssembler::new(chain_spec.clone()),
            sender_recovery_cache: None,
            executor_factory: EthBlockExecutorFactory::new_with_receipt_builder(OstiaReceiptBuilder, chain_spec, factory),
        }
    }

    pub const fn chain_spec(&self) -> &Arc<C> {
        self.executor_factory.chain_spec()
    }

    pub fn with_sender_recovery_cache(mut self, cache: SenderRecoveryCache) -> Self {
        self.sender_recovery_cache = Some(cache);
        self
    }

    fn evm_env_from_base_spec(&self, spec: SpecId, block: BlockEnv, blob_params: Option<BlobParams>) -> EthEvmEnv<<FrameEvmFactory as EvmFactory>::Types>
    where
        C: EthChainSpec,
    {
        let factory = self.executor_factory.evm_factory();
        let mut version = factory.version(spec, self.chain_spec().chain_id());
        if let Some(blob_params) = blob_params {
            version.max_blobs_per_tx = blob_params.max_blobs_per_tx as usize;
        }
        EthEvmEnv::new_with_version(factory.spec_id(spec), factory.block_env(block), version)
    }
}

fn blob_basefee(excess_blob_gas: Option<u64>, blob_params: Option<BlobParams>) -> U256 {
    excess_blob_gas.zip(blob_params).map(|(excess, params)| U256::from(params.calc_blob_fee(excess))).unwrap_or_default()
}

/// The block environment of a header.
pub fn block_env_with_blob_params<H: BlockHeader>(header: &H, blob_params: Option<BlobParams>) -> BlockEnv {
    BlockEnvExt {
        number: U256::from(header.number()),
        beneficiary: header.beneficiary(),
        timestamp: U256::from(header.timestamp()),
        gas_limit: U256::from(header.gas_limit()),
        basefee: U256::from(header.base_fee_per_gas().unwrap_or_default()),
        difficulty: header.difficulty(),
        prevrandao: header.mix_hash().map(|hash| U256::from_be_bytes(hash.0)).unwrap_or_default(),
        blob_basefee: blob_basefee(header.excess_blob_gas(), blob_params),
        slot_num: U256::from(header.slot_number().unwrap_or_default()),
        ext: (),
        _non_exhaustive: (),
    }
}

impl<C> ConfigureEvm for OstiaEvmConfig<C>
where
    C: EthChainSpec<Header = Header> + EthereumHardforks + Hardforks + 'static,
{
    type Primitives = OstiaPrimitives;
    type Error = Infallible;
    type NextBlockEnvCtx = NextBlockEnvAttributes;
    type BlockExecutorFactory = EthBlockExecutorFactory<OstiaReceiptBuilder, C, FrameEvmFactory>;
    type BlockAssembler = EthBlockAssembler<C>;

    fn block_executor_factory(&self) -> &Self::BlockExecutorFactory {
        &self.executor_factory
    }

    fn block_assembler(&self) -> &Self::BlockAssembler {
        &self.block_assembler
    }

    fn evm_env(&self, header: &Header) -> Result<EvmEnvFor<Self>, Self::Error> {
        let spec = spec_id_by_timestamp_and_block_number(self.chain_spec().as_ref(), header.timestamp, header.number);
        let blob_params = self.chain_spec().as_ref().blob_params_at_timestamp(header.timestamp);
        Ok(self.evm_env_from_base_spec(spec, block_env_with_blob_params(header, blob_params), blob_params))
    }

    fn next_evm_env(&self, parent: &Header, attributes: &NextBlockEnvAttributes) -> Result<EvmEnvFor<Self>, Self::Error> {
        let base_fee = self.chain_spec().as_ref().next_block_base_fee(parent, attributes.timestamp).unwrap_or_default();
        let blob_params = self.chain_spec().as_ref().blob_params_at_timestamp(attributes.timestamp);
        let header = Header {
            beneficiary: attributes.suggested_fee_recipient,
            timestamp: attributes.timestamp,
            number: parent.number + 1,
            gas_limit: attributes.gas_limit,
            base_fee_per_gas: Some(base_fee),
            mix_hash: attributes.prev_randao,
            slot_number: attributes.slot_number,
            excess_blob_gas: parent.maybe_next_block_excess_blob_gas(blob_params).or_else(|| blob_params.map(|_| 0)),
            ..Default::default()
        };
        let spec = spec_id_by_timestamp_and_block_number(self.chain_spec().as_ref(), header.timestamp, header.number);
        Ok(self.evm_env_from_base_spec(spec, block_env_with_blob_params(&header, blob_params), blob_params))
    }

    fn context_for_block<'a>(&self, block: &'a SealedBlock<OstiaBlock>) -> Result<EthBlockExecutionCtx<'a>, Self::Error>
    where
        Self: 'a,
    {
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

    fn context_for_next_block(&self, parent: &SealedHeader, attributes: Self::NextBlockEnvCtx) -> Result<EthBlockExecutionCtx<'_>, Self::Error> {
        Ok(EthBlockExecutionCtx {
            tx_count_hint: None,
            parent_hash: parent.hash(),
            parent_beacon_block_root: attributes.parent_beacon_block_root,
            ommers: &[],
            withdrawals: attributes.withdrawals.map(|w| Cow::Owned(w.into_inner())),
            extra_data: attributes.extra_data,
            slot_number: attributes.slot_number,
        })
    }
}

/// The block environment of an Engine API payload.
fn payload_block_env(payload: &ExecutionData, spec: SpecId, blob_params: Option<BlobParams>) -> BlockEnv {
    let payload = &payload.payload;
    BlockEnvExt {
        number: U256::from(payload.block_number()),
        beneficiary: payload.fee_recipient(),
        timestamp: U256::from(payload.timestamp()),
        gas_limit: U256::from(payload.gas_limit()),
        basefee: U256::from(payload.saturated_base_fee_per_gas()),
        difficulty: if spec >= SpecId::MERGE { U256::ZERO } else { U256::from_be_bytes(payload.as_v1().prev_randao.0) },
        prevrandao: U256::from_be_bytes(payload.as_v1().prev_randao.0),
        blob_basefee: blob_basefee(payload.excess_blob_gas(), blob_params),
        slot_num: U256::from(payload.as_v4().map(|v4| v4.slot_number).unwrap_or_default()),
        ext: (),
        _non_exhaustive: (),
    }
}

impl<C> ConfigureEngineEvm<ExecutionData> for OstiaEvmConfig<C>
where
    C: EthChainSpec<Header = Header> + EthereumHardforks + Hardforks + 'static,
{
    fn evm_env_for_payload(&self, payload: &ExecutionData) -> Result<EvmEnvFor<Self>, Self::Error> {
        let spec = spec_id_by_timestamp_and_block_number(self.chain_spec().as_ref(), payload.payload.timestamp(), payload.payload.block_number());
        let blob_params = self.chain_spec().as_ref().blob_params_at_timestamp(payload.payload.timestamp());
        Ok(self.evm_env_from_base_spec(spec, payload_block_env(payload, spec, blob_params), blob_params))
    }

    fn context_for_payload<'a>(&self, payload: &'a ExecutionData) -> Result<ExecutionCtxFor<'a, Self>, Self::Error> {
        Ok(EthBlockExecutionCtx {
            tx_count_hint: Some(payload.payload.transactions().len()),
            parent_hash: payload.parent_hash(),
            parent_beacon_block_root: payload.sidecar.parent_beacon_block_root(),
            ommers: &[],
            withdrawals: payload.payload.withdrawals().map(|w| Cow::Borrowed(w.as_slice())),
            extra_data: payload.payload.as_v1().extra_data.clone(),
            slot_number: payload.payload.as_v4().map(|v4| v4.slot_number),
        })
    }

    fn tx_iterator_for_payload(&self, payload: &ExecutionData) -> Result<impl ExecutableTxIterator<Self>, Self::Error> {
        let txs = payload.payload.transactions().clone();
        let sender_recovery_cache = self.sender_recovery_cache.clone();
        let convert = move |tx: Bytes| {
            let tx = OstiaTx::decode_2718_exact(tx.as_ref()).map_err(AnyError::new)?;
            let signer = if let Some(cache) = &sender_recovery_cache { cache.recover(&tx) } else { tx.try_recover() }.map_err(AnyError::new)?;
            Ok::<_, AnyError>(tx.with_signer(signer))
        };
        Ok((txs, convert))
    }
}

#[allow(unused)]
fn _types(_: Address, _: Bytes, _: B256, _: Withdrawal) {}
