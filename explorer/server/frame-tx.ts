import { keccak256, type Hex } from "viem";
import { isHexBytes } from "./hex.ts";

/**
 * A reader for type 0x06 (EIP-8141 frame) transactions: the strict canonical RLP decoding, the signature hash, the transaction hash and the gas and fee terms.
 * The sender is the transaction's own field: nothing is recovered from a signature, because a frame transaction has none.
 *
 * It follows the frame crate's `decode` rule for rule, error for error (the crate's vector file is replayed in frame-tx.test.ts). It differs in one way, and only
 * toward being more permissive: `decodeFrameTx` does not apply the static rules or the profile (a frame count of 0, a state limit, a blob hash, a mode that is not allowed
 * with a flag), which the node decides; `staticCheck` applies them, for a caller that wants to refuse such a transaction before it spends anything. It computes no hash for a transaction with nonce keys, as the crate does not.
 */

export const FRAME_TX_TYPE = 0x06;
const MAX_FRAMES = 64;
const INTRINSIC = 12_000n, PER_FRAME = 475n, VALUE_COST = 6_000n, STANDARD_TOKEN = 4n, FLOOR_TOKEN = 10n;
const MAX_U64 = (1n << 64n) - 1n;
const MAX_U256 = (1n << 256n) - 1n;

/** `code` is the frame crate's error name: "WrongType", "Rlp(Truncated)", "InvalidMode", ... */
export class FrameTxError extends Error {
  code: string;
  constructor(code: string) { super(`not a frame transaction this chain can read: ${code}`); this.code = code; }
}
const rlpError = (name: string) => new FrameTxError(`Rlp(${name})`);

export interface Frame {
  /** 0 default, 1 verify, 2 sender, 3 proof. */
  mode: number;
  flags: number;
  /** Null is the sender. */
  target: string | null;
  execLimit: bigint;
  stateLimit: bigint;
  value: bigint;
  data: Uint8Array;
}

export interface FrameTx {
  chainId: bigint;
  nonceKeysLen: number;
  nonce: bigint;
  /** Lowercase 0x address, as the transaction names it. */
  sender: string;
  frames: Frame[];
  maxFee: bigint;
  maxPriorityFeePerGas: bigint;
  blobCount: number;
  blobRaw: Uint8Array;
}

// ---- strict RLP reading ----

type Item = { list: boolean; payload: Uint8Array; rest: Uint8Array };

function readItem(buf: Uint8Array): Item {
  const b = buf[0];
  if (b === undefined) throw rlpError("Truncated");
  if (b < 0x80) return { list: false, payload: buf.subarray(0, 1), rest: buf.subarray(1) };
  let list: boolean, hdr: number, len: bigint;
  if (b <= 0xb7 || (b >= 0xc0 && b <= 0xf7)) {
    list = b >= 0xc0;
    hdr = 1;
    len = BigInt(b - (list ? 0xc0 : 0x80));
  } else {
    list = b >= 0xc0;
    const n = b - (list ? 0xf7 : 0xb7);
    if (buf.length - 1 < n) throw rlpError("Truncated");
    const bytes = buf.subarray(1, 1 + n);
    if (bytes[0] === 0) throw rlpError("NonCanonicalLength");
    len = 0n;
    for (const x of bytes) len = (len << 8n) | BigInt(x);
    if (len < 56n) throw rlpError("NonCanonicalLength");
    hdr = 1 + n;
  }
  if (buf.length < hdr || len > BigInt(buf.length - hdr)) throw rlpError("Truncated");
  const end = hdr + Number(len);
  const payload = buf.subarray(hdr, end);
  if (!list && b === 0x81 && payload[0]! < 0x80) throw rlpError("NonCanonicalLength");
  return { list, payload, rest: buf.subarray(end) };
}

