import { keccak256 } from "viem";
import { IndexerStop } from "./errors.ts";
import { decodeFrameTx, FRAME_TX_TYPE, txHash } from "../frame-tx.ts";

interface Item { start: number; end: number; payload: number; list: boolean }

/** The RLP item that starts at `i`: where it starts and ends, where its payload starts, and whether it is a list. */
function item(b: Uint8Array, i: number): Item {
  const p = b[i];
  if (p === undefined) throw new Error("the RLP ends inside an item");
  let item: Item;
  if (p < 0x80) item = { start: i, end: i + 1, payload: i, list: false };
  else if (p < 0xb8) item = { start: i, end: i + 1 + p - 0x80, payload: i + 1, list: false };
  else if (p < 0xc0 || p >= 0xf8) {
    const n = p - (p < 0xc0 ? 0xb7 : 0xf7);
    if (i + 1 + n > b.length) throw new Error("the RLP ends inside an item's length");
    let len = 0;
    for (let k = 0; k < n; k++) len = len * 256 + (b[i + 1 + k] as number);
    item = { start: i, end: i + 1 + n + len, payload: i + 1 + n, list: p >= 0xc0 };
  } else item = { start: i, end: i + 1 + p - 0xc0, payload: i + 1, list: true };
  if (item.end > b.length) throw new Error("the RLP ends inside an item");
  return item;
}

function frameHash(content: Uint8Array): string {
  try {
    return txHash(decodeFrameTx(content));
  } catch {
    return keccak256(content);
  }
}

/**
 * The transactions in a block record's `txsHex` (an RLP list, as the block holds it), in order, each as the bytes that are hashed: a legacy transaction is a list of its own and is taken whole; a typed
 * transaction (EIP-2718) is a byte string whose content is the type byte and the payload. An empty field is a block with no transactions. Throws an Error when the list cannot be read.
 */
export function transactionBytes(txs: Uint8Array): Uint8Array[] {
  if (txs.length === 0) return [];
  const top = item(txs, 0);
  if (!top.list || top.end !== txs.length) throw new Error("it is not one RLP list");
  const out: Uint8Array[] = [];
  for (let at = top.payload; at < top.end; ) {
    const it = item(txs, at);
    out.push(txs.subarray(it.list ? it.start : it.payload, it.end));
    at = it.end;
  }
  return out;
}

/**
 * The hashes of the transactions in a block record's `txsHex`, in order (`transactionBytes`), each the hash of its bytes, except for a type 0x06 (frame) transaction, whose hash is the EIP's (the hash of its signature
 * hash and its proofs' digests), which reth also gives. A type 0x06 that cannot be read is hashed as any other, so it does not match reth's hash and the block stops at C3.
 */
export function transactionHashes(txsHex: string, number: number): string[] {
  try {
    return transactionBytes(Uint8Array.from(Buffer.from(txsHex, "hex"))).map((b) => (b[0] === FRAME_TX_TYPE ? frameHash(b) : keccak256(b)));
  } catch (e) {
    throw new IndexerStop("C3", `block ${number}: the record's transaction list cannot be read (${(e as Error).message})`, number);
  }
}
