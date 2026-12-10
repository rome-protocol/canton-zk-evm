import { keccak256, parseTransaction, recoverTransactionAddress, type Hex } from "viem";
import type { Tracker } from "./tracker.ts";
import { isHexBytes } from "./hex.ts";
import { createHeavyLimiter, isHeavy, MAX_IN_FLIGHT } from "./rpc-heavy.ts";
import type { CheckedCall, LegCheck } from "./leg-check.ts";
import { anchors, decodeFrameTx, feeTerms, FRAME_TX_TYPE, staticCheck, txHash as frameTxHash, type FrameTx } from "./frame-tx.ts";

/** The caller of a default frame: the EIP's entry point. */
const ENTRY_POINT = "0x" + "00".repeat(19) + "aa";

/** What the send path needs of a transaction, whatever its type: its hash, nonce, the calls the leg check is asked about, and what its sender must be able to pay (0 for a frame transaction, which the node checks the funds of). */
interface Sendable { hash: string; nonce: number; calls: CheckedCall[]; need: bigint; /** A type 0x06 transaction: its sender is a field nobody has checked, so it is never held. */ frame: boolean }

/**
 * The public RPC: what a wallet or a script sees of the chain. It forwards to reth, but it shows only what is final on Canton.
 * reth makes a new block its head while the block is still being proven, and goes back if Canton refuses it. So the public
 * "latest" is reth's finalized block, which is Canton's head, and nothing above it is ever answered. A receipt from here means
 * the block is proven and final on Canton. Two calls that change nothing may see the newest block: an `eth_call` at "pending", and an `eth_estimateGas`
 * with no block, "latest" or "pending". They run on that block's state in the context of the block that will follow it (its number plus one, and the time the
 * builder stamps it with), because that is the block a transaction sent now is built in: an estimate in the context of the newest block itself is too low
 * for a contract that does more in the first transaction of a block, or once time has moved.
 */

/** The methods the public RPC answers. Any other gets -32601. */
export const PUBLIC_METHODS: ReadonlySet<string> = new Set([
  "eth_chainId", "net_version", "web3_clientVersion", "eth_syncing", "eth_blockNumber", "eth_getBalance", "eth_getCode", "eth_getStorageAt",
  "eth_getTransactionCount", "eth_call", "eth_estimateGas", "eth_gasPrice", "eth_maxPriorityFeePerGas", "eth_feeHistory", "eth_getBlockByNumber",
  "eth_getBlockByHash", "eth_getTransactionByHash", "eth_getTransactionReceipt", "eth_getLogs", "eth_sendRawTransaction",
]);

/**
 * How many nonces ahead of the sender's next one a transaction may be and still wait for the missing ones, as it does on an Ethereum node (which queues it).
 * One account's batch of sends that arrive in another order than they were signed in (a `forge script` broadcast without `--slow`, parallel sends) gets through.
 */
export const MAX_NONCE_AHEAD = 16;
/** The most transactions held back for a missing nonce, from all senders together, and the most bytes of them (signed transactions, as hex). */
export const MAX_QUEUED = 2048;
export const MAX_QUEUED_BYTES = 4 * 1024 * 1024;
/** The most transactions one client (see `clientKey`) may have held back, whatever the number of senders it signs with: the ceiling above is shared, and one client must not be able to fill it. */
export const MAX_QUEUED_PER_CLIENT = 32;
/** The most senders whose held transactions the sweep that runs every second asks reth about (one call each), taken in turn: the calls to reth for the held transactions are bounded however many senders are held. */
export const SWEEP_SENDERS_PER_TICK = 16;
/** How long a transaction waits for the nonce before it, in milliseconds. After that it is forgotten, as a queued transaction is on a node. */
export const QUEUE_TTL_MS = 10 * 60 * 1000;

/**
 * The most type 0x06 sends that one client may have in its own lane for one sender at a time (running or waiting). A frame transaction's sender is a field nobody signed for, so a
 * client can send one that names any account: each client has its own lane for each sender, so that a client's sends naming an account neither wait for another client's nor
 * count against another client's, and a send past the cap is refused at once.
 */
export const MAX_FRAME_JOBS_PER_CLIENT = 1;
/** The most leg checks running at one time, from all senders together: a check is a trace on the block producer's reth, and the builder's own service takes 4 at once. */
export const MAX_LEG_CHECKS = 4;

/** The most calls in one batch. */
export const MAX_BATCH = 20;
/** The default send limit of one client (see `sendsPerHour`, `sendBurst`): a steady 20 an hour, 20 at once. */
export const SEND_PER_HOUR = 20;
export const SEND_BURST = 20;
/** The biggest body, in bytes. */
export const MAX_BODY = 256 * 1024;

export interface RpcAnswer { status: number; body: unknown; headers?: Record<string, string> }
/** `ip` is the client's address, which the HTTP layer works out. */
export type PublicRpc = (body: string, ip: string) => Promise<RpcAnswer>;

export interface PublicRpcOptions {
  rethUrl: string;
  timeoutMs: number;
  chainId: number;
  ratePerMinute: number;
  /** The least priority fee (tip), in wei per gas, a send must pay on this RPC. Zero (the default) is no floor. */
  minTipWei?: bigint;
  /** The transactions (eth_sendRawTransaction calls, each call of a batch counted) one client may send an hour, once its burst is used. */
  sendsPerHour?: number;
  /** The transactions one client may send at once: its send bucket holds this many and refills at `sendsPerHour`. */
  sendBurst?: number;
  tracker: Pick<Tracker, "track" | "admit">;
  /** The most requests being answered at one time, from all clients together. */
  maxInFlight?: number;
  /** The most heavy calls (eth_call, eth_estimateGas, eth_getLogs) running at one time, from all clients together. */
  heavyConcurrency?: number;
  /** The most heavy calls waiting for a slot. A heavy call past that is refused at once. */
  heavyQueue?: number;
  now?: () => number;
  /** How long the finalized number is reused. Zero asks reth every time. */
  finalizedTtlMs?: number;
  /** Says before a send whether a Canton leg the transaction would record has no Canton side (see leg-check.ts). Absent: no check. */
  legCheck?: LegCheck;
  /** The most nonces ahead a transaction may be and wait for the missing ones. */
  maxNonceAhead?: number;
  /** The most transactions, and the most hex characters of them, that wait for a missing nonce, from all senders together. */
  maxQueued?: number;
  maxQueuedBytes?: number;
  /** The most transactions one client may have waiting for a missing nonce. */
  maxQueuedPerClient?: number;
  /** The most senders the once-a-second sweep asks reth about, in turn. */
  sweepSendersPerTick?: number;
  /** How long a transaction waits for its missing nonce. */
  queueTtlMs?: number;
  /** The longest all the leg checks of one transaction may take together; past it the rest go unasked and the send goes on. Default: the check's own timeout today (3 s). */
  legCheckDeadlineMs?: number;
  /** The most type 0x06 sends one client may have in its own lane for one sender at a time. */
  maxFrameJobsPerClient?: number;
  /** The most leg checks running at one time, from all senders together. A call that finds none free goes on unchecked, as when the check is busy. */
  legCheckConcurrency?: number;
}