class Cursor {
  buf: Uint8Array;
  constructor(buf: Uint8Array) { this.buf = buf; }
  next(): Item {
    if (this.buf.length === 0) throw rlpError("WrongShape");
    const it = readItem(this.buf);
    this.buf = it.rest;
    return it;
  }
  str(): Uint8Array { const it = this.next(); if (it.list) throw rlpError("WrongShape"); return it.payload; }
  list(): Uint8Array { const it = this.next(); if (!it.list) throw rlpError("WrongShape"); return it.payload; }
  /** An integer's bytes with no leading zero. */
  int(): Uint8Array { const s = this.str(); if (s[0] === 0) throw rlpError("NonCanonicalInt"); return s; }
  /** At most 64 bits; null when it has more bytes than that. */
  u64(): bigint | null { const s = this.int(); return s.length > 8 ? null : toBig(s); }
  u256(): bigint { const s = this.int(); if (s.length > 32) throw rlpError("TooLong"); return toBig(s); }
  end(): void { if (this.buf.length !== 0) throw rlpError("WrongShape"); }
}

const toBig = (s: Uint8Array): bigint => { let v = 0n; for (const x of s) v = (v << 8n) | BigInt(x); return v; };
const hexOf = (b: Uint8Array): Hex => `0x${Buffer.from(b).toString("hex")}`;

function decodeFrame(c: Cursor): Frame {
  const mode = c.u64();
  if (mode === null || mode > 3n) throw new FrameTxError("InvalidMode");
  const flags = c.u64();
  if (flags === null || flags > 7n) throw new FrameTxError("InvalidFlags");
  const t = c.str();
  if (t.length !== 0 && t.length !== 20) throw rlpError("WrongShape");
  const lim = new Cursor(c.list());
  const execLimit = lim.u64();
  if (execLimit === null) throw new FrameTxError("TotalFrameGasOverflow");
  const stateLimit = lim.u64();
  if (stateLimit === null) throw new FrameTxError("TotalFrameGasOverflow");
  lim.end();
  const value = c.u256();
  const data = c.str();
  c.end();
  return { mode: Number(mode), flags: Number(flags), target: t.length === 0 ? null : hexOf(t), execLimit, stateLimit, value, data };
}

/** Decodes `0x06 || rlp(payload)`. Throws a FrameTxError named as the frame crate names it. */
export function decodeFrameTx(envelope: Uint8Array): FrameTx {
  if (envelope[0] !== FRAME_TX_TYPE) throw new FrameTxError("WrongType");
  const top = readItem(envelope.subarray(1));
  if (top.rest.length !== 0) throw rlpError("TrailingBytes");
  if (!top.list) throw rlpError("WrongShape");
  const p = new Cursor(top.payload);
  const chainId = p.u256();
  const keys = new Cursor(p.list());
  let nonceKeysLen = 0;
  while (keys.buf.length > 0) { keys.int(); nonceKeysLen++; }
  const nonce = p.u64();
  if (nonce === null) throw new FrameTxError("NonceTooHigh");
  const sender = p.str();
  if (sender.length !== 20) throw rlpError("WrongShape");
  const framesList = new Cursor(p.list());
  const fees = new Cursor(p.list());
  const blobRaw = p.list();
  p.end();
  const frames: Frame[] = [];
  while (framesList.buf.length > 0) {
    if (frames.length === MAX_FRAMES) throw new FrameTxError("FrameCount");
    frames.push(decodeFrame(new Cursor(framesList.list())));
  }
  const maxFee = fees.u256();
  const maxPriorityFeePerGas = fees.u256();
  fees.end();
  const blobs = new Cursor(blobRaw);
  let blobCount = 0;
  while (blobs.buf.length > 0) { blobs.str(); blobCount++; }
  return { chainId, nonceKeysLen, nonce, sender: hexOf(sender), frames, maxFee, maxPriorityFeePerGas, blobCount, blobRaw };
}

// ---- RLP writing, for the hashes ----

