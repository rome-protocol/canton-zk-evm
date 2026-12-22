/**
 * The indexer's reads from reth: final blocks only, over reth's HTTP port, and only the methods below. The API role has its own, shorter
 * list (server/reth.ts) with no trace method, so only the indexer can ask for a block's traces. A read that comes back as bad data is a
 * RethError that names its method.
 */
import { zeroAddress } from "viem";
import { frameReceiptFacts, otherTxFields } from "../frame-tx.ts";
import { RethError } from "../reth.ts";
import { isHexBytes } from "../hex.ts";

export const FINAL_READ_METHODS: ReadonlySet<string> = new Set([
  "eth_getBlockByNumber", "eth_getBlockReceipts", "trace_replayBlockTransactions", "eth_getStorageAt", "eth_getCode", "eth_call", "eth_getBalance",
]);

type Json = Record<string, unknown>;

export interface FinalTx {
  hash: string;
  type: number;
  from: string;
  to: string | null;
  nonce: number;
  value: bigint;
  gas: number;
  gasPrice: bigint | null;
  maxFeePerGas: bigint | null;
  maxPriorityFeePerGas: bigint | null;
  input: string;
  accessList: unknown | null;
  authorizationList: unknown | null;
}

export interface FinalBlock {
  number: number;
  hash: string;
  parentHash: string;
  timestamp: number;
  gasLimit: number;
  gasUsed: number;
  baseFeePerGas: bigint;
  miner: string;
  stateRoot: string;
  transactionsRoot: string;
  receiptsRoot: string;
  extraData: string;
  /** reth's size for the block, in bytes; null when it sends none. */
  size: number | null;
  transactions: FinalTx[];
}

export interface FinalLog { address: string; topics: string[]; data: string }

export interface FinalReceipt {
  transactionHash: string;
  status: number;
  gasUsed: number;
  cumulativeGasUsed: number;
  effectiveGasPrice: bigint;
  contractAddress: string | null;
  logs: FinalLog[];
  /** A frame transaction's receipt: the account that paid, and each frame's status (1 ran, 0 failed, 2 skipped). Absent for any other type. */
  payer?: string | null;
  frameStatuses?: number[];
}

/**
 * One frame of a transaction's trace, as reth's `trace` tracer states it (the parity format). `call` has a call type; `create` a new address and its
 * runtime code (`created`); `suicide` the account that destroyed itself (`from`) and the one that got its balance (`to`, with the balance in `value`).
 */
export interface TraceFrame {
  traceAddress: number[];
  type: "call" | "create" | "suicide";
  /** call, delegatecall, staticcall or callcode for a call; create or create2 for a creation; selfdestruct for a suicide. */
  callType: string;
  from: string;
  to: string | null;
  value: bigint;
  gas: number | null;
  gasUsed: number | null;
  /** A call's input; a creation's init code. */
  input: string;
  error: string | null;
  /** For a creation that succeeded: the address and the runtime code it left. */
  created: { address: string; code: string } | null;
}

/** One transaction's replay: its output (the revert data of a failed one), how many frames its trace holds (the transaction's own included) and the frames. */
export interface TxTrace { transactionHash: string; output: string; calls: number; error: string | null; frames: TraceFrame[] }

const bad = (what: string): never => { throw new Error(`${what} is not valid`); };
const re = (r: RegExp, what: string) => (v: unknown): string => (typeof v === "string" && r.test(v) ? v : bad(what));
const hash = re(/^0x[0-9a-f]{64}$/, "a hash");
const address = re(/^0x[0-9a-f]{40}$/, "an address");
const data = (v: unknown): string => (typeof v === "string" && isHexBytes(v) ? v : bad("a byte string"));
const quantity = re(/^0x(0|[1-9a-f][0-9a-f]*)$/, "a quantity");
const big = (v: unknown) => BigInt(quantity(v));
const num = (v: unknown): number => { const n = big(v); return n <= BigInt(Number.MAX_SAFE_INTEGER) ? Number(n) : bad("a quantity"); };
const orNull = <T>(v: unknown, f: (x: unknown) => T): T | null => (v === null || v === undefined ? null : f(v));
const obj = (v: unknown): Json => (typeof v === "object" && v !== null && !Array.isArray(v) ? (v as Json) : bad("an object"));
const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : bad("a list"));

/** A transaction of a type with no fixed shape here (a frame transaction, or a type this indexer does not know yet): read from the sender and the fields it has. It never stops the indexer for being new. */
function otherTx(t: Json, type: number): FinalTx {
  const f = otherTxFields(t, type);
  return { hash: hash(t.hash), type, ...f, accessList: null, authorizationList: null };
}