interface RpcError { code: number; message: string; data?: unknown }
type Up = { result: unknown } | { error: RpcError };
type Id = string | number | null;

const err = (code: number, message: string): Up => ({ error: { code, message } });
const NOT_FINAL = "That block is not final on Canton yet.";
const FINAL_TAGS = new Set(["latest", "safe", "pending", "finalized"]);
const QUANTITY = /^0x[0-9a-f]+$/i;
const HASH = /^0x[0-9a-f]{64}$/i;
const REFUSED_ANSWER = /already known|known transaction|already imported|already in the pool/i;
const hex = (n: number) => "0x" + n.toString(16);
const quantity = (v: unknown): number => (typeof v === "string" && QUANTITY.test(v) ? Number(BigInt(v)) : NaN);
const isObject = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/** A block argument made public: a tag becomes the finalized number, a number above it is `above`, anything else is bad. */
type Pinned = { value: unknown } | { above: true } | { bad: true };

class Unreachable extends Error {
  /** True when the explorer stopped waiting: reth may still be running the call. */
  timedOut: boolean;
  constructor(message: string, timedOut = false) { super(message); this.timedOut = timedOut; }
}

/**
 * What a client's bucket is keyed on. An IPv6 customer holds a whole /64, so each one is one client: rotating through the
 * addresses of a /64 gives no new bucket. An IPv4 address written in IPv6 form is the IPv4 address.
 */
export function clientKey(ip: string): string {
  const mapped = /^::ffff:(\d+\.\d+\.\d+\.\d+)$/i.exec(ip);
  if (mapped) return mapped[1]!;
  if (!ip.includes(":")) return ip;
  const [head = "", tail] = ip.split("%")[0]!.split("::");
  const front = head ? head.split(":") : [];
  const back = tail === undefined ? [] : tail ? tail.split(":") : [];
  const groups = tail === undefined ? front : [...front, ...Array<string>(Math.max(0, 8 - front.length - back.length)).fill("0"), ...back];
  return groups.slice(0, 4).map((g) => g.toLowerCase().replace(/^0+(?=.)/, "")).join(":") + "::/64";
}