const cat = (parts: Uint8Array[]): Uint8Array => Buffer.concat(parts);
function header(base: number, n: number): Uint8Array {
  if (n < 56) return Uint8Array.of(base + n);
  const be = n.toString(16).padStart(Math.ceil(n.toString(16).length / 2) * 2, "0");
  return cat([Uint8Array.of(base + 55 + be.length / 2), Buffer.from(be, "hex")]);
}
const bytes = (d: Uint8Array): Uint8Array => (d.length === 1 && d[0]! < 0x80 ? d : cat([header(0x80, d.length), d]));
const list = (items: Uint8Array[]): Uint8Array => { const body = cat(items); return cat([header(0xc0, body.length), body]); };
function uint(v: bigint): Uint8Array {
  if (v === 0n) return bytes(new Uint8Array());
  const h = v.toString(16);
  return bytes(Buffer.from(h.length % 2 ? "0" + h : h, "hex"));
}
const addr = (a: string): Uint8Array => bytes(Buffer.from(a.slice(2), "hex"));

/** The claim (the first 64 bytes) and the proof (the rest) of a proof frame's data. */
export const split = (d: Uint8Array): [Uint8Array, Uint8Array] => [d.subarray(0, Math.min(d.length, 64)), d.subarray(Math.min(d.length, 64))];

function encode(tx: FrameTx, elide: boolean): Uint8Array {
  if (tx.nonceKeysLen !== 0) throw new FrameTxError("NonceKeysNotEmpty");
  if (tx.frames.length > MAX_FRAMES) throw new FrameTxError("FrameCount");
  const frames = tx.frames.map((f) => {
    let data: Uint8Array;
    if (elide && f.mode === 3) {
      const [claim, proof] = split(f.data);
      data = list([bytes(claim), uint(BigInt(proof.length))]);
    } else data = bytes(f.data);
    return list([uint(BigInt(f.mode)), uint(BigInt(f.flags)), f.target === null ? bytes(new Uint8Array()) : addr(f.target), list([uint(f.execLimit), uint(f.stateLimit)]), uint(f.value), data]);
  });
  return cat([Uint8Array.of(FRAME_TX_TYPE), list([uint(tx.chainId), list([]), uint(tx.nonce), addr(tx.sender), list(frames), list([uint(tx.maxFee), uint(tx.maxPriorityFeePerGas)]), list([tx.blobRaw])])]);
}

/** The transaction as its bytes, `0x06 || rlp(payload)` (for tests that build a transaction from another). */
export const encodeFrameTx = (tx: FrameTx): Uint8Array => encode(tx, false);

/** `keccak(0x06 || rlp(tx'))`, `tx'` with each proof frame's data replaced by `[claim, len(proof)]`. */
export function sigHash(tx: FrameTx): Hex { return keccak256(encode(tx, true)); }

/** The identifying hash from the signature hash and the proofs' digests alone: a stripped transaction keeps its hash. */
export function txHashFromDigests(sig: Hex, digests: Hex[]): Hex {
  const witness = keccak256(cat(digests.map((d) => Buffer.from(d.slice(2), "hex"))));
  return keccak256(cat([Uint8Array.of(0x06, 0xf8, 0x42, 0xa0), Buffer.from(sig.slice(2), "hex"), Uint8Array.of(0xa0), Buffer.from(witness.slice(2), "hex")]));
}

/** `keccak(0x06 || rlp([sig_hash, witness_hash]))`: what JSON-RPC calls the transaction's hash. */
export function txHash(tx: FrameTx): Hex {
  const digests = tx.frames.filter((f) => f.mode === 3).map((f) => keccak256(split(f.data)[1]));
  return txHashFromDigests(sigHash(tx), digests);
}

// ---- gas and fees ----

export interface Anchors { intrinsic: bigint; floor: bigint; standard: bigint; maxGas: bigint }

const tokens = (d: Uint8Array): bigint => { let t = 0n; for (const b of d) t += b === 0 ? 1n : 4n; return t; };
const fit = (v: bigint): bigint => { if (v > MAX_U64) throw new FrameTxError("Overflow"); return v; };

const EXPIRY_VERIFIER = "0x81413f0cf12e9b6a49b1d0439e081c577d57ffff";
const EXPIRY_DATA_LENGTH = 8;
const APPROVE_EXECUTION = 0x2, APPROVE_SCOPE_MASK = 0x3, ATOMIC_BATCH_FLAG = 0x4;
const TX_MAX_GAS_LIMIT = 16_777_216n;

