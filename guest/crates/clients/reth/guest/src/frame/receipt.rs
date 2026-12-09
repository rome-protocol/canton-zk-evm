//! The guest's receipt: Ethereum's own for types 0 to 4, and the frame transaction's, which has the shape the
//! EIP gives it and not a status and a bloom of its own.
//!
//! canton-zk-evm change (new file). A type `0x06` receipt is `0x06 || rlp([cumulative_gas_used, payer, [[status,
//! [execution, state], logs], ...]])`. The bytes are made by the core crate's `encode_receipt`, the one function that
//! makes them; the trait impls here call it and ignore the bloom the traits hand in.

use alloy_consensus::{
    Eip2718EncodableReceipt, InMemorySize, RlpDecodableReceipt, RlpEncodableReceipt, TxReceipt, Typed2718,
};
use alloy_consensus::{ReceiptWithBloom, Eip658Value};
use alloy_primitives::{logs_bloom, Address, Bloom, Log};
use alloy_rlp::{BufMut, Decodable, Encodable, Header};
use ostia_frames::{encode_receipt, receipt_len, FrameReceipt as CoreFrame, Status, FRAME_TX_TYPE};
use reth_ethereum_primitives::Receipt as EthReceipt;
use serde::{Deserialize, Serialize};

/// What a frame left in the receipt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameEntry {
    /// 0 failed, 1 succeeded, 2 skipped.
    pub status: u8,
    /// Execution gas used by the frame.
    pub gas_used: u64,
    /// How many of the receipt's logs the frame emitted: the first frame's are the first logs.
    pub log_count: usize,
}

/// The receipt of a frame transaction.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameReceipt {
    /// The block's gas used up to and including this transaction.
    pub cumulative_gas_used: u64,
    /// Who paid.
    pub payer: Address,
    /// One entry for each frame.
    pub frames: Vec<FrameEntry>,
    /// The logs of all frames, in frame order.
    pub logs: Vec<Log>,
}

impl FrameReceipt {
    /// `0x06 || rlp(payload)`.
    pub fn encoded(&self) -> Vec<u8> {
        // The RLP of each frame's log list.
        let mut lists: Vec<Vec<u8>> = Vec::with_capacity(self.frames.len());
        let mut at = 0;
        for f in &self.frames {
            let logs = &self.logs[at..at + f.log_count];
            at += f.log_count;
            let mut out = Vec::new();
            alloy_rlp::encode_list::<Log, Log>(logs, &mut out);
            lists.push(out);
        }
        let frames: Vec<CoreFrame<'_>> = self
            .frames
            .iter()
            .zip(&lists)
            .map(|(f, logs)| CoreFrame {
                status: match f.status {
                    0 => Status::Failure,
                    1 => Status::Success,
                    _ => Status::Skipped,
                },
                gas_used_execution: f.gas_used,
                gas_used_state: 0,
                logs_rlp: logs,
            })
            .collect();
        let n = receipt_len(self.cumulative_gas_used, &self.payer.0, &frames);
        let mut out = vec![0u8; n];
        let written = encode_receipt(self.cumulative_gas_used, &self.payer.0, &frames, &mut out)
            .expect("the buffer is the length the crate gave");
        debug_assert_eq!(written, n);
        out
    }

    /// 1 when no frame has status 0: the one status the RPC derives.
    pub fn succeeded(&self) -> bool {
        self.frames.iter().all(|f| f.status != 0)
    }
}

/// A block's receipt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OstiaReceipt {
    /// Types 0 to 4, as Ethereum's.
    Eth(EthReceipt),
    /// Type `0x06`.
    Frame(FrameReceipt),
}

impl TxReceipt for OstiaReceipt {
    type Log = Log;

    fn status_or_post_state(&self) -> Eip658Value {
        match self {
            Self::Eth(r) => r.status_or_post_state(),
            Self::Frame(r) => r.succeeded().into(),
        }
    }

    fn status(&self) -> bool {
        match self {
            Self::Eth(r) => r.status(),
            Self::Frame(r) => r.succeeded(),
        }
    }