export function createPublicRpc(o: PublicRpcOptions): PublicRpc {
  const { rethUrl, timeoutMs, chainId, tracker, now = Date.now, finalizedTtlMs = 500, maxInFlight = MAX_IN_FLIGHT, heavyConcurrency = 8, heavyQueue = 16 } = o;
  const { maxNonceAhead = MAX_NONCE_AHEAD, maxQueued = MAX_QUEUED, maxQueuedBytes = MAX_QUEUED_BYTES, queueTtlMs = QUEUE_TTL_MS } = o;
  const { maxQueuedPerClient = MAX_QUEUED_PER_CLIENT, sweepSendersPerTick = SWEEP_SENDERS_PER_TICK, legCheckDeadlineMs = 3000, maxFrameJobsPerClient = MAX_FRAME_JOBS_PER_CLIENT, legCheckConcurrency = MAX_LEG_CHECKS } = o;
  const { minTipWei: minTip = 0n } = o;
  const heavy = createHeavyLimiter(heavyConcurrency, heavyQueue);
  let inFlight = 0;
  const { sendsPerHour = SEND_PER_HOUR, sendBurst = SEND_BURST } = o;
  let cached: { at: number; value: Promise<number> } | undefined;
  let fee: { at: number; value: Promise<bigint | null> } | undefined;
  let id = 0;

  /**
   * A token bucket for each client: it holds `cap` tokens and refills `perMs` a millisecond. `take` takes `cost` tokens from the client's bucket
   * and returns the wait in seconds when it is short.
   */
  function bucketsOf(cap: number, perMs: number): (address: string, cost: number) => number | null {
    const buckets = new Map<string, { room: number; at: number }>();
    return (address, cost) => {
      const ip = clientKey(address), t = now();
      const b = buckets.get(ip) ?? { room: cap, at: t };
      b.room = Math.min(cap, b.room + (t - b.at) * perMs);
      b.at = t;
      buckets.delete(ip);
      buckets.set(ip, b); // the newest at the end
      if (buckets.size > 10000) {
        // Never the client in hand: its bucket is deducted from below, and a deleted one would give it a free request and a fresh bucket.
        for (const [k, v] of buckets) if (k !== ip && (v.room + (t - v.at) * perMs >= cap || buckets.size > 10000)) buckets.delete(k);
      }
      if (b.room < cost) return Math.max(1, Math.ceil((Math.min(cost, cap) - b.room) / perMs / 1000));
      b.room -= cost;
      return null;
    };
  }
  /** Every call: a minute's worth, refilled steadily. */
  const take = bucketsOf(o.ratePerMinute, o.ratePerMinute / 60000);
  /** Every transaction a client sends, on top of `take`: reads stay generous, sends are what the chain pays for (each one is a block). */
  const takeSend = bucketsOf(sendBurst, sendsPerHour / 3600000);

  async function up(method: string, params: unknown[]): Promise<Up> {
    let body: { result?: unknown; error?: RpcError };
    try {
      const res = await fetch(rethUrl, {
        method: "POST", headers: { "content-type": "application/json" },
        body: JSON.stringify({ jsonrpc: "2.0", id: ++id, method, params }), signal: AbortSignal.timeout(timeoutMs),
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      body = (await res.json()) as typeof body;
    } catch (e) {
      throw new Unreachable(`${method}: ${(e as Error).message}`, (e as Error).name === "TimeoutError");
    }
    if (body.error) return { error: { code: body.error.code, message: body.error.message, ...(body.error.data === undefined ? {} : { data: body.error.data }) } };
    if (!("result" in body)) throw new Unreachable(`${method}: no result`);
    return { result: body.result };
  }

  /** The number of reth's finalized block, which is Canton's head. */
  function finalizedNumber(): Promise<number> {
    const t = now();
    if (cached && t - cached.at < finalizedTtlMs) return cached.value;
    const value = up("eth_getBlockByNumber", ["finalized", false]).then((r) => {
      if ("error" in r) throw new Unreachable(`finalized: ${r.error.message}`);
      if (r.result === null) return 0;
      const n = quantity((r.result as { number?: unknown }).number);
      if (Number.isNaN(n)) throw new Unreachable("finalized: not a block");
      return n;
    });
    const mine = { at: t, value };
    cached = mine;
    value.catch(() => { if (cached === mine) cached = undefined; });
    return value;
  }

  /**
   * The base fee of reth's newest block, or null when reth does not say (it cannot be reached, or the chain has no base fee). Reused for as long as the
   * finalized number is. A null never refuses a send: reth's own answer for that send is the answer.
   */
  function baseFee(): Promise<bigint | null> {
    const t = now();
    if (fee && t - fee.at < finalizedTtlMs) return fee.value;
    const value = up("eth_getBlockByNumber", ["latest", false]).then(
      (r) => {
        const v = "result" in r && isObject(r.result) ? r.result.baseFeePerGas : undefined;
        return typeof v === "string" && QUANTITY.test(v) ? BigInt(v) : null;
      },
      () => null,
    );
    fee = { at: t, value };
    return value;
  }

  /** True when `hash` is the block at height `n` in reth's chain. Below the finalized number that is the final block. */
  async function canonical(n: number, hash: unknown): Promise<boolean> {
    const at = await up("eth_getBlockByNumber", [hex(n), false]);
    return "result" in at && isObject(at.result) && typeof hash === "string" && typeof at.result.hash === "string" && at.result.hash.toLowerCase() === hash.toLowerCase();
  }

  /** A block named by its hash: final only when it is at or below the finalized number and is the block at that height. A hash reth does not know goes to reth as it is. */
  async function finalBlock(hash: string, fin: number): Promise<Pinned> {
    const b = await up("eth_getBlockByHash", [hash, false]);
    if (!("result" in b) || !isObject(b.result)) return { value: hash };
    const n = quantity(b.result.number);
    return n <= fin && (await canonical(n, hash)) ? { value: hash } : { above: true };
  }

  /** Where a block argument points, in the public view. */
  async function pin(v: unknown, fin: number, allowHash = true): Promise<Pinned> {
    if (v === undefined || v === null) return { value: hex(fin) };
    if (typeof v === "string") {
      if (HASH.test(v)) return allowHash ? finalBlock(v, fin) : { bad: true }; // reth takes a block hash as a plain string too
      if (FINAL_TAGS.has(v)) return { value: hex(fin) };
      if (v === "earliest") return { value: v };
      const n = quantity(v);
      return Number.isNaN(n) ? { bad: true } : n > fin ? { above: true } : { value: v };
    }
    if (!isObject(v)) return { bad: true };
    if ("blockNumber" in v) {
      const p = await pin(v.blockNumber, fin);
      return "value" in p ? { value: { ...v, blockNumber: p.value } } : p;
    }
    if (allowHash && typeof v.blockHash === "string") {
      const p = await finalBlock(v.blockHash, fin);
      return "value" in p ? { value: v } : p;
    }
    return { bad: true };
  }

  /**
   * reth's newest block, read now and never reused: the number, the hash and the time. The state an estimate runs on and the context it is given then come from one
   * header (a cached one could be a block behind the state reth resolves at call time). Null when reth cannot be reached, says nothing, or answers something that is
   * no block: the caller then asks as it did before, so no estimate fails for this read.
   */
  async function newestBlock(): Promise<{ number: number; hash: string; time: number } | null> {
    let r: Up;
    try {
      r = await up("eth_getBlockByNumber", ["latest", false]);
    } catch (e) {
      if (!(e instanceof Unreachable)) throw e;
      return null;
    }
    if (!("result" in r) || !isObject(r.result)) return null;
    const number = quantity(r.result.number), time = quantity(r.result.timestamp), hash = r.result.hash;
    return Number.isNaN(number) || Number.isNaN(time) || typeof hash !== "string" || !HASH.test(hash) ? null : { number, hash, time };
  }

  /**
   * The context of the block that follows `head`, by the builder's own rule: the next number, and the time it stamps a block with, the clock in whole seconds
   * or one second after its parent when the clock is not past it (builder/builder.py).
   */
  const nextBlock = (head: { number: number; time: number }) => ({ number: hex(head.number + 1), time: hex(Math.max(Math.floor(now() / 1000), head.time + 1)) });

  const STATE_AT: Record<string, number> = { eth_getBalance: 1, eth_getCode: 1, eth_getTransactionCount: 1, eth_call: 1, eth_estimateGas: 1, eth_getStorageAt: 2 };

  /** The tail of each sender's chain of sends, by recovered address. */
  const lanes = new Map<string, Promise<void>>();
  /** The tail of each client's chain of type 0x06 sends for each sender, by client and sender: a lane of its own, apart from the account's. */
  const frameLanes = new Map<string, Promise<void>>();
  /** The type 0x06 sends in each of those lanes (running or waiting). */
  const frameJobs = new Map<string, number>();
  /** The leg checks running now. */
  let legChecks = 0;

  /** Runs `job` after the sender's earlier sends: one sender's sends go through reth one after another, in the order they arrive. */
  function inLane<T>(from: string, job: () => Promise<T>, own: Map<string, Promise<void>> = lanes): Promise<T> {
    const before = own.get(from) ?? Promise.resolve();
    const mine = before.then(job);
    const tail = mine.then(() => undefined, () => undefined);
    own.set(from, tail);
    void tail.then(() => {
      if (own.get(from) === tail) own.delete(from);
    });
    return mine;
  }

  /**
   * Transactions that are ahead of their sender's next nonce, by sender and nonce. An Ethereum node holds such a transaction (it is "queued") and moves it on
   * when the nonce before it arrives; this does the same, in this process, within bounds: a few nonces ahead for each sender, and a count, a size and a time
   * for all senders together. They are not in reth's pool and not in the tracker, so a flood of them fills neither.
   */
  type Waiting = { raw: string; hash: string; at: number; client: string };
  const waiting = new Map<string, Map<number, Waiting>>();
  /** How many transactions each client has waiting. */
  const waitingBy = new Map<string, number>();
  let waitingCount = 0, waitingBytes = 0;
  /** Where the sweep went on from, so that every sender is asked about in turn. */
  let sweepCursor = 0;
  let waitingTimer: ReturnType<typeof setInterval> | undefined;

  function forget(from: string, nonce: number): void {
    const q = waiting.get(from), w = q?.get(nonce);
    if (!q || !w) return;
    q.delete(nonce);
    waitingCount--;
    waitingBytes -= w.raw.length;
    const mine = (waitingBy.get(w.client) ?? 1) - 1;
    if (mine > 0) waitingBy.set(w.client, mine); else waitingBy.delete(w.client);
    if (q.size === 0) waiting.delete(from);
    if (waitingCount === 0 && waitingTimer) { clearInterval(waitingTimer); waitingTimer = undefined; }
  }

  /** Drops what has waited longer than `queueTtlMs`. */
  function expire(): void {
    const t = now();
    for (const [from, q] of [...waiting]) for (const [nonce, w] of [...q]) if (t - w.at >= queueTtlMs) forget(from, nonce);
  }

  /**
   * Sends on the transactions that wait for a nonce that has come, for the senders that have some. A sender's own sends move them on at once; this catches the rest
   * (another instance took the missing nonce). Each sender costs a call to reth, so a tick asks about at most `sweepSendersPerTick` senders, going on from where the
   * last tick stopped: however many senders are held, reth is asked about a bounded number every second.
   */
  function drainAll(): void {
    expire();
    const senders = [...waiting.keys()];
    if (senders.length === 0) return;
    const start = sweepCursor % senders.length, count = Math.min(sweepSendersPerTick, senders.length);
    sweepCursor = (start + count) % senders.length;
    for (let i = 0; i < count; i++) {
      const from = senders[(start + i) % senders.length]!;
      // reth that cannot be reached is said by every other call; it is not said again here every second for each sender.
      void inLane(from, () => release(from, undefined)).catch((e) => { if (!(e instanceof Unreachable)) console.error(`rpc: cannot send on the waiting transactions of ${from}: ${(e as Error).message}`); });
    }
  }

  /**
   * Sends on `from`'s waiting transactions, from nonce `next` (reth's pending count for the sender, read when it is not given) as long as the next nonce is there.
   * Inside the sender's lane. One that reth refuses is dropped, and the ones after it wait for it for ever until they expire: its sender has its hash and
   * finds it missing, as on a node that dropped it from its queue. One that could not be sent because reth cannot be reached or the tracker is full is kept
   * and sent on the next look.
   */
  async function release(from: string, known: number | undefined): Promise<void> {
    expire();
    const q = waiting.get(from);
    if (!q) return;
    let next = known;
    if (next === undefined) {
      const pool = await up("eth_getTransactionCount", [from, "pending"]);
      if ("error" in pool) return;
      next = quantity(pool.result);
      if (Number.isNaN(next)) return;
    }
    for (const nonce of [...q.keys()]) if (nonce < next) forget(from, nonce); // that nonce was used some other way
    for (let w = q.get(next); w; w = q.get(next)) {
      // The transaction stays held until reth, or the tracker, has given a definite answer: a reth that cannot be reached, or a tracker that is full, is tried again
      // on the next look (and the transaction expires as any other held one does).
      let sent: Up;
      try {
        sent = await forward(w.raw, w.hash, from, next);
      } catch (e) {
        if (!(e instanceof Unreachable)) console.error(`rpc: a waiting transaction ${w.hash} from ${from} (nonce ${next}) could not be sent on: ${(e as Error).message}`);
        return;
      }
      if ("error" in sent && sent.error.code === -32005) return;
      if (waiting.get(from)?.get(next) === w) forget(from, next);
      if (!("result" in sent) && !("error" in sent && REFUSED_ANSWER.test(sent.error.message))) {
        console.error(`rpc: a waiting transaction ${w.hash} from ${from} (nonce ${next}) was not accepted: ${"error" in sent ? sent.error.message : "no answer"}`);
        return;
      }
      next++;
    }
  }

  async function sendRaw(params: unknown[], client: string): Promise<Up> {
    const raw = params[0];
    if (params.length !== 1 || typeof raw !== "string" || !isHexBytes(raw, { upper: true, empty: false })) return err(-32602, "Send the signed transaction as one 0x hex string.");
    if (raw.slice(0, 4).toLowerCase() === "0x" + FRAME_TX_TYPE.toString(16).padStart(2, "0")) return sendFrame(raw, client);
    let tx: ReturnType<typeof parseTransaction>, from: string;
    try {
      tx = parseTransaction(raw as Hex);
      from = (await recoverTransactionAddress({ serializedTransaction: raw as never })).toLowerCase();
    } catch {
      return err(-32602, "That is not a signed transaction this chain can read.");
    }
    if (tx.chainId === undefined) return err(-32000, `This transaction is not tied to a chain. Sign it for chain ${chainId}.`);
    if (tx.chainId !== chainId) return err(-32000, `This transaction is signed for chain ${tx.chainId}. This chain is ${chainId}.`);
    // reth accepts a transaction that pays less than the base fee and parks it: it is never pending and never built. Following it would hold a place
    // in the tracker's list for an hour, so ten thousand senders with a little dust each could fill the list. It is refused here, with the reason.
    const offered = tx.maxFeePerGas ?? tx.gasPrice;
    if (offered !== undefined) {
      const base = await baseFee();
      if (base !== null && offered < base) return err(-32000, `max fee per gas is below the current base fee: this transaction pays at most ${offered} wei per gas, and the base fee is ${base} wei. Sign it again with a higher max fee per gas.`);
      // The floor is on the tip, which is what the builder is paid: the priority fee a fee-market transaction offers (never more than its max fee leaves above the base fee; a priority fee of 0 is
      // left out of the encoding, so it reads as missing and counts as 0), or a legacy or access-list transaction's gas price above the base fee. The kind is chosen by the type, not by the field.
      if (minTip > 0n) {
        const room = offered - (base ?? 0n);
        const offeredTip = tx.type === "legacy" || tx.type === "eip2930" ? room : (tx.maxPriorityFeePerGas ?? 0n);
        const tip = offeredTip < room ? offeredTip : room;
        if (tip < minTip) return err(-32000, `transaction underpriced: this transaction pays a tip of ${tip} wei per gas, and this RPC takes at least ${minTip} wei per gas. Sign it again with a max priority fee per gas of at least ${minTip} wei, and a max fee per gas of at least the base fee plus that (for a legacy transaction, a gas price of at least that).`);
      }
    }
    // One sender's sends go through reth one after another, in the order they arrive: the nonce check below reads reth's pool, so the
    // second transaction of a batch (or of two overlapping requests) has to read it after the first is in the pool.
    const call: CheckedCall[] = tx.to ? [{ from, to: tx.to, data: tx.data ?? "0x", value: "0x" + (tx.value ?? 0n).toString(16), gas: "0x" + (tx.gas ?? 0n).toString(16) }] : []; // a creation records no leg
    const fee = "maxFeePerGas" in tx && tx.maxFeePerGas !== undefined ? tx.maxFeePerGas : "gasPrice" in tx ? (tx.gasPrice ?? 0n) : 0n;
    const send: Sendable = { hash: keccak256(raw as Hex), nonce: tx.nonce ?? 0, calls: call, need: (tx.value ?? 0n) + (tx.gas ?? 0n) * fee, frame: false };
    return inLane(from, () => sendLocked(raw, send, from, client));
  }

  /**
   * A type 0x06 (frame) transaction. Its sender is its own field (it has no signature to recover), its hash is the EIP's (the node answers with the same), and its max fee is a
   * total for the gas it may use: it is checked against what the base fee needs for that gas, and its tip is what it pays above the base fee for each unit of it. The static
   * rules, the profile and the pool's rules are the node's to apply; this refuses only what it cannot read or hash and what the checks above say.
   */
  async function sendFrame(raw: string, client: string): Promise<Up> {
    let tx: FrameTx, hash: string, a: ReturnType<typeof anchors>;
    try {
      tx = decodeFrameTx(Buffer.from(raw.slice(2), "hex"));
    } catch {
      return err(-32602, "That is not a signed transaction this chain can read.");
    }
    if (tx.nonceKeysLen !== 0) return err(-32000, "This chain does not take nonce keys. Send the transaction with an empty list of nonce keys.");
    if (tx.chainId !== BigInt(chainId)) return err(-32000, `This transaction is signed for chain ${tx.chainId}. This chain is ${chainId}.`);
    try {
      hash = frameTxHash(tx);
      a = anchors(tx);
    } catch {
      return err(-32602, "That is not a signed transaction this chain can read.");
    }
    const base = await baseFee();
    let terms: ReturnType<typeof feeTerms>;
    try {
      terms = feeTerms(tx, a.maxGas, base ?? 0n);
    } catch {
      const needs = a.maxGas * (base ?? 0n);
      return err(-32000, `max fee is below what the current base fee needs: this transaction offers at most ${tx.maxFee} wei in all, and the base fee of ${base} wei for the ${a.maxGas} gas it may use needs ${needs} wei. Sign it again with a higher max fee.`);
    }
    if (minTip > 0n && terms.tipPerGas < minTip) {
      return err(-32000, `transaction underpriced: this transaction pays a tip of ${terms.tipPerGas} wei per gas, and this RPC takes at least ${minTip} wei per gas. Sign it again with a max priority fee per gas of at least ${minTip} wei, and a max fee that leaves room for it above what the base fee needs for the gas it may use.`);
    }
    // The static rules read the fields alone: a transaction that breaks one is refused here, before it takes a place in the sender's lane or any check is asked about it.
    const broken = staticCheck(tx);
    if (broken !== null) return err(-32000, `This transaction breaks a rule of frame transactions (${broken}), so no block would take it. Fix it and send it again.`);
    const sender = tx.sender;
    const calls: CheckedCall[] = tx.frames.filter((f) => f.mode === 0 || f.mode === 2).map((f) => ({
      from: f.mode === 2 ? sender : ENTRY_POINT, to: f.target ?? sender, data: "0x" + Buffer.from(f.data).toString("hex"), value: "0x" + f.value.toString(16), gas: "0x" + f.execLimit.toString(16),
    }));
    const send: Sendable = { hash, nonce: Number(tx.nonce), calls, need: 0n, frame: true };
    // A client's sends naming one account run one after another in that client's own lane for the account, and the lane holds a few at a time: a sender is a field anyone can
    // write, so a client's sends must not queue without bound, and another client's sends naming the account neither wait for them nor count against them. The account's own
    // signed sends stay in the account's lane, which these never join; one of these waits for the account's lane as it stands when it arrives.
    const key = `${client}\u0000${sender}`;
    const mine = frameJobs.get(key) ?? 0;
    if (mine >= maxFrameJobsPerClient) {
      return err(-32005, `This client already has a frame transaction for the account ${sender} being checked. Try again in a few seconds.`);
    }
    frameJobs.set(key, mine + 1);
    const account = lanes.get(sender) ?? Promise.resolve();
    try {
      return await inLane(key, async () => {
        await account;
        return sendLocked(raw, send, sender, client);
      }, frameLanes);
    } finally {
      const left = (frameJobs.get(key) ?? 1) - 1;
      if (left > 0) frameJobs.set(key, left); else frameJobs.delete(key);
    }
  }

  async function sendLocked(raw: string, tx: Sendable, from: string, client: string): Promise<Up> {
    const { hash } = tx, lower = raw.toLowerCase();
    // A transaction ahead of the sender's next nonce cannot go into a block yet. Following it would fill the tracker's list with
    // entries that wait for something the sender may never send, so it is not sent to reth or followed: it waits here, within bounds, for the nonce before it.
    const nonce = tx.nonce;
    const pool = await up("eth_getTransactionCount", [from, "pending"]);
    if ("error" in pool) return pool;
    const next = quantity(pool.result);
    if (Number.isNaN(next)) throw new Unreachable("eth_getTransactionCount: not a number");
    // A call that would record a Canton leg with no Canton side is never mined and holds up the sender's later transactions: it is refused here, with the reason,
    // before it takes a nonce. A creation records no leg. The check says nothing when it cannot tell, and then the send goes on. It runs inside the sender's lane and
    // only for a nonce that is not used yet (a held one too): a transaction that is already in the pool or mined gets reth's own answer ("already known", "nonce too low").
    // A type 0x06 transaction is never held: its sender is a field nobody has signed for, so holding it would let anyone fill an account's held list or replace one of its
    // held transactions, and the pool keeps one pending frame transaction for each sender, so a held one would be sent while the one before it is still pending.
    if (tx.frame && nonce > next) {
      return err(-32000, `nonce too high: this transaction has nonce ${nonce}, and the chain expects ${next} next. A frame transaction is sent only at the sender's next nonce: send it when the transactions before it are in.`);
    }
    if (o.legCheck && nonce >= next) {
      const reason = await checkLegs(o.legCheck, tx.calls);
      if (reason) return err(-32000, `This transaction would ask Canton for a leg that has no Canton side now, so no block would take it and it would hold up your later transactions. Make its Canton side first, then send it again. ${reason}`);
    }
    if (nonce > next) {
      // Only an account that can pay for the transaction has it held: a key with no funds is refused here, as reth refuses it, so that keys made for the purpose cannot fill the list.
      if (nonce - next <= maxNonceAhead) {
        const poor = await unfunded(tx.need, from);
        if (poor) return poor;
      }
      return hold(lower, hash, from, nonce, next, client);
    }
    const sent = await forward(lower, hash, from, nonce, raw);
    // The nonce it took may be the one the waiting transactions of the sender wait for.
    // The account's held transactions are the account's lane's: a frame send, which is not in that lane, releases them there.
    const released = () => (tx.frame ? inLane(from, () => release(from, nonce + 1)) : release(from, nonce + 1));
    if ("result" in sent || ("error" in sent && REFUSED_ANSWER.test(sent.error.message))) await released().catch((e) => console.error(`rpc: cannot send on the waiting transactions of ${from}: ${(e as Error).message}`));
    return sent;
  }

  /**
   * Asks the leg check about each call in turn, for at most `legCheckDeadlineMs` in all: a transaction of many frames, with a sender nobody has signed for, cannot hold
   * the sender's lane for longer than one check may take. Past the deadline the calls not asked are left unchecked, as when the service is not there.
   */
  async function checkLegs(check: LegCheck, calls: CheckedCall[]): Promise<string | null> {
    if (calls.length === 0) return null;
    let over = false, timer: ReturnType<typeof setTimeout> | undefined;
    const late = new Promise<null>((ok) => { timer = setTimeout(() => { over = true; ok(null); }, legCheckDeadlineMs); });
    const run = (async (): Promise<string | null> => {
      for (const call of calls) {
        if (over) return null;
        if (legChecks >= legCheckConcurrency) return null; // all the slots are taken: the call goes on unchecked, as when the check is busy
        legChecks++;
        let reason: string | null;
        try {
          reason = await check(call);
        } finally {
          legChecks--;
        }
        if (reason && !over) return reason;
      }
      return null;
    })();
    run.catch(() => undefined); // an answer that comes after the deadline is not read
    try {
      return await Promise.race([run, late]);
    } finally {
      clearTimeout(timer);
      over = true;
    }
  }

  /**
   * An error when the sender's balance (reth's pending state) is empty or cannot pay for the transaction's value and its gas at its fee cap, as reth's own check says it;
   * null when it can. A transaction that is not held is checked by reth itself.
   */
  async function unfunded(need: bigint, from: string): Promise<Up | null> {
    const got = await up("eth_getBalance", [from, "pending"]);
    if ("error" in got) return got;
    if (typeof got.result !== "string" || !QUANTITY.test(got.result)) throw new Unreachable("eth_getBalance: not a quantity");
    const have = BigInt(got.result);
    if (have === 0n || have < need) {
      return err(-32000, `insufficient funds for gas * price + value: the account ${from} has ${have} and this transaction needs ${need}. A transaction ahead of the account's next nonce waits only when the account can pay for it.`);
    }
    return null;
  }

  /** Keeps a transaction that is ahead of the sender's next nonce until the ones before it arrive, and answers with its hash, as a node that queues it does. */
  function hold(lower: string, hash: string, from: string, nonce: number, next: number, client: string): Up {
    if (nonce - next > maxNonceAhead) {
      return err(-32000, `nonce too far ahead: this transaction has nonce ${nonce}, and the chain expects ${next} next. A transaction can wait for at most ${maxNonceAhead} missing nonces before it: send the missing transactions first.`);
    }
    expire();
    const same = waiting.get(from)?.get(nonce);
    if (same?.hash === hash) return { result: hash };
    const replaced = same?.raw.length ?? 0;
    if ((waitingBy.get(client) ?? 0) - (same?.client === client ? 1 : 0) >= maxQueuedPerClient) {
      return err(-32005, `You already have ${maxQueuedPerClient} transactions held back for a missing nonce on this RPC. Send the missing transactions first, or try again in a moment.`);
    }
    if (waitingCount - (same ? 1 : 0) >= maxQueued || waitingBytes - replaced + lower.length > maxQueuedBytes) {
      return err(-32005, `This RPC is holding as many transactions as it can for a missing nonce right now (${maxQueued} transactions, ${Math.round(maxQueuedBytes / 1024)} KiB). Send the missing transactions first, or try again in a moment.`);
    }
    if (same) forget(from, nonce); // a new transaction with the same nonce takes its place, as a replacement does on a node
    let q = waiting.get(from);
    if (!q) waiting.set(from, (q = new Map()));
    q.set(nonce, { raw: lower, hash, at: now(), client });
    waitingBy.set(client, (waitingBy.get(client) ?? 0) + 1);
    waitingCount++;
    waitingBytes += lower.length;
    if (!waitingTimer) { waitingTimer = setInterval(drainAll, 1000); waitingTimer.unref(); }
    return { result: hash };
  }

  /** What follows the nonce check: the tracker is asked, reth is sent the transaction, and the tracker follows it. */
  async function forward(lower: string, hash: string, from: string, nonce: number, rawAsSent?: string): Promise<Up> {
    const raw = rawAsSent ?? lower;
    // Ask before reth takes it: a transaction that cannot be followed is refused, not accepted and then forgotten.
    const full = tracker.admit(lower, hash, from);
    if (full) return err(-32005, full);
    /** The tracker is a safety net. Its failure never turns a send that reth took into an error. */
    const follow = (): void => {
      try {
        tracker.track(lower, hash, from, nonce, "rpc");
      } catch (e) {
        console.error(`rpc: cannot follow ${hash}: ${(e as Error).message}`);
      }
    };
    let sent: Up;
    try {
      sent = await up("eth_sendRawTransaction", [raw]);
    } catch (e) {
      // reth may have taken it before the wait ran out. If so, the wallet's answer is an error and the tracker is the only one who knows.
      if (e instanceof Unreachable) follow();
      throw e;
    }
    // A hash is returned only when reth accepted the transaction, and reth's answer is returned as it is.
    if ("result" in sent && typeof sent.result === "string") {
      const answered = sent.result.toLowerCase();
      if (answered !== hash) console.error(`rpc: reth's hash ${answered} is not the hash this RPC computed for the transaction`);
      follow();
    } else if ("error" in sent && REFUSED_ANSWER.test(sent.error.message)) {
      follow(); // reth holds it already, from an earlier send
    }
    return sent;
  }

  /** A reward of the fee history raised to the floor. */
  const raised = (v: unknown): unknown => (typeof v === "string" && QUANTITY.test(v) && BigInt(v) < minTip ? "0x" + minTip.toString(16) : v);

  async function handle(method: string, params: unknown[], fin: () => Promise<number>, client: string): Promise<Up> {
    if (!PUBLIC_METHODS.has(method)) return err(-32601, `The method ${method} does not exist or is not available.`);
    const bad = err(-32602, "Invalid params.");
    switch (method) {
      case "eth_sendRawTransaction": {
        // Before the signature is read: a refused send costs the explorer next to nothing, and every send counts, malformed or not.
        const wait = takeSend(client, 1);
        if (wait !== null) return err(-32005, `Rate limited: this RPC takes at most ${sendBurst} transactions at once and ${sendsPerHour} an hour from one network address. Try again in ${wait} s.`);
        return sendRaw(params, client);
      }
      case "eth_blockNumber":
        return { result: hex(await fin()) };
      case "eth_getBlockByNumber": {
        const p = await pin(params[0], await fin(), false);
        if ("bad" in p) return bad;
        return "above" in p ? { result: null } : up(method, [p.value, ...params.slice(1)]);
      }
      case "eth_feeHistory": {
        const f = await fin(), p = await pin(params[1], f, false);
        if (params.length < 2 || "bad" in p) return bad;
        const r = await up(method, [params[0], "above" in p ? hex(f) : p.value, ...params.slice(2)]);
        // With a floor, no block's reward is shown under it: a wallet that prices its tip from the history pays the floor.
        if (minTip === 0n || !("result" in r) || !isObject(r.result) || !Array.isArray(r.result.reward)) return r;
        return { result: { ...r.result, reward: r.result.reward.map((row: unknown) => (Array.isArray(row) ? row.map(raised) : row)) } };
      }
      case "eth_gasPrice":
      case "eth_maxPriorityFeePerGas": {
        const r = await up(method, params);
        if (minTip === 0n || !("result" in r) || typeof r.result !== "string" || !QUANTITY.test(r.result)) return r;
        // A price that clears the floor: twice the base fee and the floor for a gas price (the headroom wallets put into a max fee, so a send priced from it stays above the floor when the base fee rises), the floor for a tip.
        const floor = method === "eth_gasPrice" ? 2n * ((await baseFee()) ?? 0n) + minTip : minTip;
        return { result: BigInt(r.result) >= floor ? r.result : "0x" + floor.toString(16) };
      }
      case "eth_getBlockByHash": {
        const f = await fin(); // the finalized number is read before the block, so the block cannot be newer than it
        const r = await up(method, params);
        if (!("result" in r) || !isObject(r.result)) return r;
        const n = quantity(r.result.number);
        return n <= f && (await canonical(n, r.result.hash)) ? r : { result: null };
      }
      case "eth_getTransactionByHash": {
        const f = await fin();
        const r = await up(method, params);
        if (!("result" in r) || !isObject(r.result) || r.result.blockNumber === null) return r; // in the pool: no block yet, which is the honest answer
        const n = quantity(r.result.blockNumber);
        if (n <= f) return (await canonical(n, r.result.blockHash)) ? r : { result: null }; // not the block at that height: not shown
        // Its block is still being proven: until it is final the transaction is shown as the pool's are, with no block yet.
        return { result: { ...r.result, blockHash: null, blockNumber: null, transactionIndex: null } };
      }
      case "eth_getTransactionReceipt": {
        const f = await fin();
        const r = await up(method, params);
        if (!("result" in r) || !isObject(r.result)) return r;
        const n = quantity(r.result.blockNumber);
        return n <= f && (await canonical(n, r.result.blockHash)) ? r : { result: null };
      }
      case "eth_getLogs": {
        const f = await fin(), filter = params[0];
        if (!isObject(filter) || params.length !== 1) return bad;
        if (filter.blockHash !== undefined) {
          const b = await pin({ blockHash: filter.blockHash }, f);
          return "above" in b ? { result: [] } : "bad" in b ? bad : up(method, params);
        }
        const from = await pin(filter.fromBlock, f, false), to = await pin(filter.toBlock, f, false);
        if ("bad" in from || "bad" in to) return bad;
        if ("above" in from) return { result: [] };
        return up(method, [{ ...filter, fromBlock: from.value, toBlock: "above" in to ? hex(f) : to.value }]);
      }
    }
    const at = STATE_AT[method];
    if (at === undefined) return up(method, params);
    // The pool's count is what a wallet needs to pick its next nonce.
    if (method === "eth_getTransactionCount" && params[1] === "pending") return up(method, params);
    // The newest block (reth's "latest", which may not be final yet) is shown to two calls that change nothing: an eth_call that asks for "pending", and an
    // estimate with no block, "latest" or "pending". A wallet prices a step that rests on the sender's own step in a block, and a page reads the allowance and the pool's prices.
    // Every other read, "pending" of a balance, code or storage included, stays at the finalized block.
    const newest = method === "eth_call" ? params[1] === "pending" : method === "eth_estimateGas" && [undefined, null, "latest", "pending"].includes(params[1] as never);
    if (newest && params.length >= 1) {
      // On that block's state, in the context of the block after it: a transaction sent now is built there. The client's own state overrides and block overrides come
      // after, and its block override fields win one by one. Without a readable newest block, or with a block override that is not an object (reth says what is wrong with it), the call is the one it was.
      const head = params[3] === undefined || params[3] === null || isObject(params[3]) ? await newestBlock() : null;
      if (!head) return up(method, [params[0], "latest", ...params.slice(2)]);
      return up(method, [params[0], head.hash, params[2] ?? null, { ...nextBlock(head), ...(isObject(params[3]) ? params[3] : {}) }]);
    }
    if (params.length < at) return up(method, params); // reth names the missing argument
    const p = await pin(params[at], await fin());
    if ("bad" in p) return bad;
    if ("above" in p) return err(-32000, NOT_FINAL);
    const next = [...params];
    next[at] = p.value;
    return up(method, next);
  }

  /** One call of a request, answered as JSON-RPC. */
  async function one(req: unknown, fin: () => Promise<number>, refused: { n: number }, client: string): Promise<unknown> {
    if (!isObject(req) || typeof req.method !== "string" || (req.params !== undefined && !Array.isArray(req.params))) {
      return { jsonrpc: "2.0", id: null, ...err(-32600, "Invalid request.") };
    }
    const callId: Id = typeof req.id === "string" || typeof req.id === "number" ? req.id : null;
    // A heavy call takes a slot, or waits for one in a short queue, or is refused at once. A light call goes straight through.
    let release: (() => void) | null | undefined;
    if (isHeavy(req.method)) {
      release = await heavy.acquire();
      if (release === null) {
        refused.n++;
        return { jsonrpc: "2.0", id: callId, ...err(-32005, "The RPC is busy with other calls of this kind. Try again in 1 s.") };
      }
    }
    try {
      return { jsonrpc: "2.0", id: callId, ...(await handle(req.method, (req.params as unknown[] | undefined) ?? [], fin, client)) };
    } catch (e) {
      console.error(`rpc: ${(e as Error).message}`);
      // reth does not stop a call when the explorer stops waiting for it. A heavy call that timed out keeps its place for one more
      // timeout, so abandoned calls that reth may still be running count against the cap and do not let more in meanwhile.
      if (release && e instanceof Unreachable && e.timedOut) {
        const held = release;
        release = undefined;
        setTimeout(held, timeoutMs).unref();
      }
      return { jsonrpc: "2.0", id: callId, ...err(-32603, e instanceof Unreachable ? "The chain cannot be reached right now. Try again in a moment." : "Something went wrong in the RPC. Try again in a moment.") };
    } finally {
      release?.();
    }
  }

  return async (text, ip) => {
    let parsed: unknown;
    try {
      parsed = JSON.parse(text);
    } catch {
      parsed = undefined;
    }
    const batch = Array.isArray(parsed) ? (parsed as unknown[]) : null;
    const wait = take(ip, batch ? Math.max(1, batch.length) : 1);
    if (wait !== null) {
      return { status: 429, headers: { "retry-after": String(wait) }, body: { jsonrpc: "2.0", id: null, ...err(-32005, `Too many requests. Try again in ${wait} s.`) } };
    }
    if (parsed === undefined) return { status: 200, body: { jsonrpc: "2.0", id: null, ...err(-32700, "Parse error: the body is not JSON.") } };
    if (batch && batch.length > MAX_BATCH) return { status: 200, body: { jsonrpc: "2.0", id: null, ...err(-32600, `A batch holds at most ${MAX_BATCH} calls.`) } };
    if (batch && batch.length === 0) return { status: 200, body: { jsonrpc: "2.0", id: null, ...err(-32600, "An empty batch.") } };
    // Many clients together cannot hold more than `maxInFlight` requests: the rest are told to come back, and reth is not saturated.
    if (inFlight >= maxInFlight) {
      return { status: 503, headers: { "retry-after": "1" }, body: { jsonrpc: "2.0", id: null, ...err(-32005, "The RPC is busy. Try again in a moment.") } };
    }
    inFlight++;
    try {
      // One view of the chain for the whole request.
      let seen: Promise<number> | undefined;
      const fin = () => (seen ??= finalizedNumber());
      const refused = { n: 0 };
      const body = batch ? await Promise.all(batch.map((r) => one(r, fin, refused, clientKey(ip)))) : await one(parsed, fin, refused, clientKey(ip));
      // Told to come back: 429 with Retry-After when every call of the request was refused. A batch that was partly answered keeps
      // its 200, and each refused call carries the error.
      const all = refused.n > 0 && refused.n === (batch ? batch.length : 1);
      return all ? { status: 429, headers: { "retry-after": "1" }, body } : { status: 200, body };
    } finally {
      inFlight--;
    }
  };
}