/**
 * The frame crate's static rules and the profile's (`static_checks`), in its order: the name of the first one the transaction breaks, or null when it breaks none. It reads the fields
 * alone (no state, no proof), so it is cheap; the node applies the same rules before it takes a transaction, and this lets a caller refuse such a transaction before it spends anything.
 */
export function staticCheck(tx: FrameTx): string | null {
  if (tx.nonceKeysLen !== 0) return "NonceKeysNotEmpty";
  if (tx.nonce === MAX_U64) return "NonceTooHigh";
  if (tx.frames.length === 0 || tx.frames.length > MAX_FRAMES) return "FrameCount";
  try {
    const blobs = new Cursor(tx.blobRaw);
    while (blobs.buf.length > 0) { const h = blobs.str(); if (h.length !== 32 || h[0] !== 0x01) return "BadBlobHash"; }
  } catch {
    return "BadBlobHash";
  }
  if (tx.blobCount !== 0) return "BlobsNotEmpty";
  let totalGas = 0n, expirySeen = false;
  for (const [i, f] of tx.frames.entries()) {
    if (f.mode !== 2 && f.value !== 0n) return "ValueOnNonSender";
    totalGas += f.execLimit + f.stateLimit;
    if (totalGas >= 1n << 64n) return "TotalFrameGasOverflow";
    if (f.mode === 3) {
      if (i !== 0 && tx.frames[i - 1]!.mode !== 3) return "ProofNotLeading";
      if (f.flags !== 0) return "ProofFlags";
      if (f.stateLimit !== 0n) return "ProofStateGas";
      if (f.data.length < 64) return "ProofDataShort";
      if (f.data.subarray(0, 32).every((b) => b === 0)) return "ProofKeyZero";
    } else if ((f.flags & ~(APPROVE_SCOPE_MASK | ATOMIC_BATCH_FLAG)) !== 0) return "FlagsReserved";
    if ((f.flags & APPROVE_EXECUTION) !== 0 && f.target !== null && f.target !== tx.sender) return "ApproveExecutionTarget";
    if ((f.flags & ATOMIC_BATCH_FLAG) !== 0) {
      if (f.mode === 1) return "AtomicOnVerify";
      const next = tx.frames[i + 1];
      if (next === undefined) return "AtomicLast";
      if (next.mode === 1) return "AtomicBeforeVerify";
    }
    const inBatch = (f.flags & ATOMIC_BATCH_FLAG) !== 0 || (i > 0 && (tx.frames[i - 1]!.flags & ATOMIC_BATCH_FLAG) !== 0);
    if (inBatch && (f.flags & APPROVE_SCOPE_MASK) !== 0) return "ApproveScopeInBatch";
    if (f.mode === 1 && f.target === EXPIRY_VERIFIER) {
      if (expirySeen) return "ExpiryMultiple";
      expirySeen = true;
      if (f.flags !== 0) return "ExpiryFlags";
      if (f.value !== 0n) return "ExpiryValue";
      if (f.stateLimit !== 0n) return "ExpiryState";
      if (f.data.length !== EXPIRY_DATA_LENGTH) return "ExpiryDataLength";
    }
    if (f.stateLimit !== 0n) return "StateLimitNotZero";
  }
  try {
    if (anchors(tx).maxGas > TX_MAX_GAS_LIMIT) return "GasCapExceeded";
  } catch {
    return "GasCapExceeded";
  }
  return null;
}

