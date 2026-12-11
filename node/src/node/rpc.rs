// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The node's RPC types over [`OstiaPrimitives`]: a transaction of type `0x06` is shown by its fields (no `v`, `r`, `s`), and its receipt by `payer` and the frames' own
//! receipts, with a status of 1 when no frame failed (the payload has none). Everything for types 0 to 4 is reth's own.

use crate::{
    config::OstiaEvmConfig,
    exec::OstiaEnvelope,
    primitives::{OstiaPrimitives, OstiaTx},
    receipt::{FrameGasUsed, FrameReceipt, OstiaReceipt},
};
use alloy_consensus::{Eip658Value, ReceiptEnvelope, Transaction as _, TxReceipt, Typed2718};
use alloy_primitives::{Address, Bloom, B256};
use alloy_rpc_types_eth::{Log, Transaction, TransactionReceipt, TransactionRequest};
use reth_chainspec::ChainSpec;
use reth_primitives_traits::TransactionMeta;
use reth_rpc_convert::{
    transaction::{EthTxEnvError, RpcTxConverter, SimTxConverter, TryIntoTxEnv, TxEnvConverter},
    RpcConverter, RpcTypes,
};
use reth_rpc_eth_types::{receipt::EthReceiptConverter, EthApiError};
use reth_tasks as _;
use std::sync::Arc;

/// The RPC types of the node.
#[derive(Debug, Clone, Copy, Default)]
pub struct OstiaNetwork;

impl RpcTypes for OstiaNetwork {
    type Header = alloy_rpc_types_eth::Header;
    type Receipt = TransactionReceipt<OstiaRpcReceipt>;
    type Log = Log;
    type TransactionResponse = Transaction<OstiaTx>;
    type TransactionRequest = TransactionRequest;
}

/// One frame's receipt as the RPC shows it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpcFrameReceipt {
    #[serde(with = "alloy_serde::quantity")]
    pub status: u8,
    pub gas_used: RpcFrameGasUsed,
    pub logs: Vec<Log>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RpcFrameGasUsed {
    #[serde(with = "alloy_serde::quantity")]
    pub execution: u64,
    #[serde(with = "alloy_serde::quantity")]
    pub state: u64,
}

impl From<FrameGasUsed> for RpcFrameGasUsed {
    fn from(g: FrameGasUsed) -> Self {
        Self { execution: g.execution, state: g.state }
    }
}

/// A type `0x06` receipt as the RPC shows it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpcFrameReceiptEnvelope {
    #[serde(rename = "type", with = "alloy_serde::quantity")]
    pub ty: u8,
    #[serde(with = "alloy_serde::quantity")]
    pub status: u8,
    #[serde(with = "alloy_serde::quantity")]
    pub cumulative_gas_used: u64,
    pub logs_bloom: Bloom,
    pub logs: Vec<Log>,
    pub payer: Address,
    pub frame_receipts: Vec<RpcFrameReceipt>,
}

/// The receipt of the RPC: a stock one, or a type `0x06` one.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum OstiaRpcReceipt {
    Frame(RpcFrameReceiptEnvelope),
    Eth(ReceiptEnvelope<Log>),
}

impl Typed2718 for OstiaRpcReceipt {
    fn ty(&self) -> u8 {
        match self {
            Self::Frame(f) => f.ty,
            Self::Eth(r) => u8::from(r.tx_type()),
        }
    }
}

impl TxReceipt for OstiaRpcReceipt {
    type Log = Log;

    fn status_or_post_state(&self) -> Eip658Value {
        match self {
            Self::Frame(f) => Eip658Value::Eip658(f.status == 1),
            Self::Eth(r) => r.status_or_post_state(),
        }
    }

    fn status(&self) -> bool {
        match self {
            Self::Frame(f) => f.status == 1,
            Self::Eth(r) => r.status(),
        }
    }

    fn bloom(&self) -> Bloom {
        match self {
            Self::Frame(f) => f.logs_bloom,
            Self::Eth(r) => r.bloom(),
        }
    }

    fn cumulative_gas_used(&self) -> u64 {
        match self {
            Self::Frame(f) => f.cumulative_gas_used,
            Self::Eth(r) => r.cumulative_gas_used(),
        }
    }

    fn logs(&self) -> &[Log] {
        match self {
            Self::Frame(f) => &f.logs,
            Self::Eth(r) => r.logs(),
        }
    }
}

/// The RPC receipt of a primitive one: the logs get their block and transaction.
pub fn rpc_receipt(receipt: OstiaReceipt, next_log_index: usize, meta: TransactionMeta) -> OstiaRpcReceipt {
    let mut log_index = next_log_index;
    let mut rpc_log = |log: alloy_primitives::Log| {
        let idx = log_index;
        log_index += 1;
        Log {
            inner: log,
            block_hash: Some(meta.block_hash),
            block_number: Some(meta.block_number),
            block_timestamp: Some(meta.timestamp),
            transaction_hash: Some(meta.tx_hash),
            transaction_index: Some(meta.index),
            log_index: Some(idx as u64),
            removed: false,
        }
    };
    match receipt {
        OstiaReceipt::Eth(r) => OstiaRpcReceipt::Eth(r.map_logs(rpc_log).into()),
        OstiaReceipt::Frame(f) => rpc_frame_receipt(&f, &mut rpc_log),
    }
}

