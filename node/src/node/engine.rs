// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The node's engine types over [`OstiaPrimitives`]: the built payload, the payload types, the envelopes of the Engine API and the validator that turns an
//! `ExecutionData` into the node's block (a transaction of type `0x06` in it is decoded by the envelope's own decoder). reth's own (`reth-ethereum-engine-primitives`)
//! are written for its stock block, so this is their copy for ours; a block's blob sidecars ride with the built payload, as reth's do.

use crate::primitives::{OstiaBlock, OstiaPrimitives};
use alloy_eips::eip7685::Requests;
use alloy_primitives::{Bytes, U256};
use alloy_rpc_types_engine::{
    BlobsBundleV1, BlobsBundleV2, CancunPayloadFields, ExecutionData, ExecutionPayload, ExecutionPayloadEnvelopeV2, ExecutionPayloadEnvelopeV3,
    ExecutionPayloadEnvelopeV4, ExecutionPayloadEnvelopeV5, ExecutionPayloadEnvelopeV6, ExecutionPayloadFieldV2, ExecutionPayloadSidecar, ExecutionPayloadV1,
    ExecutionPayloadV3, ExecutionPayloadV4, PayloadAttributes, PraguePayloadFields,
};
use reth_chainspec::{EthChainSpec, EthereumHardforks};
use reth_payload_builder::BlobSidecars;
use reth_engine_primitives::{EngineApiValidator, EngineTypes, PayloadValidator};
use reth_ethereum_payload_builder::EthereumExecutionPayloadValidator;
use reth_payload_primitives::{
    validate_execution_requests, validate_version_specific_fields, BuiltPayload, EngineApiMessageVersion, EngineObjectValidationError, NewPayloadError,
    PayloadOrAttributes, PayloadTypes,
};
use reth_primitives_traits::{BlockBody as _, RecoveredBlock, SealedBlock};
use std::sync::Arc;

/// A built block with its fees, requests and block access list.
#[derive(Debug, Clone)]
pub struct OstiaBuiltPayload {
    block: Arc<RecoveredBlock<OstiaBlock>>,
    fees: U256,
    requests: Option<Requests>,
    block_access_list: Option<Bytes>,
    sidecars: BlobSidecars,
}

impl OstiaBuiltPayload {
    pub const fn new(block: Arc<RecoveredBlock<OstiaBlock>>, fees: U256, requests: Option<Requests>, block_access_list: Option<Bytes>) -> Self {
        Self { block, fees, requests, block_access_list, sidecars: BlobSidecars::Empty }
    }

    /// Sets the blob sidecars of the block's blob transactions (the blobs bundle of the envelopes).
    pub fn with_sidecars(mut self, sidecars: impl Into<BlobSidecars>) -> Self {
        self.sidecars = sidecars.into();
        self
    }

    /// The built block with its senders.
    pub fn into_block_arc(self) -> Arc<RecoveredBlock<OstiaBlock>> {
        self.block
    }

    fn into_block(self) -> (alloy_primitives::B256, OstiaBlock) {
        let hash = self.block.hash();
        (hash, Arc::unwrap_or_clone(self.block).into_block())
    }

    fn into_execution_data(self) -> ExecutionData {
        let Self { block, requests, block_access_list, .. } = self;
        let hash = block.hash();
        let block = Arc::unwrap_or_clone(block).into_block();
        let (payload, sidecar) = ExecutionPayload::from_block_unchecked_with_extras(hash, &block, block_access_list);
        let sidecar = match (requests, block.header.parent_beacon_block_root) {
            (Some(requests), Some(root)) => ExecutionPayloadSidecar::v4(
                CancunPayloadFields { parent_beacon_block_root: root, versioned_hashes: block.body.blob_versioned_hashes_iter().copied().collect() },
                PraguePayloadFields::new(requests),
            ),
            _ => sidecar,
        };
        ExecutionData::new(payload, sidecar)
    }
}

impl BuiltPayload for OstiaBuiltPayload {
    type Primitives = OstiaPrimitives;

    fn block(&self) -> &SealedBlock<OstiaBlock> {
        self.block.sealed_block()
    }

    fn fees(&self) -> U256 {
        self.fees
    }

    fn block_access_list(&self) -> Option<&Bytes> {
        self.block_access_list.as_ref()
    }

