// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The node's evm2 type family: the five Ethereum transaction types and type `0x06`, the context a frame transaction keeps while it runs, and the six opcodes
//! of EIP-8141 (`ops`). The frame loop is `frames`, the pure context of a contract verifier is `pure`.
//!
//! One runtime spec: the Ethereum spec of the block, with the six opcodes added to every table. They are inert unless a frame transaction is running (the handler
//! sets the context), so before the first frame rule set a block runs as it always did, and type `0x06` is refused by the registry's handler.

pub mod frames;
pub mod ops;
pub mod pure;
pub mod validate;

#[cfg(test)]
mod vector_tests;

use alloy_consensus::transaction::Recovered;
use alloy_eips::eip2718::Typed2718;
use std::collections::HashSet;

use alloy_primitives::{Address, Bytes, Log, B256, U256};
use evm2::{
    ethereum::TxEnvelope,
    evm::handler::DefaultTxHandlerHooks,
    ethereum::{eip1559, eip2930, eip4844, eip7702, legacy},
    interpreter::{op, Word},
    registry::{handler, TxRegistry},
    spec_to_generic, BaseEvmConfig, Evm, EvmConfig, EvmConfigSelector, EvmTypesHost, ExecutionConfig, OpcodeConfig, SpecId,
};
use ostia_frames::{ClaimSet, FrameLoop};

use crate::frame_tx::FrameTransaction;

pub use frames::FrameSettings;

/// The envelope of the node's evm2 types: the five Ethereum types and type `0x06`.
#[derive(Clone, Debug)]
pub enum OstiaEnvelope {
    Eth(TxEnvelope),
    Frame(FrameTransaction),
}

impl Typed2718 for OstiaEnvelope {
    fn ty(&self) -> u8 {
        match self {
            Self::Eth(t) => t.ty(),
            Self::Frame(_) => ostia_frames::FRAME_TX_TYPE,
        }
    }
}

impl OstiaEnvelope {
    fn as_legacy(&self) -> Option<&alloy_consensus::TxLegacy> {
        match self {
            Self::Eth(t) => t.as_legacy(),
            _ => None,
        }
    }

    fn as_eip2930(&self) -> Option<&alloy_consensus::TxEip2930> {
        match self {
            Self::Eth(t) => t.as_eip2930(),
            _ => None,
        }
    }

    fn as_eip1559(&self) -> Option<&alloy_consensus::TxEip1559> {
        match self {
            Self::Eth(t) => t.as_eip1559(),
            _ => None,
        }
    }

    fn as_eip4844(&self) -> Option<&alloy_consensus::transaction::TxEip4844Variant> {
        match self {
            Self::Eth(t) => t.as_eip4844(),
            _ => None,
        }
    }

    fn as_eip7702(&self) -> Option<&evm2::ethereum::LazyTxEip7702> {
        match self {
            Self::Eth(t) => t.as_eip7702(),
            _ => None,
        }
    }

    fn as_frame(&self) -> Option<&FrameTransaction> {
        match self {
            Self::Frame(f) => Some(f),
            _ => None,
        }
    }
}

/// What the opcodes and the frame loop share while a frame transaction runs. Lives in the EVM as `EvmExt`; empty outside a frame transaction.
#[derive(Default)]
pub struct FrameCtx {
    pub(crate) active: Option<Box<ActiveTx>>,
    /// The transient slots that `TSTORE` wrote while the running frame transaction's frame ran: cleared between frames. Empty outside a frame transaction.
    pub(crate) tstore_slots: HashSet<(Address, Word)>,
    /// Set in a pure-context EVM when the verifier called an account that is not an active precompile: the verifier then halts (the claim does not hold).
    pub(crate) pure_violation: bool,
    /// Set by the pool's simulation of a validation prefix: the frame loop ends after the prefix's last frame, which must have approved the payer (and, when `deploy` is true, checks that the sender has code).
    pub(crate) validation: Option<ValidationRun>,
}

/// What the frame loop needs to know of a simulation.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ValidationRun {
    pub(crate) deploy: bool,
    /// The number of frames in the prefix: the run ends after the last of them.
    pub(crate) len: usize,
    /// The proof frames' claims were checked before the simulation (the pool does it once for a transaction): a proof frame then runs without the verifier.
    pub(crate) claims_verified: bool,
}

