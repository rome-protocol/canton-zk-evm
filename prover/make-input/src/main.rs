// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Builds the prover input for one block, in the guest's own layout.
//!
//! Usage: cze-make-input <block> <witness.json> <genesis.json> <out.bin> [<slices-prefix>]
//!
//! `block` is the reply of `debug_getRawBlock` (the block's RLP, as `0x` and hex, or the bytes themselves): the same bytes the guest reads, so a block
//! that holds a type `0x06` transaction goes through. A reply of `eth_getBlockByNumber` with full transactions (a JSON object) is still read, for a
//! block of types 0 to 4. `witness.json` is the reply of `debug_executionWitness`, and the chain config is the `config` of `genesis.json`.
//! The block is decoded as the guest decodes it (`Block<OstiaTx>`), each transaction is given its key (recovered for types 0 to 4, none for a frame
//! transaction) and both parts are written with the guest crate's own types: nothing here knows another layout. With a fifth argument the two slices are also written as they are,
//! `<prefix>.public` and `<prefix>.witness`: the bytes the guest reads from its stdin, which the native run of the guest (`guest-reth`'s example `native_run`) reads.
use alloy_genesis::{ChainConfig, Genesis};
use alloy_primitives::hex;
use alloy_rlp::{Decodable, Encodable};
use alloy_rpc_types_debug::ExecutionWitness;
use alloy_rpc_types_eth::Block as RpcBlock;
use anyhow::{anyhow, bail, Context, Result};
use guest_reth::frame::OstiaBlock;
use guest_reth::{recover_keys, RethInputPublic, RethInputWitness};
use std::path::PathBuf;
use zisk_sdk::ZiskStdin;

/// The block's RLP from what the file holds: a JSON object is a reply of `eth_getBlockByNumber`; a first byte of 0xc0 or more is the RLP itself
/// (a block is a list); anything else is the hex of the RLP, with or without `0x`, quotes or a line end.
fn block_rlp(file: &[u8]) -> Result<Vec<u8>> {
    match file.first() {
        None => bail!("the block file is empty"),
        Some(b'{') => {
            let block: RpcBlock = serde_json::from_slice(file).context(
                "the block as JSON (a reply of eth_getBlockByNumber has types 0 to 4 only: read a block with a type 0x06 transaction through debug_getRawBlock)",
            )?;
            let block: alloy_consensus::Block<alloy_consensus::TxEnvelope> = block.into();
            Ok(alloy_rlp::encode(&block))
        }
        Some(b) if *b >= 0xc0 => Ok(file.to_vec()),
        Some(_) => {
            let text = std::str::from_utf8(file).context("the block file is neither RLP nor hex")?;
            let text = text.trim().trim_matches('"');
            hex::decode(text).context("the block is not hex")
        }
    }
}