function tx(v: unknown): FinalTx {
  const t = obj(v);
  const kind = num(t.type ?? "0x0");
  if (kind > 4) return otherTx(t, kind);
  return {
    hash: hash(t.hash), type: num(t.type ?? "0x0"), from: address(t.from), to: orNull(t.to, address), nonce: num(t.nonce), value: big(t.value), gas: num(t.gas),
    gasPrice: orNull(t.gasPrice, big), maxFeePerGas: orNull(t.maxFeePerGas, big), maxPriorityFeePerGas: orNull(t.maxPriorityFeePerGas, big), input: data(t.input),
    accessList: t.accessList ?? null, authorizationList: t.authorizationList ?? null,
  };
}

function block(v: unknown): FinalBlock {
  const b = obj(v);
  return {
    number: num(b.number), hash: hash(b.hash), parentHash: hash(b.parentHash), timestamp: num(b.timestamp), gasLimit: num(b.gasLimit), gasUsed: num(b.gasUsed),
    baseFeePerGas: big(b.baseFeePerGas), miner: address(b.miner), stateRoot: hash(b.stateRoot), transactionsRoot: hash(b.transactionsRoot), receiptsRoot: hash(b.receiptsRoot),
    extraData: data(b.extraData), size: orNull(b.size, num), transactions: list(b.transactions).map(tx),
  };
}

function receipt(v: unknown): FinalReceipt {
  const r = obj(v);
  const frames = frameReceiptFacts(r);
  return {
    ...(frames.statuses ? { payer: frames.payer, frameStatuses: frames.statuses } : {}),
    transactionHash: hash(r.transactionHash), status: r.status === undefined && frames.status !== null ? frames.status : num(r.status), gasUsed: num(r.gasUsed), cumulativeGasUsed: num(r.cumulativeGasUsed ?? r.gasUsed),
    effectiveGasPrice: big(r.effectiveGasPrice), contractAddress: orNull(r.contractAddress, address),
    logs: list(r.logs).map((l) => ({ address: address(obj(l).address), topics: list(obj(l).topics).map(hash), data: data(obj(l).data) })),
  };
}

export function frame(v: unknown): TraceFrame | null {
  const f = obj(v);
  const action = obj(f.action);
  const result = f.result === null || f.result === undefined ? null : obj(f.result);
  const base = { traceAddress: list(f.traceAddress).map((i) => (Number.isSafeInteger(i) && (i as number) >= 0 ? (i as number) : bad("a trace address"))), error: typeof f.error === "string" ? f.error : null };
  const gas = (x: unknown) => orNull(x, num);
  if (f.type === "call") {
    return { ...base, type: "call", callType: typeof action.callType === "string" ? action.callType : "call", from: address(action.from), to: orNull(action.to, address), value: big(action.value ?? "0x0"),
      gas: gas(action.gas), gasUsed: result ? gas(result.gasUsed) : null, input: data(action.input ?? "0x"), created: null };
  }
  if (f.type === "create") {
    const made = result && typeof result.address === "string" ? { address: address(result.address), code: data(result.code ?? "0x") } : null;
    return { ...base, type: "create", callType: action.creationMethod === "create2" ? "create2" : "create", from: address(action.from), to: made ? made.address : null, value: big(action.value ?? "0x0"),
      gas: gas(action.gas), gasUsed: result ? gas(result.gasUsed) : null, input: data(action.init ?? "0x"), created: base.error === null ? made : null };
  }
  if (f.type === "suicide") {
    return { ...base, type: "suicide", callType: "selfdestruct", from: address(action.address), to: orNull(action.refundAddress, address), value: big(action.balance ?? "0x0"), gas: null, gasUsed: null, input: "0x", created: null };
  }
  return null; // a reward (never on this chain) or a kind this indexer does not know
}

/** Whether an entry is the empty root (from 0x0) that a frame transaction's frames run below: no signed transaction comes from 0x0. */
export const isEmptyRoot = (f: TraceFrame): boolean => f.traceAddress.length === 0 && f.from === zeroAddress;

function trace(v: unknown): TxTrace {
  const t = obj(v);
  const frames = list(t.trace).flatMap((x) => { const f = frame(x); return f ? [f] : []; });
  const top = frames.find((f) => f.traceAddress.length === 0);
  return { transactionHash: hash(t.transactionHash), output: data(t.output ?? "0x"), calls: list(t.trace).length, error: top?.error ?? null, frames };
}

