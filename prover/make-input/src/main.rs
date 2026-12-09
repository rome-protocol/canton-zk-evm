// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Builds the prover input for one block.
//!
//! Usage: cze-make-input <block.json> <witness.json> <genesis.json> <out.bin>
//!
//! `block.json` is the reply of `eth_getBlockByNumber` with full transactions, `witness.json` the
//! reply of `debug_executionWitness`, and the chain config is the `config` of `genesis.json`.
//! zisk-eth-client's own input tool reads these from an RPC node and refuses a chain it does not
//! know; this takes them from files and uses the same input code for everything after that.
use alloy_genesis::{ChainConfig, Genesis};
use alloy_rpc_types_debug::ExecutionWitness;
use alloy_rpc_types_eth::Block as RpcBlock;
use anyhow::{anyhow, Context, Result};
use input_reth::guest::{RethInput, RethInputWitness};
use serde::{Deserialize, Serialize};
use serde_with::serde_as;
use stateless_reth::{StatelessInput, UncompressedPublicKey};
use std::path::PathBuf;
use zisk_sdk::ZiskStdin;

/// The public part of the guest's input, in the guest's layout (`RethInputPublic` in guest/crates/clients/reth/guest/src/lib.rs): the block as the
/// bytes of its RLP, the chain config, and one optional key for each transaction (`None` exactly for a frame transaction, which this tool does not
/// read: its blocks come from `eth_getBlockByNumber`, which has types 0 to 4 only). zisk-eth-client's own `RethInputPublic` has a plain list of keys,
/// which the guest refuses. `guest/fixtures/public-input-stock.hex` is the guest's bytes for a block, and the test below makes these the same.
#[serde_as]
#[derive(Serialize, Deserialize)]
struct PublicInput {
    block: Vec<u8>,
    #[serde_as(as = "alloy_genesis::serde_bincode_compat::ChainConfig<'_>")]
    chain_config: ChainConfig,
    public_keys: Vec<Option<UncompressedPublicKey>>,
}

fn public_bytes(block_rlp: Vec<u8>, chain_config: ChainConfig, keys: Vec<UncompressedPublicKey>) -> Result<Vec<u8>> {
    let public = PublicInput { block: block_rlp, chain_config, public_keys: keys.into_iter().map(Some).collect() };
    bincode::serde::encode_to_vec(&public, bincode::config::standard()).context("the public input")
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [block, witness, genesis, out] = <[String; 4]>::try_from(args).map_err(|_| {
        anyhow!("usage: cze-make-input <block.json> <witness.json> <genesis.json> <out.bin>")
    })?;

    let block: RpcBlock = serde_json::from_slice(&std::fs::read(&block)?).context("block.json")?;
    let witness: ExecutionWitness =
        serde_json::from_slice(&std::fs::read(&witness)?).context("witness.json")?;
    let genesis: Genesis =
        serde_json::from_slice(&std::fs::read(&genesis)?).context("genesis.json")?;

    let stateless_input = StatelessInput {
        block: block.into(),
        witness,
        chain_config: genesis.config,
    };
    let input = RethInput::new(&stateless_input).context("the keys of the block's transactions")?;
    let public = public_bytes(alloy_rlp::encode(&stateless_input.block), stateless_input.chain_config.clone(), input.public_keys)?;
    let witness = RethInputWitness::new(stateless_input.witness).serialize().context("the witness")?;
    let stdin = ZiskStdin::new();
    stdin.write_slice(&public);
    stdin.write_slice(&witness);
    stdin.save(&PathBuf::from(&out))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_public_input_is_the_guests_pinned_layout() {
        let hex = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../guest/fixtures/public-input-stock.hex")).unwrap();
        let pinned: Vec<u8> = (0..hex.trim().len()).step_by(2).map(|i| u8::from_str_radix(&hex.trim()[i..i + 2], 16).unwrap()).collect();
        let (read, _): (PublicInput, usize) = bincode::serde::decode_from_slice(&pinned, bincode::config::standard()).unwrap();
        assert!(read.public_keys.iter().all(Option::is_some) && !read.public_keys.is_empty());
        let keys = read.public_keys.into_iter().map(Option::unwrap).collect();
        assert_eq!(public_bytes(read.block, read.chain_config, keys).unwrap(), pinned);
    }
}
