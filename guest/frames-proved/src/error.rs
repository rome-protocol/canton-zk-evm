// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! The one error type. Every `Err` of a transaction means the transaction is invalid; in a block,
//! the block is invalid.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RlpError {
    Truncated,
    TrailingBytes,
    NonCanonicalInt,
    NonCanonicalLength,
    WrongShape,
    TooLong,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FrameError {
    // decode
    WrongType,
    Rlp(RlpError),
    InvalidMode,
    InvalidFlags,
    NonceTooHigh,
    BufferTooSmall,
    // static rules and the profile
    NonceKeysNotEmpty,
    FrameCount,
    BadTarget,
    ValueOnNonSender,
    TotalFrameGasOverflow,
    ProofNotLeading,
    ProofFlags,
    ProofStateGas,
    ProofDataShort,
    ProofKeyZero,
    FlagsReserved,
    ApproveExecutionTarget,
    AtomicOnVerify,
    AtomicLast,
    AtomicBeforeVerify,
    ApproveScopeInBatch,
    GasCapExceeded,
    StateLimitNotZero,
    BlobsNotEmpty,
    BadBlobHash,
    ExpiryFlags,
    ExpiryValue,
    ExpiryState,
    ExpiryDataLength,
    ExpiryMultiple,
    // start, loop and settlement
    WrongChainId,
    WrongNonce,
    InsufficientMaxFee,
    SenderBeforeApproval,
    VerifyFailed,
    ClaimFailed,
    NoPayer,
    /// Defensive: a sum that cannot occur after `static_checks`.
    Overflow,
}
