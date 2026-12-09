//! Frame transactions (EIP-8141 as pinned, with Ostia's profile) in the guest: the type `0x06` transaction and its receipt, the
//! EVM that runs it on revm 38, and the block executor and EVM configuration around them.
//!
//! canton-zk-evm change (new folder). Every rule that decides validity, hashes, gas and payment is the core crate's
//! (`../../../../../frames`); this folder is the adapter, which runs each frame in the EVM and carries the rules that live
//! there. The README of the guest lists them.

pub mod chain;
pub mod config;
pub mod error;
pub mod evm;
pub mod executor;
pub mod factory;
pub mod ops;
pub mod precompiles;
pub mod primitives;
pub mod receipt;
pub mod run;
pub mod tx;

pub use config::OstiaEvmConfig;
pub use evm::OstiaEvm;
pub use factory::OstiaGuestFactory;
pub use primitives::{OstiaBlock, OstiaPrimitives};
pub use receipt::{FrameReceipt, OstiaReceipt};
pub use tx::{FrameTransaction, OstiaTx};