    fn requests(&self) -> Option<Requests> {
        self.requests.clone()
    }
}

/// A built payload that cannot be given in the shape asked for.
#[derive(Debug, thiserror::Error)]
pub enum PayloadConversionError {
    #[error("missing block access list")]
    MissingBlockAccessList,
    #[error("the payload holds EIP-7594 sidecars, which the envelope of this version cannot carry")]
    UnexpectedEip7594Sidecars,
    #[error("the payload holds EIP-4844 sidecars, which the envelope of this version cannot carry")]
    UnexpectedEip4844Sidecars,
}

fn bundle_v1(sidecars: BlobSidecars) -> Result<BlobsBundleV1, PayloadConversionError> {
    match sidecars {
        BlobSidecars::Empty => Ok(BlobsBundleV1::empty()),
        BlobSidecars::Eip4844(sidecars) => Ok(BlobsBundleV1::from(sidecars)),
        BlobSidecars::Eip7594(_) => Err(PayloadConversionError::UnexpectedEip7594Sidecars),
    }
}

fn bundle_v2(sidecars: BlobSidecars) -> Result<BlobsBundleV2, PayloadConversionError> {
    match sidecars {
        BlobSidecars::Empty => Ok(BlobsBundleV2::empty()),
        BlobSidecars::Eip7594(sidecars) => Ok(BlobsBundleV2::from(sidecars)),
        BlobSidecars::Eip4844(_) => Err(PayloadConversionError::UnexpectedEip4844Sidecars),
    }
}

impl From<OstiaBuiltPayload> for ExecutionPayloadV1 {
    fn from(value: OstiaBuiltPayload) -> Self {
        let (hash, block) = value.into_block();
        Self::from_block_unchecked(hash, &block)
    }
}

impl From<OstiaBuiltPayload> for ExecutionPayloadEnvelopeV2 {
    fn from(value: OstiaBuiltPayload) -> Self {
        let fees = value.fees;
        let (hash, block) = value.into_block();
        Self { block_value: fees, execution_payload: ExecutionPayloadFieldV2::from_block_unchecked(hash, &block) }
    }
}

impl TryFrom<OstiaBuiltPayload> for ExecutionPayloadEnvelopeV3 {
    type Error = PayloadConversionError;

    fn try_from(value: OstiaBuiltPayload) -> Result<Self, Self::Error> {
        let fees = value.fees;
        let blobs_bundle = bundle_v1(value.sidecars.clone())?;
        let (hash, block) = value.into_block();
        Ok(Self { execution_payload: ExecutionPayloadV3::from_block_unchecked(hash, &block), block_value: fees, should_override_builder: false, blobs_bundle })
    }
}

impl TryFrom<OstiaBuiltPayload> for ExecutionPayloadEnvelopeV4 {
    type Error = PayloadConversionError;

    fn try_from(mut value: OstiaBuiltPayload) -> Result<Self, Self::Error> {
        let execution_requests = value.requests.take().unwrap_or_default();
        Ok(Self { execution_requests, envelope_inner: value.try_into()? })
    }
}

impl TryFrom<OstiaBuiltPayload> for ExecutionPayloadEnvelopeV5 {
    type Error = PayloadConversionError;

    fn try_from(value: OstiaBuiltPayload) -> Result<Self, Self::Error> {
        let fees = value.fees;
        let execution_requests = value.requests.clone().unwrap_or_default();
        let blobs_bundle = bundle_v2(value.sidecars.clone())?;
        let (hash, block) = value.into_block();
        Ok(Self { execution_payload: ExecutionPayloadV3::from_block_unchecked(hash, &block), block_value: fees, should_override_builder: false, blobs_bundle, execution_requests })
    }
}

impl TryFrom<OstiaBuiltPayload> for ExecutionPayloadEnvelopeV6 {
    type Error = PayloadConversionError;

    fn try_from(value: OstiaBuiltPayload) -> Result<Self, Self::Error> {
        let fees = value.fees;
        let execution_requests = value.requests.clone().unwrap_or_default();
        let bal = value.block_access_list.clone().ok_or(PayloadConversionError::MissingBlockAccessList)?;
        let blobs_bundle = bundle_v2(value.sidecars.clone())?;
        let (hash, block) = value.into_block();
        Ok(Self { execution_payload: ExecutionPayloadV4::from_block_unchecked_with_bal(hash, &block, bal), block_value: fees, should_override_builder: false, blobs_bundle, execution_requests })
    }
}

