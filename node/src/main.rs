// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! reth's own `main` (bin/reth/src/main.rs, v2.11.0) with the node changed to [`OstiaNode`], reth's node builder over the node's own primitives (the five Ethereum
//! transaction types and type `0x06`), so the EVM carries the ML-DSA precompiles and frame transactions from the times the genesis names. Every command runs on it, not
//! only `node`: `db`, `stage`, `prune`, `re-execute` and `import` read the database with the node's primitives and, where they execute blocks, use the node's EVM and
//! consensus ([`cli_components`]); an invalid genesis field stops them as it stops the node.
//! The command line, the RPC, the engine and everything else are reth's. What this leaves out of reth's `main` is its launcher with debug capabilities and snap backfill
//! (`launch_with_debug_capabilities_and_backfill`): the debug flags, `--dev` and the backfill. This chain uses none of them.
#![allow(missing_docs)]

#[global_allocator]
static ALLOC: reth_cli_util::allocator::Allocator = reth_cli_util::allocator::new_allocator();

#[cfg(all(feature = "jemalloc", unix))]
use reth_cli_util::allocator::tikv_jemalloc_sys as _;

use clap::Parser;
use ostia_node::{node::cli_components, OstiaNode};
use reth::cli::Cli;
use reth_chainspec::ChainSpec;
use reth_ethereum_cli::chainspec::EthereumChainSpecParser;
use std::sync::Arc;
use tracing::info;

fn main() {
    if let Err(err) = reth_primitives_traits::ensure_no_account_extensions() {
        eprintln!("Error: {err}: this binary was built with the `account-ext` feature");
        std::process::exit(1);
    }

    reth_cli_util::sigsegv_handler::install();

    if std::env::var_os("RUST_BACKTRACE").is_none() {
        unsafe { std::env::set_var("RUST_BACKTRACE", "1") };
    }

    // The commands that execute blocks build their EVM and consensus from the genesis; one that the node would refuse stops the command, with the same message.
    let components = |chain_spec: Arc<ChainSpec>| {
        cli_components(chain_spec).unwrap_or_else(|err| {
            eprintln!("Error: {err:?}");
            std::process::exit(1)
        })
    };

    if let Err(err) = Cli::<EthereumChainSpecParser>::parse().run_with_components::<OstiaNode>(components, async move |builder, _| {
        info!(target: "reth::cli", "Launching node");
        let handle = builder.node(OstiaNode).launch().await?;
        handle.wait_for_node_exit().await
    }) {
        eprintln!("Error: {err:?}");
        std::process::exit(1);
    }
}