impl FrameCtx {
    /// Whether a frame transaction is running.
    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    /// The next frame transaction that runs is a simulation of its validation prefix (see `validate`).
    pub fn begin_validation(&mut self, deploy: bool, len: usize, claims_verified: bool) {
        self.validation = Some(ValidationRun { deploy, len, claims_verified });
    }

    /// The simulation is over.
    pub fn end_validation(&mut self) {
        self.validation = None;
    }

    /// How many transient slots are recorded for the frame loop to clear (none outside a frame transaction).
    pub fn transient_writes_recorded(&self) -> usize {
        self.tstore_slots.len()
    }
}

/// The running frame transaction, as the opcodes read it.
pub(crate) struct ActiveTx {
    /// The transaction decoded once, when it starts: its `data` slices point into `raw`. The `'static` is a promise that `new` keeps (see there); `tx()` gives it back
    /// with the lifetime of the borrow.
    tx: ostia_frames::FrameTx<'static>,
    /// `0x06 || rlp(payload)`: the buffer that `tx` borrows.
    raw: Bytes,
    pub(crate) sig_hash: [u8; 32],
    pub(crate) claims: ClaimSet,
    pub(crate) lp: FrameLoop,
    pub(crate) sender: Address,
    /// `max_cost` of the transaction: what `APPROVE` with payment collects.
    pub(crate) max_cost: ostia_frames::U256,
    /// The frame that is running.
    pub(crate) cur: usize,
    pub(crate) cur_flags: u8,
    pub(crate) cur_target: Address,
    /// Whether the frame that is running is a proof frame (the pure context).
    pub(crate) cur_is_proof: bool,
}

impl ActiveTx {
    /// The running transaction of `raw` (which must be the bytes of a transaction that decoded): decoded here, once, so that an opcode reads a field without decoding the
    /// transaction again.
    pub(crate) fn new(raw: Bytes, sig_hash: [u8; 32], claims: ClaimSet, sender: Address, max_cost: ostia_frames::U256) -> Self {
        let tx = ostia_frames::decode(&raw).expect("the bytes decoded when the transaction was made");
        // SAFETY: `tx` borrows only from the buffer of `raw`, which is a heap buffer (or a static) that does not move when the `Bytes` value does, and that `raw`, kept in
        // this struct and never replaced or mutated, keeps alive for as long as the struct lives. The `'static` never leaves the struct: `tx()` returns the transaction
        // with the lifetime of the borrow of `self`, and `frame_data` copies the reference count of `raw`, not the lifetime.
        let tx = unsafe { std::mem::transmute::<ostia_frames::FrameTx<'_>, ostia_frames::FrameTx<'static>>(tx) };
        Self { tx, raw, sig_hash, claims, lp: FrameLoop::new(), sender, max_cost, cur: 0, cur_flags: 0, cur_target: Address::ZERO, cur_is_proof: false }
    }

    /// The transaction's fields, as decoded when it started.
    pub(crate) fn tx(&self) -> &ostia_frames::FrameTx<'_> {
        &self.tx
    }

    pub(crate) fn with_tx<R>(&self, f: impl FnOnce(&ostia_frames::FrameTx<'_>) -> R) -> R {
        f(self.tx())
    }

    /// `data` (a slice of the transaction's own bytes) as a handle on them: no copy.
    pub(crate) fn share(&self, data: &[u8]) -> Bytes {
        self.raw.slice_ref(data)
    }
}

/// What a frame transaction leaves in its result: the receipt's payer and the frames' own results.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrameTxExt {
    pub payer: Address,
    pub frames: Vec<FrameOutcome>,
}

/// One frame's result for the receipt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameOutcome {
    /// 0 failed, 1 succeeded, 2 skipped.
    pub status: u8,
    pub gas_used: u64,
    pub logs: Vec<Log>,
}

/// The evm2 type family of the node.
#[derive(Clone, Copy, Debug)]
pub struct OstiaTypes;

impl EvmTypesHost for OstiaTypes {
    type ConfigSelector = OstiaSelector;
    type SpecId = SpecId;
    type Tx = OstiaEnvelope;
    type EvmExt = FrameCtx;
    type MessageExt = ();
    type MessageResultExt = ();
    type TxEnvExt = ();
    type TxResultExt = FrameTxExt;
    type BlockEnvExt = ();
    type Host<'a> = Evm<'a, Self>;
}