/** The default gas limit of a read, and the most data an answer to one may carry (4 KB). Honest name, symbol, decimals, total supply and balance reads cost a few thousand gas (tens of thousands behind a proxy) and answer a few hundred bytes; memory expansion bounds what reth builds for a call with a lower limit. */
export const DEFAULT_READ_CALL_GAS = 100_000;
export const MAX_READ_ANSWER_BYTES = 4096;

/** What an `eth_call` answered, as data. An answer longer than the bound is no answer (the same answered path as a call that ran out of gas), before any decoding. */
export function answerOfCall(result: unknown): string {
  if (typeof result === "string" && result.length > 2 + 2 * MAX_READ_ANSWER_BYTES) throw new RethError(`eth_call: the answer is longer than ${MAX_READ_ANSWER_BYTES} bytes`, true);
  try {
    return data(result);
  } catch (e) {
    throw new RethError(`eth_call: ${(e as Error).message}`);
  }
}

/** `traceTimeoutMs` is for the trace replay of a block, which can take much longer than the other reads (a heavy block is replayed whole). */
/** `callGas` is the gas limit of every `eth_call` (a contract's own reads of itself must stop at it, whatever the contract does; a call that runs out of gas is reth's error answer, so it counts as no answer). */
export function createFinalReads(url: string, timeoutMs: number, traceTimeoutMs: number = timeoutMs, callGas: number = DEFAULT_READ_CALL_GAS) {
  let id = 0;

  async function rpc(method: string, params: unknown[], limitMs: number = timeoutMs): Promise<unknown> {
    if (!FINAL_READ_METHODS.has(method)) throw new RethError(`${method} is not on the list of methods the indexer may call`);
    let body: { result?: unknown; error?: { message?: string } };
    try {
      const res = await fetch(url, {
        method: "POST", headers: { "content-type": "application/json" },
        body: JSON.stringify({ jsonrpc: "2.0", id: ++id, method, params }), signal: AbortSignal.timeout(limitMs),
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      body = (await res.json()) as typeof body;
    } catch (e) {
      throw new RethError(`${method}: cannot reach reth (${(e as Error).message})`);
    }
    if (body.error) throw new RethError(`${method}: reth answered "${body.error.message ?? "an error"}"`, true);
    return body.result;
  }

  async function read<T>(method: string, params: unknown[], parse: (v: unknown) => T, limitMs: number = timeoutMs): Promise<T> {
    const result = await rpc(method, params, limitMs);
    try {
      return parse(result);
    } catch (e) {
      throw new RethError(`${method}: ${(e as Error).message}`);
    }
  }

  const tag = (n: number) => "0x" + n.toString(16);

  return {
    /** Block n with its transactions, or null when reth does not have it. */
    block: (n: number) => read("eth_getBlockByNumber", [tag(n), true], (v) => (v === null ? null : block(v))),
    /** The hash of block n (no transactions asked for), or null when reth does not have it. */
    hashAt: (n: number) => read("eth_getBlockByNumber", [tag(n), false], (v) => (v === null ? null : hash(obj(v).hash))),
    /** The number of reth's finalized block, or null when it has none. */
    finalized: () => read("eth_getBlockByNumber", ["finalized", false], (v) => (v === null ? null : num(obj(v).number))),
    /** The receipts of block n, or null when reth does not have it. */
    receipts: (n: number) => read("eth_getBlockReceipts", [tag(n)], (v) => (v === null ? null : list(v).map(receipt))),
    /** The replay of every transaction of block n (`trace_replayBlockTransactions` with the "trace" tracer), or null when reth does not have it. */
    traces: (n: number) => read("trace_replayBlockTransactions", [tag(n), ["trace"]], (v) => (v === null ? null : list(v).map(trace)), traceTimeoutMs),
    /** One storage slot of an account at block n, as 32 bytes. */
    storageAt: (account: string, slot: string, n: number) => read("eth_getStorageAt", [account, slot, tag(n)], re(/^0x[0-9a-f]{64}$/, "a storage word")),
    /** An `eth_call` at block n (a read of a contract, with no sender). */
    call: async (to: string, input: string, n: number) => answerOfCall(await rpc("eth_call", [{ to, data: input, gas: tag(callGas) }, tag(n)])),
    /** An account's coin balance at block n (the background check of `addresses.coin_balance`). */
    balance: (account: string, n: number) => read("eth_getBalance", [account, tag(n)], big),
    /** An account's code at block n (`0x` for none): the genesis contracts are checked at block 0. */
    code: (account: string, n: number) => read("eth_getCode", [account, tag(n)], data),
    rpc,
  };
}

export type FinalReads = ReturnType<typeof createFinalReads>;