/// The public part of the input for a block's RLP: the block as the guest reads it, the chain config, one optional key for each transaction.
fn public_input(rlp: &[u8], chain_config: ChainConfig) -> Result<Vec<u8>> {
    let mut rest = rlp;
    let block = OstiaBlock::decode(&mut rest).map_err(|e| anyhow!("the block does not decode as the guest's block: {e}"))?;
    if !rest.is_empty() {
        bail!("the block has {} bytes after its end", rest.len());
    }
    let mut again = Vec::with_capacity(rlp.len());
    block.encode(&mut again);
    if again != rlp {
        bail!("the block does not encode to the bytes it was read from, so the guest would read another block");
    }
    let public_keys = recover_keys(&block.body.transactions).context("the keys of the block's transactions")?;
    RethInputPublic { block, chain_config, public_keys }.serialize().context("the public input")
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = || anyhow!("usage: cze-make-input <block> <witness.json> <genesis.json> <out.bin> [<slices-prefix>]");
    let (block, witness, genesis, out, slices) = match <[String; 5]>::try_from(args.clone()) {
        Ok([a, b, c, d, e]) => (a, b, c, d, Some(e)),
        Err(_) => {
            let [a, b, c, d] = <[String; 4]>::try_from(args).map_err(|_| usage())?;
            (a, b, c, d, None)
        }
    };

    let rlp = block_rlp(&std::fs::read(&block).with_context(|| block.clone())?).context("block")?;
    let witness: ExecutionWitness = serde_json::from_slice(&std::fs::read(&witness)?).context("witness.json")?;
    let genesis: Genesis = serde_json::from_slice(&std::fs::read(&genesis)?).context("genesis.json")?;

    let public = public_input(&rlp, genesis.config)?;
    let witness = RethInputWitness::new(witness).serialize().context("the witness")?;
    let stdin = ZiskStdin::new();
    stdin.write_slice(&public);
    stdin.write_slice(&witness);
    stdin.save(&PathBuf::from(&out))?;
    if let Some(prefix) = slices {
        std::fs::write(format!("{prefix}.public"), &public).with_context(|| format!("{prefix}.public"))?;
        std::fs::write(format!("{prefix}.witness"), &witness).with_context(|| format!("{prefix}.witness"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use guest_reth::frame::OstiaTx;

    fn fixture(name: &str) -> Vec<u8> {
        let hex = std::fs::read_to_string(format!("{}/../../guest/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        hex::decode(hex.trim()).unwrap()
    }

    /// The guest's pinned bytes for a block: the input read back, the block as `debug_getRawBlock` returns it, and what the tool writes for it.
    fn made_from(name: &str) -> (Vec<u8>, RethInputPublic, Vec<u8>) {
        let pinned = fixture(name);
        let read = RethInputPublic::deserialize(&pinned).unwrap();
        let rlp = alloy_rlp::encode(&read.block);
        let made = public_input(&rlp, read.chain_config.clone()).unwrap();
        (pinned, read, made)
    }

    #[test]
    fn a_block_of_types_0_to_4_gives_the_guests_pinned_bytes() {
        let (pinned, read, made) = made_from("public-input-stock.hex");
        assert_eq!(made, pinned);
        assert!(read.public_keys.len() == 2 && read.public_keys.iter().all(Option::is_some));
    }

    #[test]
    fn a_block_with_a_frame_transaction_gives_the_guests_pinned_bytes_and_no_key_for_it() {
        let (pinned, read, made) = made_from("public-input-frame.hex");
        assert_eq!(made, pinned);
        assert!(matches!(read.block.body.transactions.as_slice(), [OstiaTx::Frame(_)]));
        assert_eq!(read.public_keys.len(), 1);
        assert!(read.public_keys[0].is_none());
    }

    #[test]
    fn a_block_of_both_kinds_pairs_a_key_with_each_stock_transaction_and_none_with_a_frame_transaction() {
        let (pinned, read, made) = made_from("public-input-mixed.hex");
        assert_eq!(made, pinned);
        let kinds: Vec<bool> = read.block.body.transactions.iter().map(|t| matches!(t, OstiaTx::Frame(_))).collect();
        assert_eq!(kinds, [true, false, true, false, true, true]);
        // Some exactly where the transaction is not a frame transaction.
        let keys: Vec<bool> = read.public_keys.iter().map(Option::is_some).collect();
        assert_eq!(keys, kinds.iter().map(|f| !f).collect::<Vec<_>>());
    }

    #[test]
    fn the_file_may_be_the_reply_as_hex_with_or_without_0x_and_quotes_or_the_bytes() {
        let rlp = alloy_rlp::encode(&RethInputPublic::deserialize(&fixture("public-input-frame.hex")).unwrap().block);
        let h = hex::encode(&rlp);
        for text in [format!("0x{h}"), format!("0x{h}\n"), h.clone(), format!("\"0x{h}\""), format!("  0x{h}  \n")] {
            assert_eq!(block_rlp(text.as_bytes()).unwrap(), rlp, "{text:.20}");
        }
        assert_eq!(block_rlp(&rlp).unwrap(), rlp);
        assert!(block_rlp(b"").is_err());
        assert!(block_rlp(b"0xzz").is_err());
        assert!(block_rlp(b"0xabc").is_err(), "an odd number of digits");
    }

    #[test]
    fn a_block_that_is_cut_short_or_has_bytes_after_it_or_is_not_a_block_is_refused() {
        let (_, read, _) = made_from("public-input-frame.hex");
        let rlp = alloy_rlp::encode(&read.block);
        let config = || read.chain_config.clone();
        assert!(public_input(&rlp[..rlp.len() - 1], config()).is_err());
        let mut longer = rlp.clone();
        longer.push(0);
        assert!(public_input(&longer, config()).unwrap_err().to_string().contains("after its end"));
        assert!(public_input(&[0x01], config()).is_err());
        assert!(public_input(&[0xc0], config()).is_err());
    }

    /// A reply of `eth_getBlockByNumber` with full transactions for the stock fixture's block, made with the RPC types, gives the raw block's bytes.
    #[test]
    fn a_reply_of_eth_get_block_by_number_gives_the_same_input_as_the_raw_block() {
        use alloy_consensus::{transaction::{Recovered, SignerRecoverable}, TxEnvelope};
        use alloy_eips::eip2718::{Decodable2718, Encodable2718};
        use alloy_rpc_types_eth::{BlockTransactions, Header as RpcHeader, Transaction as RpcTx};

        let read = RethInputPublic::deserialize(&fixture("public-input-stock.hex")).unwrap();
        let txs: Vec<RpcTx> = read
            .block
            .body
            .transactions
            .iter()
            .map(|t| {
                let OstiaTx::Eth(tx) = t else { panic!("a stock block") };
                let envelope = TxEnvelope::decode_2718(&mut tx.encoded_2718().as_slice()).unwrap();
                let signer = envelope.recover_signer().unwrap();
                RpcTx { inner: Recovered::new_unchecked(envelope, signer), block_hash: None, block_number: None, block_timestamp: None, transaction_index: None, effective_gas_price: None }
            })
            .collect();
        let rpc = RpcBlock {
            header: RpcHeader::new(read.block.header.clone()),
            uncles: read.block.body.ommers.iter().map(|o| o.hash_slow()).collect(),
            transactions: BlockTransactions::Full(txs),
            withdrawals: read.block.body.withdrawals.clone(),
        };
        let json = serde_json::to_vec(&rpc).unwrap();
        assert_eq!(block_rlp(&json).unwrap(), alloy_rlp::encode(&read.block));
        let from_json = public_input(&block_rlp(&json).unwrap(), read.chain_config.clone()).unwrap();
        assert_eq!(from_json, fixture("public-input-stock.hex"));
    }

    #[test]
    fn a_reply_of_eth_get_block_by_number_that_holds_a_frame_transaction_says_how_to_read_it() {
        let json = br#"{"hash":"0x00","transactions":[{"type":"0x6","hash":"0x00","from":"0x00"}]}"#;
        let err = format!("{:#}", block_rlp(json).unwrap_err());
        assert!(err.contains("debug_getRawBlock"), "{err}");
    }
}
