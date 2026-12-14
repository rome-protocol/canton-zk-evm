//! What the six frame instructions need from the transaction that is running, kept in the EVM context's `chain`.
//!
//! canton-zk-evm change (new file). The approval context (`sender_approved`, `payer`) is not here: it lives in the
//! journal, as two transient-storage slots of `ENTRY_POINT`'s address, so that a revert of any enclosing call, of a
//! frame or of an atomic batch restores it with the state that produced it (AR6). Code cannot see the slots: only code
//! whose `ADDRESS` is `ENTRY_POINT` reads that address's transient storage, and no code is ever there.

use alloy_primitives::{Address, Bytes, B256, U256};
use ostia_frames::{Approval, ClaimSet, FrameLoop, FrameTx, Rules, ENTRY_POINT};
use revm::context_interface::JournalTr;

/// The running frame transaction.
pub struct Active {
    /// `0x06 || rlp(payload)`: the bytes `tx` borrows from. Never read: the unsafe lifetime of `tx` (in `run.rs`) depends on this field keeping the buffer alive.
    pub(super) _raw: Bytes,
    /// The transaction, decoded once when it began (the node's `ActiveTx` does the same). It borrows from `raw`, which this struct keeps and never replaces:
    /// read it through `tx()`, which shortens the lifetime.
    pub(super) tx: FrameTx<'static>,
    /// The signature hash.
    pub sig_hash: [u8; 32],
    /// The claims of the proof frames, for `HASCLAIM`.
    pub claims: ClaimSet,
    /// The frame loop: statuses and gas of the frames done, for `FRAMEPARAM`.
    pub lp: FrameLoop,
    /// The index of the frame that is executing, at every call depth.
    pub cur: usize,
    /// What `GASPRICE` returns in every frame.
    pub gas_price: U256,
    /// What `APPROVE` with payment takes from the payer.
    pub max_cost: U256,
    /// The transaction's sender.
    pub sender: Address,
}

impl Active {
    /// The transaction's fields, as decoded when it began.
    pub fn tx(&self) -> &FrameTx<'_> {
        &self.tx
    }
}

/// The EVM context's chain value.
#[derive(Default)]
pub struct FrameChain {
    /// `Some` while a frame transaction runs: the six instructions halt otherwise.
    pub active: Option<Box<Active>>,
    /// The rules in force at the block (set in `OstiaEvm::new`): a call to a protocol verifier they hold does not follow a delegation.
    pub rules: Option<Rules>,
    /// The addresses of the active precompiles: the only addresses a `STATICCALL` in the pure context may call.
    pub precompiles: Vec<Address>,
}

impl core::fmt::Debug for FrameChain {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FrameChain").field("active", &self.active.is_some()).finish()
    }
}

/// `ENTRY_POINT` as an address.
pub fn entry_point() -> Address {
    Address::from(ENTRY_POINT)
}

const SLOT_APPROVED: U256 = U256::ZERO;
const SLOT_PAYER: U256 = U256::from_limbs([1, 0, 0, 0]);
/// Bit 160 marks a stored payer, so that the zero address can be one.
const PAYER_SET: U256 = U256::from_limbs([0, 0, 1 << 32, 0]);

/// The approval context, as the journal holds it now.
pub fn read_approval<J: JournalTr>(journal: &mut J) -> Approval {
    let ep = entry_point();
    let approved = journal.tload(ep, SLOT_APPROVED) != U256::ZERO;
    let payer = journal.tload(ep, SLOT_PAYER);
    Approval {
        sender_approved: approved,
        payer: if payer.is_zero() {
            None
        } else {
            Some(Address::from_word(B256::from(payer)).0 .0)
        },
    }
}

/// Writes the approval context into the journal.
pub fn write_approval<J: JournalTr>(journal: &mut J, a: &Approval) {
    let ep = entry_point();
    journal.tstore(ep, SLOT_APPROVED, U256::from(a.sender_approved as u8));
    let payer = match a.payer {
        Some(p) => U256::from_be_slice(&p) | PAYER_SET,
        None => U256::ZERO,
    };
    journal.tstore(ep, SLOT_PAYER, payer);
}
