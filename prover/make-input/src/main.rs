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
//!
//! Exit code: 0 when the input is made; 1 only when the tool refuses the block (it does not decode as the guest's block, has bytes after its end, does not encode
//! again to the bytes it was read from, or the key of a transaction cannot be recovered); 74 for everything else that stops it (usage, reading or writing a file,
//! JSON that does not parse, a block file that holds no block, as when `debug_getRawBlock` answered `null`). The builder blames a block's transactions only for 1.
use alloy_genesis::{ChainConfig, Genesis};
use alloy_primitives::hex;
use alloy_rlp::{Decodable, Encodable};
use alloy_rpc_types_debug::ExecutionWitness;
use alloy_rpc_types_eth::Block as RpcBlock;
use anyhow::{anyhow, Context};
use guest_reth::frame::OstiaBlock;
use guest_reth::{recover_keys, RethInputPublic, RethInputWitness};
use std::path::PathBuf;
use std::process::ExitCode;
use zisk_sdk::ZiskStdin;

/// Why the tool stopped: its verdict on the block, or something that says nothing about the block.
#[derive(Debug)]
enum Fail {
    /// The tool refuses this block (exit code 1).
    Verdict(anyhow::Error),
    /// Usage, a file, JSON, or no block at all (exit code 74): the block was never judged.
    Setup(anyhow::Error),
}

const VERDICT_CODE: u8 = 1;
const SETUP_CODE: u8 = 74;

impl Fail {
    fn code(&self) -> u8 {
        match self {
            Fail::Verdict(_) => VERDICT_CODE,
            Fail::Setup(_) => SETUP_CODE,
        }
    }
    fn error(&self) -> &anyhow::Error {
        match self {
            Fail::Verdict(e) | Fail::Setup(e) => e,
        }
    }
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:#}", self.error())
    }
}

type Result<T> = std::result::Result<T, Fail>;

/// Marks an error of a step that is not a judgment of the block.
trait Setup<T> {
    fn setup(self) -> Result<T>;
}

impl<T, E: Into<anyhow::Error>> Setup<T> for std::result::Result<T, E> {
    fn setup(self) -> Result<T> {
        self.map_err(|e| Fail::Setup(e.into()))
    }
}

/// The block's RLP from what the file holds: a JSON object is a reply of `eth_getBlockByNumber`; a first byte of 0xc0 or more is the RLP itself
/// (a block is a list); anything else is the hex of the RLP, with or without `0x`, quotes or a line end.
fn block_rlp(file: &[u8]) -> Result<Vec<u8>> {
    match file.first() {
        None => Err(Fail::Setup(anyhow!("the block file is empty"))),
        Some(b'{') => {
            let block: RpcBlock = serde_json::from_slice(file)
                .context("the block as JSON (a reply of eth_getBlockByNumber has types 0 to 4 only: read a block with a type 0x06 transaction through debug_getRawBlock)")
                .setup()?;
            let block: alloy_consensus::Block<alloy_consensus::TxEnvelope> = block.into();
            Ok(alloy_rlp::encode(&block))
        }
        Some(b) if *b >= 0xc0 => Ok(file.to_vec()),
        Some(_) => {
            let text = std::str::from_utf8(file).context("the block file is neither RLP nor hex").setup()?;
            let text = text.trim().trim_matches('"');
            if text == "null" {
                return Err(Fail::Setup(anyhow!("the block file holds null: the node has no such block")));
            }
            hex::decode(text).context("the block is not hex").setup()
        }
    }
}

/// The public part of the input for a block's RLP: the block as the guest reads it, the chain config, one optional key for each transaction.
/// What is refused here is the tool's verdict on the block.
fn public_input(rlp: &[u8], chain_config: ChainConfig) -> Result<Vec<u8>> {
    let verdict = |e: anyhow::Error| Fail::Verdict(e);
    let mut rest = rlp;
    let block = OstiaBlock::decode(&mut rest).map_err(|e| verdict(anyhow!("the block does not decode as the guest's block: {e}")))?;
    if !rest.is_empty() {
        return Err(verdict(anyhow!("the block has {} bytes after its end", rest.len())));
    }
    let mut again = Vec::with_capacity(rlp.len());
    block.encode(&mut again);
    if again != rlp {
        return Err(verdict(anyhow!("the block does not encode to the bytes it was read from, so the guest would read another block")));
    }
    let public_keys = recover_keys(&block.body.transactions).context("the keys of the block's transactions").map_err(verdict)?;
    RethInputPublic { block, chain_config, public_keys }.serialize().context("the public input").setup()
}

fn run(args: Vec<String>) -> Result<()> {
    let usage = || Fail::Setup(anyhow!("usage: cze-make-input <block> <witness.json> <genesis.json> <out.bin> [<slices-prefix>]"));
    let (block, witness, genesis, out, slices) = match <[String; 5]>::try_from(args.clone()) {
        Ok([a, b, c, d, e]) => (a, b, c, d, Some(e)),
        Err(_) => {
            let [a, b, c, d] = <[String; 4]>::try_from(args).map_err(|_| usage())?;
            (a, b, c, d, None)
        }
    };

    let rlp = block_rlp(&std::fs::read(&block).with_context(|| block.clone()).setup()?)?;
    let witness: ExecutionWitness = serde_json::from_slice(&std::fs::read(&witness).with_context(|| witness.clone()).setup()?).context("witness.json").setup()?;
    let genesis: Genesis = serde_json::from_slice(&std::fs::read(&genesis).with_context(|| genesis.clone()).setup()?).context("genesis.json").setup()?;

    let public = public_input(&rlp, genesis.config)?;
    let witness = RethInputWitness::new(witness).serialize().context("the witness").setup()?;
    let stdin = ZiskStdin::new();
    stdin.write_slice(&public);
    stdin.write_slice(&witness);
    stdin.save(&PathBuf::from(&out)).context(out.clone()).setup()?;
    if let Some(prefix) = slices {
        std::fs::write(format!("{prefix}.public"), &public).with_context(|| format!("{prefix}.public")).setup()?;
        std::fs::write(format!("{prefix}.witness"), &witness).with_context(|| format!("{prefix}.witness")).setup()?;
    }
    Ok(())
}

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(fail) => {
            eprintln!("Error: {fail}");
            ExitCode::from(fail.code())
        }
    }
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

    #[test]
    fn only_the_verdict_on_the_block_has_code_1_and_a_file_that_holds_no_block_has_the_setup_code() {
        let (_, read, _) = made_from("public-input-frame.hex");
        let rlp = alloy_rlp::encode(&read.block);
        let config = || read.chain_config.clone();
        assert_eq!(public_input(&rlp[..rlp.len() - 1], config()).unwrap_err().code(), VERDICT_CODE);
        assert_eq!(public_input(&[rlp.clone(), vec![0]].concat(), config()).unwrap_err().code(), VERDICT_CODE);
        for file in [&b"null"[..], b"null\n", b"\"null\"", b"", b"0xzz", b"{not json"] {
            assert_eq!(block_rlp(file).unwrap_err().code(), SETUP_CODE, "{file:?}");
        }
        assert_eq!(SETUP_CODE, 74);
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