/// Ethereum's table for the base spec, plus the six opcodes (and a `TSTORE` that records which account it wrote, so the frame loop can clear transient storage
/// between frames).
pub struct OstiaConfig<const BASE: u32>(());

impl<const BASE: u32> EvmConfig<OstiaTypes> for OstiaConfig<BASE> {
    const BASE_SPEC_ID: SpecId = SpecId::try_from_u32(BASE).expect("a base spec");
    const OPCODE_CONFIG: &'static OpcodeConfig<OstiaTypes> = &opcode_config::<BASE>();
}

const fn opcode_config<const BASE: u32>() -> OpcodeConfig<OstiaTypes> {
    let mut config = OpcodeConfig::<OstiaTypes>::base::<BaseEvmConfig<BASE>>();
    config.set_instruction::<ops::approve>(ostia_frames::OP_APPROVE, 0);
    config.set_instruction::<ops::txparam>(ostia_frames::OP_TXPARAM, 2);
    config.set_instruction::<ops::framedataload>(ostia_frames::OP_FRAMEDATALOAD, 3);
    config.set_instruction::<ops::framedatacopy>(ostia_frames::OP_FRAMEDATACOPY, 3);
    config.set_instruction::<ops::frameparam>(ostia_frames::OP_FRAMEPARAM, 2);
    config.set_instruction::<ops::hasclaim>(ostia_frames::OP_HASCLAIM, 3);
    if config.is_defined(op::TSTORE) {
        config.set_instruction::<ops::tstore>(op::TSTORE, 100);
    }
    // The four calls: the stock ones, except that a protocol verifier's address holds no delegation that a call follows.
    config.set_instruction::<ops::call>(op::CALL, 100);
    config.set_instruction::<ops::callcode>(op::CALLCODE, 100);
    config.set_instruction::<ops::delegatecall>(op::DELEGATECALL, 100);
    config.set_instruction::<ops::staticcall>(op::STATICCALL, 100);
    config
}

/// The table of the pure context of a contract verifier: Ethereum's for the base spec, with every instruction that reads the call's context, other accounts, the
/// chain, the block or the transaction, the three calls that are not `STATICCALL`, and the six opcodes of EIP-8141 replaced by a halt. `STATICCALL` is left, and the
/// precompile provider of that EVM records a call to anything but an active precompile.
pub struct OstiaPureConfig<const BASE: u32>(());

impl<const BASE: u32> EvmConfig<OstiaTypes> for OstiaPureConfig<BASE> {
    const BASE_SPEC_ID: SpecId = SpecId::try_from_u32(BASE).expect("a base spec");
    const OPCODE_CONFIG: &'static OpcodeConfig<OstiaTypes> = &pure_opcode_config::<BASE>();
}

/// The opcodes that halt in the pure context (EIP-8141, "Pure Context"): `ADDRESS` to `CALLER`, `GASPRICE` to `EXTCODECOPY`, `EXTCODEHASH`, `BLOCKHASH` to `SLOTNUM`, `SLOAD`,
/// `TLOAD`, `APPROVE`, `TXPARAM` to `HASCLAIM`, and `CALL`, `CALLCODE` and `DELEGATECALL`. `CALLVALUE` stays.
pub const fn pure_halts(opcode: u8) -> bool {
    matches!(opcode, 0x30..=0x33 | 0x3a..=0x3c | 0x3f | 0x40..=0x4b | 0x54 | 0x5c | 0xaa | 0xb0..=0xb4 | 0xf1 | 0xf2 | 0xf4)
}

/// The opcode that is the code of the account at the pure context's own address (`ADDRESS`, which halts in the pure context in any case): it records a violation as well.
pub const PURE_TRAP_OPCODE: u8 = op::ADDRESS;

const fn pure_opcode_config<const BASE: u32>() -> OpcodeConfig<OstiaTypes> {
    let mut config = OpcodeConfig::<OstiaTypes>::base::<BaseEvmConfig<BASE>>();
    let mut opcode = 0u16;
    while opcode < 256 {
        if opcode as u8 == PURE_TRAP_OPCODE {
            config.set_instruction::<ops::pure_trap>(opcode as u8, 0);
        } else if pure_halts(opcode as u8) {
            config.set_instruction::<ops::pure_halt>(opcode as u8, 0);
        }
        opcode += 1;
    }
    config
}