/** The gas anchors of a transaction from its fields alone, in one dimension (the frame crate's `anchors`). `maxGas` is what must fit the block and what the fee terms use. */
export function anchors(tx: FrameTx): Anchors {
  let dataWeight = 0n, dataBytes = 0n, values = 0n, execSum = 0n;
  for (const f of tx.frames) {
    if (f.mode === 3) { const [claim, proof] = split(f.data); dataWeight += tokens(claim) + 4n * BigInt(proof.length); } else dataWeight += tokens(f.data);
    dataBytes += BigInt(f.data.length);
    if (f.target !== null && f.value !== 0n && f.target !== tx.sender) values += VALUE_COST;
    execSum += f.execLimit;
  }
  const base = INTRINSIC + BigInt(tx.frames.length) * PER_FRAME + values;
  const intrinsic = base + STANDARD_TOKEN * dataWeight, floor = base + FLOOR_TOKEN * 4n * dataBytes;
  const standard = intrinsic + execSum;
  return { intrinsic: fit(intrinsic), floor: fit(floor), standard: fit(standard), maxGas: fit(standard > floor ? standard : floor) };
}

export interface FeeTerms { requiredMaxFee: bigint; maxPriorityFee: bigint; /** What the payer pays above the base fee for each unit of gas. */ tipPerGas: bigint }

/** The fee budget at `baseFee`: `required = maxGas * baseFee`, the tip `min(max_priority_fee_per_gas * maxGas, max_fee - required)`. InsufficientMaxFee when `max_fee` is below the required. */
export function feeTerms(tx: FrameTx, maxGas: bigint, baseFee: bigint): FeeTerms {
  if (maxGas === 0n) throw new FrameTxError("Overflow");
  const required = maxGas * baseFee;
  if (required > MAX_U256 || required > tx.maxFee) throw new FrameTxError("InsufficientMaxFee");
  const headroom = tx.maxFee - required, wanted = tx.maxPriorityFeePerGas * maxGas;
  const maxPriorityFee = wanted < headroom ? wanted : headroom;
  return { requiredMaxFee: required, maxPriorityFee, tipPerGas: maxPriorityFee / maxGas };
}

// ---- the node's JSON ----

const QUANTITY = /^0x(0|[1-9a-f][0-9a-f]*)$/i;
const ADDRESS = /^0x[0-9a-f]{40}$/i;
const q = (v: unknown, what: string): bigint => { if (typeof v === "string" && QUANTITY.test(v)) return BigInt(v); throw new Error(`${what} is not a quantity`); };
/** A frame's mode or flags: the node writes them as JSON numbers (a `u8` of its own type); a hex quantity is read too. */
const small = (v: unknown, what: string): bigint => (typeof v === "number" && Number.isSafeInteger(v) && v >= 0 ? BigInt(v) : q(v, what));
const hexBytes = (v: unknown): Uint8Array => { if (typeof v === "string" && /^0x([0-9a-f]{2})*$/i.test(v)) return Buffer.from(v.slice(2), "hex"); throw new Error("a frame's data is not a byte string"); };

export interface FrameTxView { from: string; nonce: number; /** The gas the transaction may use: the node's `gas` when it gives one, else the anchors' `maxGas`. */ gas: number; /** What its frames move. */ value: bigint; maxPriorityFeePerGas: bigint | null }

/**
 * What the explorer shows of a type 0x06 transaction that the node gives as JSON (no gas, input or value of its own): the sender (`from`, or `sender`), the nonce, the
 * gas the transaction may use and the value its frames move. Throws an Error when the JSON has no sender or its frames cannot be read.
 */
