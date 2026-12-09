//! The guest's primitives: a block whose transactions are `OstiaTx` and whose receipts are `OstiaReceipt`.
//!
//! canton-zk-evm change (new file).

use alloy_consensus::{Block, BlockBody, Header};
use reth_primitives_traits::NodePrimitives;

use super::{receipt::OstiaReceipt, tx::OstiaTx};

/// A block of Ethereum's header and the guest's transactions.
pub type OstiaBlock = Block<OstiaTx, Header>;

/// A block body of the guest's transactions.
pub type OstiaBody = BlockBody<OstiaTx, Header>;

/// The guest's node primitives.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OstiaPrimitives;

impl NodePrimitives for OstiaPrimitives {
    type Block = OstiaBlock;
    type BlockHeader = Header;
    type BlockBody = OstiaBody;
    type SignedTx = OstiaTx;
    type Receipt = OstiaReceipt;
}