/// The execution config of the pure context for a base spec.
pub fn pure_execution_config(spec: SpecId) -> ExecutionConfig<OstiaTypes> {
    spec_to_generic!(spec, |BASE| ExecutionConfig::for_config::<OstiaPureConfig<BASE>>())
}

pub struct OstiaSelector(());

impl EvmConfigSelector<OstiaTypes> for OstiaSelector {
    type Config<const BASE_SPEC_ID: u32, const CUSTOM_SPEC_ID: u32> = OstiaConfig<BASE_SPEC_ID>;

    fn execution_config(spec: SpecId) -> ExecutionConfig<OstiaTypes> {
        spec_to_generic!(spec, |BASE| ExecutionConfig::for_config::<OstiaConfig<BASE>>())
    }
}

/// The transaction registry of the node: the five Ethereum handlers (by projection from the envelope) and, when the factory has frame settings, the frame handler.
/// The frame handler refuses a block whose time is before the first rule set, as a registry without it would.
pub fn registry(settings: FrameSettings) -> TxRegistry<OstiaTypes, evm2::TxResult<OstiaTypes>> {
    type T = OstiaTypes;
    type H = DefaultTxHandlerHooks;
    let mut r = TxRegistry::<T, evm2::TxResult<T>>::new();
    r.register(0, OstiaEnvelope::as_legacy, handler(legacy::prepare_with_hooks::<T, H>, legacy::execute_prepared::<T, H>));
    r.register(1, OstiaEnvelope::as_eip2930, handler(eip2930::prepare_with_hooks::<T, H>, eip2930::execute_prepared::<T, H>));
    r.register(2, OstiaEnvelope::as_eip1559, handler(eip1559::prepare_with_hooks::<T, H>, eip1559::execute_prepared::<T, H>));
    r.register(3, OstiaEnvelope::as_eip4844, handler(eip4844::prepare_with_hooks::<T, H>, eip4844::execute_prepared::<T, H>));
    r.register(4, OstiaEnvelope::as_eip7702, handler(eip7702::prepare_with_hooks::<T, H>, eip7702::execute_prepared::<T, H>));
    if settings.frames.is_some() {
        r.register(
            ostia_frames::FRAME_TX_TYPE,
            OstiaEnvelope::as_frame,
            handler(
                move |req: &mut _| frames::prepare(&settings, req),
                move |req: _, prepared| frames::execute(&settings, req, prepared),
            ),
        );
    }
    r
}

// ---- what reth's executor needs from the envelope ----

use alloy_consensus::Transaction as AlloyTx;