impl From<OstiaBuiltPayload> for ExecutionData {
    fn from(value: OstiaBuiltPayload) -> Self {
        value.into_execution_data()
    }
}

impl From<OstiaBuiltPayload> for reth_engine_primitives::BigBlockData<ExecutionData> {
    fn from(_value: OstiaBuiltPayload) -> Self {
        unreachable!("payload building is not supported for big blocks");
    }
}

/// The payload types of the node: the built payload above, the Engine API's own attributes and execution data.
#[derive(Debug, Default, Clone, serde::Deserialize, serde::Serialize)]
pub struct OstiaEngineTypes;

impl PayloadTypes for OstiaEngineTypes {
    type ExecutionData = ExecutionData;
    type BuiltPayload = OstiaBuiltPayload;
    type PayloadAttributes = PayloadAttributes;

    fn block_to_payload(block: SealedBlock<OstiaBlock>, bal: Option<Bytes>) -> ExecutionData {
        let (payload, sidecar) = ExecutionPayload::from_block_unchecked_with_extras(block.hash(), &block.into_block(), bal);
        ExecutionData { payload, sidecar }
    }
}

impl EngineTypes for OstiaEngineTypes {
    type ExecutionPayloadEnvelopeV1 = ExecutionPayloadV1;
    type ExecutionPayloadEnvelopeV2 = ExecutionPayloadEnvelopeV2;
    type ExecutionPayloadEnvelopeV3 = ExecutionPayloadEnvelopeV3;
    type ExecutionPayloadEnvelopeV4 = ExecutionPayloadEnvelopeV4;
    type ExecutionPayloadEnvelopeV5 = ExecutionPayloadEnvelopeV5;
    type ExecutionPayloadEnvelopeV6 = ExecutionPayloadEnvelopeV6;
}

/// Validates the Engine API's payloads and attributes: reth's Ethereum rules, with the node's block as the result.
#[derive(Debug, Clone)]
pub struct OstiaEngineValidator<ChainSpec = reth_chainspec::ChainSpec> {
    inner: EthereumExecutionPayloadValidator<ChainSpec>,
}

impl<ChainSpec> OstiaEngineValidator<ChainSpec> {
    pub const fn new(chain_spec: Arc<ChainSpec>) -> Self {
        Self { inner: EthereumExecutionPayloadValidator::new(chain_spec) }
    }

    fn chain_spec(&self) -> &ChainSpec {
        self.inner.chain_spec()
    }
}

impl<ChainSpec, Types> PayloadValidator<Types> for OstiaEngineValidator<ChainSpec>
where
    ChainSpec: EthChainSpec + EthereumHardforks + 'static,
    Types: PayloadTypes<ExecutionData = ExecutionData>,
{
    type Block = OstiaBlock;

    fn convert_payload_to_block(&self, payload: ExecutionData) -> Result<SealedBlock<OstiaBlock>, NewPayloadError> {
        self.inner.ensure_well_formed_payload(payload).map_err(Into::into)
    }
}

impl<ChainSpec, Types> EngineApiValidator<Types> for OstiaEngineValidator<ChainSpec>
where
    ChainSpec: EthChainSpec + EthereumHardforks + 'static,
    Types: PayloadTypes<PayloadAttributes = PayloadAttributes, ExecutionData = ExecutionData>,
{
    fn validate_version_specific_fields(
        &self,
        version: EngineApiMessageVersion,
        payload_or_attrs: PayloadOrAttributes<'_, Types::ExecutionData, PayloadAttributes>,
    ) -> Result<(), EngineObjectValidationError> {
        payload_or_attrs.execution_requests().map(|requests| validate_execution_requests(requests)).transpose()?;
        validate_version_specific_fields(self.chain_spec(), version, payload_or_attrs)
    }

    fn ensure_well_formed_attributes(&self, version: EngineApiMessageVersion, attributes: &PayloadAttributes) -> Result<(), EngineObjectValidationError> {
        validate_version_specific_fields(
            self.chain_spec(),
            version,
            PayloadOrAttributes::<Types::ExecutionData, PayloadAttributes>::PayloadAttributes(attributes),
        )
    }
}
