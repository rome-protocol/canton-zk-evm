//! The text of a refused frame transaction: the name of the rule.
//!
//! canton-zk-evm change (new file). An engine turns an `Error` of the core crate into the invalid-transaction error
//! whose text is the variant's name (`WrongNonce`, `InsufficientMaxFee`, `ClaimFailed`, and so on), never into a halted
//! receipt. The guest's panic then reads `EVM reported invalid transaction (<hash>): <name>`. The rules the guest
//! decides itself, outside the core crate, have the names of `AdapterRule`.

use ostia_frames::Error as CoreRule;

/// A rule of the guest's own, outside the core crate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdapterRule {
    /// A frame transaction in a block before the first rule set's time, or on a chain with no `ostiaFrames`.
    NotActive,
    /// The transaction's sender field is not the sender the block gives it.
    SenderMismatch,
    /// A frame transaction that does not fit what is left of the block's gas (`fits_block`).
    BlockGasReservation,
    /// The block's own `StatelessSender` pairing: a frame transaction has no key, any other has one.
    KeyPairing,
}

/// The name that the invalid-transaction error carries.
pub fn rule_name(rule: &CoreRule) -> String {
    format!("{rule:?}")
}

/// The name of an adapter rule.
pub fn adapter_name(rule: AdapterRule) -> String {
    format!("{rule:?}")
}