impl AlloyTx for OstiaEnvelope {
    fn chain_id(&self) -> Option<u64> {
        match self {
            Self::Eth(t) => AlloyTx::chain_id(t),
            Self::Frame(f) => AlloyTx::chain_id(f),
        }
    }
    fn nonce(&self) -> u64 {
        match self {
            Self::Eth(t) => AlloyTx::nonce(t),
            Self::Frame(f) => AlloyTx::nonce(f),
        }
    }
    fn gas_limit(&self) -> u64 {
        match self {
            Self::Eth(t) => AlloyTx::gas_limit(t),
            Self::Frame(f) => AlloyTx::gas_limit(f),
        }
    }
    fn gas_price(&self) -> Option<u128> {
        match self {
            Self::Eth(t) => AlloyTx::gas_price(t),
            Self::Frame(f) => AlloyTx::gas_price(f),
        }
    }
    fn max_fee_per_gas(&self) -> u128 {
        match self {
            Self::Eth(t) => AlloyTx::max_fee_per_gas(t),
            Self::Frame(f) => AlloyTx::max_fee_per_gas(f),
        }
    }
    fn max_priority_fee_per_gas(&self) -> Option<u128> {
        match self {
            Self::Eth(t) => AlloyTx::max_priority_fee_per_gas(t),
            Self::Frame(f) => AlloyTx::max_priority_fee_per_gas(f),
        }
    }
    fn max_fee_per_blob_gas(&self) -> Option<u128> {
        match self {
            Self::Eth(t) => AlloyTx::max_fee_per_blob_gas(t),
            Self::Frame(f) => AlloyTx::max_fee_per_blob_gas(f),
        }
    }
    fn priority_fee_or_price(&self) -> u128 {
        match self {
            Self::Eth(t) => AlloyTx::priority_fee_or_price(t),
            Self::Frame(f) => AlloyTx::priority_fee_or_price(f),
        }
    }
    fn effective_gas_price(&self, base_fee: Option<u64>) -> u128 {
        match self {
            Self::Eth(t) => AlloyTx::effective_gas_price(t, base_fee),
            Self::Frame(f) => AlloyTx::effective_gas_price(f, base_fee),
        }
    }
    fn is_dynamic_fee(&self) -> bool {
        match self {
            Self::Eth(t) => AlloyTx::is_dynamic_fee(t),
            Self::Frame(f) => AlloyTx::is_dynamic_fee(f),
        }
    }
    fn kind(&self) -> alloy_primitives::TxKind {
        match self {
            Self::Eth(t) => AlloyTx::kind(t),
            Self::Frame(f) => AlloyTx::kind(f),
        }
    }
    fn is_create(&self) -> bool {
        match self {
            Self::Eth(t) => AlloyTx::is_create(t),
            Self::Frame(f) => AlloyTx::is_create(f),
        }
    }
    fn value(&self) -> U256 {
        match self {
            Self::Eth(t) => AlloyTx::value(t),
            Self::Frame(f) => AlloyTx::value(f),
        }
    }
    fn input(&self) -> &Bytes {
        match self {
            Self::Eth(t) => AlloyTx::input(t),
            Self::Frame(f) => AlloyTx::input(f),
        }
    }
    fn access_list(&self) -> Option<&alloy_eips::eip2930::AccessList> {
        match self {
            Self::Eth(t) => AlloyTx::access_list(t),
            Self::Frame(f) => AlloyTx::access_list(f),
        }
    }
    fn blob_versioned_hashes(&self) -> Option<&[B256]> {
        match self {
            Self::Eth(t) => AlloyTx::blob_versioned_hashes(t),
            Self::Frame(f) => AlloyTx::blob_versioned_hashes(f),
        }
    }
    fn authorization_list(&self) -> Option<&[alloy_eips::eip7702::SignedAuthorization]> {
        match self {
            Self::Eth(t) => AlloyTx::authorization_list(t),
            Self::Frame(f) => AlloyTx::authorization_list(f),
        }
    }
}

impl From<crate::primitives::OstiaTx> for OstiaEnvelope {
    fn from(tx: crate::primitives::OstiaTx) -> Self {
        match tx {
            crate::primitives::OstiaTx::Eth(t) => Self::Eth(t.into()),
            crate::primitives::OstiaTx::Frame(f) => Self::Frame(f),
        }
    }
}

impl reth_evm::FromRecoveredTx<crate::primitives::OstiaTx> for OstiaEnvelope {
    fn from_recovered_tx(tx: Recovered<crate::primitives::OstiaTx>) -> Self {
        tx.into_inner().into()
    }
}

impl reth_evm::FromTxWithEncoded<crate::primitives::OstiaTx> for OstiaEnvelope {}

impl reth_evm::TransactionEnvMut for OstiaEnvelope {
    fn set_gas_limit(&mut self, gas_limit: u64) {
        // A frame transaction's gas limit is the sum of its frames', fixed by its bytes: a simulation that sets one leaves it as it is.
        if let Self::Eth(t) = self {
            reth_evm::TransactionEnvMut::set_gas_limit(t, gas_limit)
        }
    }

    fn set_access_list(&mut self, access_list: alloy_eips::eip2930::AccessList) {
        if let Self::Eth(t) = self {
            reth_evm::TransactionEnvMut::set_access_list(t, access_list)
        }
    }
}

// The node's stock-primitives builder (`OstiaExecutorBuilder`) hands the factory stock transactions.
impl reth_evm::FromRecoveredTx<alloy_consensus::EthereumTxEnvelope<alloy_consensus::TxEip4844>> for OstiaEnvelope {
    fn from_recovered_tx(tx: Recovered<alloy_consensus::EthereumTxEnvelope<alloy_consensus::TxEip4844>>) -> Self {
        Self::Eth(tx.into_inner().into())
    }
}

impl reth_evm::FromTxWithEncoded<alloy_consensus::EthereumTxEnvelope<alloy_consensus::TxEip4844>> for OstiaEnvelope {}