fn rpc_frame_receipt(f: &FrameReceipt, rpc_log: &mut impl FnMut(alloy_primitives::Log) -> Log) -> OstiaRpcReceipt {
    let payload = f.payload();
    let frame_receipts: Vec<RpcFrameReceipt> = payload
        .frame_receipts
        .iter()
        .map(|item| RpcFrameReceipt { status: item.status, gas_used: item.gas_used.into(), logs: item.logs.iter().cloned().map(&mut *rpc_log).collect() })
        .collect();
    let logs: Vec<Log> = frame_receipts.iter().flat_map(|r| r.logs.iter().cloned()).collect();
    let logs_bloom = alloy_primitives::logs_bloom(logs.iter().map(|l| &l.inner));
    OstiaRpcReceipt::Frame(RpcFrameReceiptEnvelope {
        ty: ostia_frames::FRAME_TX_TYPE,
        status: u8::from(f.all_succeeded()),
        cumulative_gas_used: payload.cumulative_gas_used,
        logs_bloom,
        logs,
        payer: payload.payer,
        frame_receipts,
    })
}

/// The converter from the node's primitives to the RPC's types.
pub type OstiaRpcConverter = RpcConverter<
    OstiaNetwork,
    OstiaEvmConfig<ChainSpec>,
    EthReceiptConverter<ChainSpec, fn(OstiaReceipt, usize, TransactionMeta) -> OstiaRpcReceipt>,
    (),
    (),
    OstiaSimTx,
    OstiaRpcTxConverter,
    OstiaTxEnvConverter,
>;

/// The converter of a chain.
pub fn rpc_converter(chain_spec: Arc<ChainSpec>) -> OstiaRpcConverter {
    let receipts = EthReceiptConverter::new(chain_spec).with_builder(rpc_receipt as fn(OstiaReceipt, usize, TransactionMeta) -> OstiaRpcReceipt);
    RpcConverter::<OstiaNetwork, OstiaEvmConfig<ChainSpec>, _>::new(receipts).with_sim_tx_converter(OstiaSimTx).with_rpc_tx_converter(OstiaRpcTxConverter).with_tx_env_converter(OstiaTxEnvConverter)
}

/// The transaction a simulation request names: types 0 to 4 only (a frame transaction is not made from a request).
#[derive(Clone, Copy, Debug, Default)]
pub struct OstiaSimTx;

impl SimTxConverter<TransactionRequest, OstiaTx> for OstiaSimTx {
    type Err = EthApiError;

    fn convert_sim_tx(&self, tx_req: TransactionRequest) -> Result<OstiaTx, Self::Err> {
        use reth_rpc_traits::TryIntoSimTx;
        let tx: alloy_consensus::EthereumTxEnvelope<alloy_consensus::TxEip4844> =
            tx_req.try_into_sim_tx().map_err(|e| EthApiError::InvalidParams(format!("{e:?}")))?;
        Ok(OstiaTx::Eth(tx))
    }
}

/// A transaction of the node as the RPC shows it.
#[derive(Clone, Copy, Debug, Default)]
pub struct OstiaRpcTxConverter;

impl RpcTxConverter<OstiaTx, Transaction<OstiaTx>, alloy_rpc_types_eth::TransactionInfo> for OstiaRpcTxConverter {
    type Err = EthApiError;

    fn convert_rpc_tx(&self, tx: OstiaTx, signer: Address, info: alloy_rpc_types_eth::TransactionInfo) -> Result<Transaction<OstiaTx>, Self::Err> {
        let alloy_rpc_types_eth::TransactionInfo { block_hash, block_number, index: transaction_index, base_fee, block_timestamp, .. } = info;
        let effective_gas_price = base_fee.map(|base_fee| tx.effective_gas_price(Some(base_fee))).unwrap_or_else(|| tx.max_fee_per_gas());
        Ok(Transaction { inner: alloy_consensus::transaction::Recovered::new_unchecked(tx, signer), block_hash, block_number, block_timestamp, transaction_index, effective_gas_price: Some(effective_gas_price) })
    }
}

/// The EVM's transaction of an `eth_call` request: always a type 0 to 4 one.
#[derive(Clone, Copy, Debug, Default)]
pub struct OstiaTxEnvConverter;

impl TxEnvConverter<TransactionRequest, OstiaEvmConfig<ChainSpec>> for OstiaTxEnvConverter {
    type Error = EthApiError;

    fn convert_tx_env(&self, tx_req: TransactionRequest, evm_env: &reth_evm::EvmEnvFor<OstiaEvmConfig<ChainSpec>>) -> Result<reth_evm::TxEnvFor<OstiaEvmConfig<ChainSpec>>, Self::Error> {
        let env: evm2::ethereum::RecoveredTxEnvelope = <TransactionRequest as TryIntoTxEnv<_, _>>::try_into_tx_env(tx_req, evm_env).map_err(|e: EthTxEnvError| EthApiError::InvalidParams(e.to_string()))?;
        let (tx, signer) = env.into_parts();
        Ok(alloy_consensus::transaction::Recovered::new_unchecked(OstiaEnvelope::Eth(tx), signer))
    }
}

#[allow(unused)]
fn _types(_: B256, _: OstiaPrimitives) {}

impl reth_rpc_traits::SignableTxRequest<OstiaTx> for TransactionRequest {
    async fn try_build_and_sign(self, signer: impl alloy_network::TxSigner<alloy_primitives::Signature> + Send) -> Result<OstiaTx, reth_rpc_traits::SignTxRequestError> {
        <TransactionRequest as reth_rpc_traits::SignableTxRequest<alloy_consensus::EthereumTxEnvelope<alloy_consensus::TxEip4844>>>::try_build_and_sign(self, signer)
            .await
            .map(OstiaTx::Eth)
    }
}