    fn bloom(&self) -> Bloom {
        match self {
            Self::Eth(r) => r.bloom(),
            Self::Frame(r) => logs_bloom(r.logs.iter()),
        }
    }

    fn cumulative_gas_used(&self) -> u64 {
        match self {
            Self::Eth(r) => r.cumulative_gas_used(),
            Self::Frame(r) => r.cumulative_gas_used,
        }
    }

    fn logs(&self) -> &[Log] {
        match self {
            Self::Eth(r) => r.logs(),
            Self::Frame(r) => &r.logs,
        }
    }

    fn into_logs(self) -> Vec<Log> {
        match self {
            Self::Eth(r) => r.into_logs(),
            Self::Frame(r) => r.logs,
        }
    }
}

impl Typed2718 for OstiaReceipt {
    fn ty(&self) -> u8 {
        match self {
            Self::Eth(r) => r.ty(),
            Self::Frame(_) => FRAME_TX_TYPE,
        }
    }
}

impl Eip2718EncodableReceipt for OstiaReceipt {
    fn eip2718_encoded_length_with_bloom(&self, bloom: &Bloom) -> usize {
        match self {
            Self::Eth(r) => r.eip2718_encoded_length_with_bloom(bloom),
            Self::Frame(r) => r.encoded().len(),
        }
    }

    fn eip2718_encode_with_bloom(&self, bloom: &Bloom, out: &mut dyn BufMut) {
        match self {
            Self::Eth(r) => r.eip2718_encode_with_bloom(bloom, out),
            // The payload has no bloom: the one handed in is ignored.
            Self::Frame(r) => out.put_slice(&r.encoded()),
        }
    }
}

impl RlpEncodableReceipt for OstiaReceipt {
    fn rlp_encoded_length_with_bloom(&self, bloom: &Bloom) -> usize {
        match self {
            Self::Eth(r) => r.rlp_encoded_length_with_bloom(bloom),
            Self::Frame(r) => {
                let n = r.encoded().len();
                Header { list: false, payload_length: n }.length() + n
            }
        }
    }

    fn rlp_encode_with_bloom(&self, bloom: &Bloom, out: &mut dyn BufMut) {
        match self {
            Self::Eth(r) => r.rlp_encode_with_bloom(bloom, out),
            Self::Frame(r) => {
                let bytes = r.encoded();
                Header { list: false, payload_length: bytes.len() }.encode(out);
                out.put_slice(&bytes);
            }
        }
    }
}

/// Types 0 to 4 only: the plain decoding has no type byte for `0x06` to be told by.
impl RlpDecodableReceipt for OstiaReceipt {
    fn rlp_decode_with_bloom(buf: &mut &[u8]) -> alloy_rlp::Result<ReceiptWithBloom<Self>> {
        let ReceiptWithBloom { receipt, logs_bloom } = EthReceipt::rlp_decode_with_bloom(buf)?;
        Ok(ReceiptWithBloom { receipt: Self::Eth(receipt), logs_bloom })
    }
}

impl Encodable for OstiaReceipt {
    fn encode(&self, out: &mut dyn BufMut) {
        match self {
            Self::Eth(r) => r.encode(out),
            Self::Frame(r) => {
                let bytes = r.encoded();
                Header { list: false, payload_length: bytes.len() }.encode(out);
                out.put_slice(&bytes);
            }
        }
    }

    fn length(&self) -> usize {
        match self {
            Self::Eth(r) => r.length(),
            Self::Frame(r) => {
                let n = r.encoded().len();
                Header { list: false, payload_length: n }.length() + n
            }
        }
    }
}

impl Decodable for OstiaReceipt {
    fn decode(buf: &mut &[u8]) -> alloy_rlp::Result<Self> {
        Ok(Self::Eth(EthReceipt::decode(buf)?))
    }
}

impl InMemorySize for OstiaReceipt {
    fn size(&self) -> usize {
        match self {
            Self::Eth(r) => r.size(),
            Self::Frame(r) => {
                core::mem::size_of::<FrameReceipt>() + r.frames.len() * core::mem::size_of::<FrameEntry>() + r.logs.iter().map(|l| l.size()).sum::<usize>()
            }
        }
    }
}
