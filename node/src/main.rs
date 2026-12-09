// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! reth's own `main` (bin/reth/src/main.rs, v2.11.0) with one change: the node's executor is
//! [`OstiaExecutorBuilder`], so the EVM carries the ML-DSA precompiles from the time the genesis names.
//! The command line, the RPC, the engine and everything else are stock reth's.
#![allow(missing_docs)]

#[global_allocator]
static ALLOC: reth_cli_util::allocator::Allocator = reth_cli_util::allocator::new_allocator();

#[cfg(all(feature = "jemalloc", unix))]
use reth_cli_util::allocator::tikv_jemalloc_sys as _;

use clap::Parser;
use ostia_node::OstiaExecutorBuilder;
use reth::cli::Cli;
use reth_ethereum_cli::chainspec::EthereumChainSpecParser;
use reth_node_ethereum::{node::EthereumAddOns, snap::EthereumBackfill, EthereumNode};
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

    if let Err(err) = Cli::<EthereumChainSpecParser>::parse().run(async move |builder, _| {
        info!(target: "reth::cli", "Launching node");
        let backfill = EthereumBackfill::new(builder.config());
        let handle = builder
            .with_types::<EthereumNode>()
            .with_components(EthereumNode::components().executor(OstiaExecutorBuilder))
            .with_add_ons(EthereumAddOns::default())
            .launch_with_debug_capabilities_and_backfill(backfill)
            .await?;

        handle.wait_for_node_exit().await
    }) {
        eprintln!("Error: {err:?}");
        std::process::exit(1);
    }
}