export function frameTxFromJson(t: Record<string, unknown>): FrameTxView {
  const from = t.from ?? t.sender;
  if (typeof from !== "string" || !ADDRESS.test(from)) throw new Error("a frame transaction has no sender");
  const sender = from.toLowerCase();
  const frames = (Array.isArray(t.frames) ? t.frames : []).map((x: unknown): Frame => {
    const f = (typeof x === "object" && x !== null ? x : {}) as Record<string, unknown>;
    const target = f.target;
    if (target !== null && target !== undefined && !(typeof target === "string" && ADDRESS.test(target))) throw new Error("a frame's target is not an address");
    return {
      mode: Number(small(f.mode, "a frame's mode")), flags: f.flags === undefined ? 0 : Number(small(f.flags, "a frame's flags")),
      target: typeof target === "string" ? target.toLowerCase() : null, execLimit: f.gasLimit === undefined ? 0n : q(f.gasLimit, "a frame's gas"),
      stateLimit: f.stateGasLimit === undefined ? 0n : q(f.stateGasLimit, "a frame's state gas"), value: f.value === undefined ? 0n : q(f.value, "a frame's value"), data: f.data === undefined ? new Uint8Array() : hexBytes(f.data),
    };
  });
  const own = t.gas === undefined || t.gas === null ? null : Number(q(t.gas, "gas"));
  const tx: FrameTx = { chainId: 0n, nonceKeysLen: 0, nonce: 0n, sender, frames, maxFee: 0n, maxPriorityFeePerGas: 0n, blobCount: 0, blobRaw: new Uint8Array() };
  const gas = own ?? Number(anchors(tx).maxGas);
  return {
    from: sender, nonce: Number(q(t.nonce, "the nonce")), gas, value: frames.reduce((s, f) => s + f.value, 0n),
    maxPriorityFeePerGas: t.maxPriorityFeePerGas === undefined || t.maxPriorityFeePerGas === null ? null : q(t.maxPriorityFeePerGas, "the priority fee"),
  };
}

/** The fields of a transaction of a type the explorer has no fixed shape for (a frame transaction, or one it does not know yet), as `tx` shows them for any transaction. */
export interface OtherTxFields {
  from: string; to: string | null; nonce: number; value: bigint; gas: number; input: string;
  gasPrice: bigint | null; maxFeePerGas: bigint | null; maxPriorityFeePerGas: bigint | null;
}

const optional = (v: unknown, what: string): bigint | null => (v === undefined || v === null ? null : q(v, what));

/**
 * A frame transaction's fields come from its frames (no `to`, input or per-gas max fee: its max fee is a total). Any other type is read from its sender and the fields it
 * has: a type the explorer does not know must never stop it, so a field that is missing is 0 or empty, and a field that is there is checked.
 */
export function otherTxFields(t: Record<string, unknown>, type: number): OtherTxFields {
  if (type === FRAME_TX_TYPE) {
    const v = frameTxFromJson(t);
    return { from: v.from, to: null, nonce: v.nonce, value: v.value, gas: v.gas, input: "0x", gasPrice: null, maxFeePerGas: null, maxPriorityFeePerGas: v.maxPriorityFeePerGas };
  }
  const from = t.from ?? t.sender;
  if (typeof from !== "string" || !ADDRESS.test(from)) throw new Error("a transaction of an unknown type has no sender");
  const to = t.to;
  if (to !== null && to !== undefined && !(typeof to === "string" && ADDRESS.test(to))) throw new Error("the recipient is not an address");
  if (t.input !== undefined && t.input !== null && !(typeof t.input === "string" && isHexBytes(t.input))) throw new Error("the input is not a byte string");
  return {
    from: from.toLowerCase(), to: typeof to === "string" ? to.toLowerCase() : null, nonce: Number(optional(t.nonce, "the nonce") ?? 0n), value: optional(t.value, "the value") ?? 0n,
    gas: Number(optional(t.gas, "gas") ?? 0n), input: typeof t.input === "string" ? t.input : "0x", gasPrice: optional(t.gasPrice, "the gas price"),
    maxFeePerGas: optional(t.maxFeePerGas, "the max fee"), maxPriorityFeePerGas: optional(t.maxPriorityFeePerGas, "the priority fee"),
  };
}

/** What a receipt says of a frame transaction: the payer, each frame's status, and the one status JSON-RPC derives (1 when no frame has status 0). All null for a receipt with no frame results. */
export function frameReceiptFacts(r: Record<string, unknown>): { payer: string | null; statuses: number[] | null; status: number | null } {
  const payer = typeof r.payer === "string" && ADDRESS.test(r.payer) ? r.payer.toLowerCase() : null;
  if (!Array.isArray(r.frameReceipts)) return { payer, statuses: null, status: null };
  const statuses = r.frameReceipts.map((f: unknown) => Number(q((f as Record<string, unknown> | null)?.status, "a frame's status")));
  return { payer, statuses, status: statuses.includes(0) ? 0 : 1 };
}
