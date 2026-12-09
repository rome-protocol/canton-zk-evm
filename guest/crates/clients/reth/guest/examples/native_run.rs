// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The guest's validation of one block, run natively on the bytes the guest reads from its stdin.
//!
//!     cargo run --release --locked -p guest-reth --example native_run -- <public.bin> <witness.bin>
//!
//! The two files are the two slices of the guest's input (`prover/make-input.sh` writes them beside the input file when it is given a fifth argument): the block with its chain config
//! and keys, and the execution witness. This does what `run` does (the same crypto, the same recovery of the block, the same stateless validation on the chain config of the
//! input) in place of the zkVM's input and output, and prints one JSON line: the block's own numbers and `accepted`, or the error. A block is accepted only when the state root,
//! the receipts root, the gas used and the logs bloom that the guest works out are the header's, so an accepted block is one whose roots and gas the node's block has.
//! The exit code is 0 for an accepted block and 1 for a refused one.
use std::sync::Arc;

use alloy_consensus::crypto::install_default_provider;
use guest_reth::{get_chain_spec, validate_block_stateless_for, verify_signatures, CustomEvmCrypto, RethInputPublic, RethInputWitness};
use revm::install_crypto;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [public, witness] = <[String; 2]>::try_from(args).unwrap_or_else(|_| {
        eprintln!("usage: native_run <public.bin> <witness.bin>");
        std::process::exit(2)
    });
    let public = RethInputPublic::deserialize(&std::fs::read(&public).expect("the public input file")).expect("the public input");
    let witness = RethInputWitness::deserialize(&std::fs::read(&witness).expect("the witness file")).expect("the witness");

    install_crypto(CustomEvmCrypto);
    install_default_provider(Arc::new(CustomEvmCrypto)).expect("the default crypto provider");

    let config = public.chain_config().clone();
    let header = public.block().header.clone();
    let tx_count = public.block().body.transactions.len();
    let mut out = serde_json::json!({
        "number": header.number,
        "txCount": tx_count,
        "hash": format!("{:#x}", header.hash_slow()),
        "stateRoot": format!("{:#x}", header.state_root),
        "receiptsRoot": format!("{:#x}", header.receipts_root),
        "gasUsed": header.gas_used,
    });
    let spec = get_chain_spec(&config);
    let result = verify_signatures(public.block, spec.clone(), public.public_keys)
        .map_err(|e| format!("{e:?}"))
        .and_then(|block| validate_block_stateless_for(block, witness.witness().clone(), spec, &config).map_err(|e| format!("{e:?}")));
    match result {
        Ok(hash) => {
            out["accepted"] = true.into();
            out["validatedHash"] = format!("{hash:#x}").into();
            println!("{out}");
        }
        Err(e) => {
            out["accepted"] = false.into();
            out["error"] = e.into();
            println!("{out}");
            std::process::exit(1);
        }
    }
}
