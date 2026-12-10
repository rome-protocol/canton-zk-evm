// Type 0x06 (EIP-8141 frame) transactions: the bytes, the signature hash and the transaction hash, as the node's frame crate writes them
// (guest/frames/src/tx.rs; explorer/server/frame-tx.ts reads the same bytes). guest/frames/vectors/eip8141-transaction-hash-vectors.json is replayed in frame-tx.test.mjs.
//   tx     { chainId, nonce, sender, frames, maxFee, maxPriorityFee, blobs? }   (numbers are BigInt, addresses and bytes are 0x hex)
//   frame  { mode, flags, target (null: the sender), execLimit, stateLimit?, value?, data }
import { encodeRlp, keccak256, toBeHex, getBytes, hexlify, concat } from "ethers";

export const FRAME_TX_TYPE = "0x06";
export const MODE = { default: 0, verify: 1, sender: 2, proof: 3 };
const num = (v) => (BigInt(v ?? 0) === 0n ? "0x" : toBeHex(v));

/** A proof frame's data is the claim (its first 64 bytes) and then the proof; the signature hash holds the claim and the proof's length only. */
const proofLen = (data) => Math.max(getBytes(data).length - 64, 0);
const frameItem = (f, elide) => [
  num(f.mode), num(f.flags), f.target ?? "0x", [num(f.execLimit), num(f.stateLimit)], num(f.value),
  elide && f.mode === MODE.proof ? [hexlify(getBytes(f.data).slice(0, 64)), num(proofLen(f.data))] : f.data,
];
const body = (tx, elide) => encodeRlp([num(tx.chainId), [], num(tx.nonce), tx.sender, tx.frames.map((f) => frameItem(f, elide)), [num(tx.maxFee), num(tx.maxPriorityFee)], tx.blobs ?? []]);

export const encodeFrameTx = (tx) => concat([FRAME_TX_TYPE, body(tx, false)]);
export const sigHash = (tx) => keccak256(concat([FRAME_TX_TYPE, body(tx, true)]));

/** What the node's JSON-RPC calls the transaction's hash: keccak(0x06 || rlp([sig_hash, witness_hash])), the witness hash covering each proof's bytes after its claim. */
export function txHash(tx) {
  const digests = tx.frames.filter((f) => f.mode === MODE.proof).map((f) => keccak256(getBytes(f.data).slice(64)));
  return keccak256(concat([FRAME_TX_TYPE, encodeRlp([sigHash(tx), keccak256(concat(digests))])]));
}
