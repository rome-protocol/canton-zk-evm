// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The pure context of a contract verifier (EIP-8141, "Pure Context").
//!
//! The verifier runs in an EVM of its own over no state: its code is the message's, its calldata is `key || msg || proof`, and it can compute and call the active
//! precompiles. Every instruction that reads the call's context, another account, the chain, the block or the transaction halts (`OstiaPureConfig`), so it reads nothing from
//! the transaction's state but the accounts of the precompiles it called, read after the run (see `verify`); the proof frame's own access sets are modelled by charging the verifier's access as cold, always, and warming nothing.

use alloy_primitives::{Address, Bytes};
use evm2::{
    bytecode::Bytecode,
    evm::{AccountInfo, InMemoryDB},
    interpreter::{Host, Message, MessageKind},
    registry::{HandlerResult, TxRegistry},
    Evm,
};
use ostia_frames::ENTRY_POINT;

use super::{frames::FrameSettings, pure_execution_config, OstiaTypes};
use crate::{evm::PURE_CONTEXT_ADDRESS, frame_factory::pure_precompiles};

/// Whether the claim of proof frame `i` holds, when its verifier is a contract: the call succeeds, whatever it returns.
pub(crate) fn verify(settings: &FrameSettings, host: &mut Evm<'_, OstiaTypes>, txd: &ostia_frames::FrameTx<'_>, i: usize, sig_hash: &[u8; 32]) -> HandlerResult<bool> {
    let f = txd.frames()[i];
    let target = Address::from(txd.resolved_target(i));
    // A verifier that is an active precompile, an account with no code (its default code reverts for a proof frame) or a delegation indicator fails.
    if host.precompiles().contains(&target) {
        return Ok(false);
    }
    // The frame's own access sets hold only the active precompiles and the verifiers: the verifier's access is always cold, and is paid before the account is read.
    let access = ostia_frames::WARM_ACCESS_GAS + host.version().gas_params.cold_account_additional_cost();
    let Some(gas) = f.exec_limit.checked_sub(access) else {
        return Ok(false);
    };
    let code: Bytecode = host.state_mut().account(&target)?.load_code()?;
    if code.is_empty() || code.eip7702_address().is_some() {
        return Ok(false);
    }
    let (key, msg, proof) = ostia_frames::resolve_claim(&f, sig_hash);
    let mut input = Vec::with_capacity(64 + proof.len());
    input.extend_from_slice(&key);
    input.extend_from_slice(&msg);
    input.extend_from_slice(proof);

    let spec = host.spec_id();
    let time = u64::try_from(host.block().timestamp).unwrap_or(u64::MAX);
    let config = pure_execution_config(spec).with_version(*host.version());
    let block = *host.block();
    // The one account of that EVM: the pure context's own address, holding the opcode that records a violation (`PURE_TRAP_OPCODE`), so that a call to it from the verifier (it is not an
    // active precompile) halts the verifier as a call to any other account does. The verifier's own code is the message's, so it is not read from here.
    let mut db = InMemoryDB::default();
    db.insert_account_info(&PURE_CONTEXT_ADDRESS, AccountInfo { code: Some(Bytecode::new_legacy(Bytes::from_static(&[super::PURE_TRAP_OPCODE]))), nonce: 1, ..Default::default() });
    let mut pure = Evm::<OstiaTypes>::new_with_execution_config(config, spec, block, TxRegistry::new(), db, pure_precompiles(spec, settings.mldsa, settings.slhdsa, time));
    // The frame's own access sets hold the active precompiles from the start (AR2), as a transaction's do.
    pure.warm_precompiles();
    let mut message = Message::<OstiaTypes> {
        kind: MessageKind::StaticCall,
        depth: pure.initial_call_depth(),
        gas_limit: gas,
        destination: PURE_CONTEXT_ADDRESS,
        call_target: PURE_CONTEXT_ADDRESS,
        caller: Address::from(ENTRY_POINT),
        input: Bytes::from(input).into(),
        code,
        code_address: PURE_CONTEXT_ADDRESS,
        ..Message::<OstiaTypes>::default()
    };
    let result = pure.execute_message(&mut message)?;
    // The guest's verifier loads each active precompile it calls from the block's state: read it here too, so that it is in the block's witness.
    let active = pure.precompiles().addresses();
    for (address, _) in pure.state().loaded_accounts().filter(|(address, _)| active.contains(address)) {
        host.state_mut().account(address)?;
    }
    Ok(result.stop.is_success() && !pure.ext().pure_violation)
}
