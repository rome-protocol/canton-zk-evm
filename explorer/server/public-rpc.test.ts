import { afterEach, describe, expect, it, vi } from "vitest";
import type { Server } from "node:http";
import type { AddressInfo } from "node:net";
import { generatePrivateKey, privateKeyToAccount } from "viem/accounts";
import { keccak256, type Hex } from "viem";
import { clientKey, createPublicRpc, MAX_BATCH, MAX_NONCE_AHEAD, PUBLIC_METHODS, type PublicRpc } from "./public-rpc.ts";
import { createHttpServer } from "./http.ts";
import { createTracker } from "./tracker.ts";
import type { LegCheck } from "./leg-check.ts";
import { startFakeReth, type FakeReth } from "../test/fake-reth.ts";
import { readFileSync } from "node:fs";
import { decodeFrameTx, encodeFrameTx, txHash as frameTxHash } from "./frame-tx.ts";

const CHAIN = 770101, FINAL = 5, HEAD = 6;
const ACCOUNT = privateKeyToAccount(generatePrivateKey());
const hx = (n: number) => "0x" + n.toString(16);
const hashOf = (n: number) => "0x" + n.toString(16).padStart(2, "0").repeat(32);
/** A block's own time, in seconds: far from the fake clock's (1,000 s), so the next block's time is the clock's unless a test moves it. */
const timeOf = (n: number) => 100 + n;
const block = (n: number) => ({ number: hx(n), hash: hashOf(n), timestamp: hx(timeOf(n)), transactions: [] });
/** The block overrides of the next block when the fake clock is at 1,000 s: the newest block's number plus one, and the clock's time. */
const NEXT = { number: hx(HEAD + 1), time: hx(1000) };
const txIn = (h: string, n: number | null) => ({ hash: h, blockNumber: n === null ? null : hx(n), blockHash: n === null ? null : hashOf(n), nonce: "0x1" });
const receiptIn = (h: string, n: number) => ({ transactionHash: h, blockNumber: hx(n), blockHash: hashOf(n), status: "0x1" });
const TX_FINAL = "0x" + "f1".repeat(32), TX_PROVING = "0x" + "f2".repeat(32), TX_POOL = "0x" + "f3".repeat(32);

let reth: FakeReth | undefined, server: Server | undefined;
afterEach(async () => { await reth?.close(); await new Promise<void>((ok) => (server ? server.close(() => ok()) : ok())); reth = server = undefined; vi.restoreAllMocks(); });

/** What reth was asked, per method, so a test can see what the public RPC forwarded. */
type Seen = Record<string, unknown[][]>;

interface Setup { rpc: PublicRpc; seen: Seen; tracked: unknown[][]; clock: { now: number }; call: (method: string, ...params: unknown[]) => Promise<{ result?: unknown; error?: { code: number; message: string } }> }

async function boot(over: Record<string, unknown> = {}, opts: { rate?: number; sends?: { sendsPerHour?: number; sendBurst?: number }; ttl?: number; timeoutMs?: number; maxInFlight?: number; admit?: () => string | null; trackThrows?: boolean; order?: string[]; pub?: { minTipWei?: bigint; maxNonceAhead?: number; maxQueued?: number; maxQueuedBytes?: number; maxQueuedPerClient?: number; sweepSendersPerTick?: number; queueTtlMs?: number; legCheck?: LegCheck; legCheckDeadlineMs?: number; maxFrameJobsPerClient?: number; legCheckConcurrency?: number }; tracker?: { admit: (raw: string, hash: string, from: string) => string | null; track: (...a: never[]) => unknown } } = {}): Promise<Setup> {
  const seen: Seen = {};
  const rec = (m: string, f: unknown) => (p: unknown[]) => { (seen[m] ??= []).push(p); opts.order?.push(m); return typeof f === "function" ? (f as (p: unknown[]) => unknown)(p) : f; };
  const handlers: Record<string, unknown> = {
    eth_chainId: hx(CHAIN),
    net_version: String(CHAIN),
    eth_getBlockByNumber: (p: unknown[]) => (p[0] === "finalized" ? block(FINAL) : p[0] === "latest" ? block(HEAD) : Number(p[0]) <= HEAD ? block(Number(p[0])) : null),
    eth_getBlockByHash: (p: unknown[]) => { const n = [0, 1, 2, 3, 4, 5, 6].find((i) => hashOf(i) === p[0]); return n === undefined ? null : block(n); },
    eth_getTransactionByHash: (p: unknown[]) => (p[0] === TX_FINAL ? txIn(TX_FINAL, 4) : p[0] === TX_PROVING ? txIn(TX_PROVING, HEAD) : p[0] === TX_POOL ? txIn(TX_POOL, null) : null),
    eth_getTransactionReceipt: (p: unknown[]) => (p[0] === TX_FINAL ? receiptIn(TX_FINAL, 4) : p[0] === TX_PROVING ? receiptIn(TX_PROVING, HEAD) : null),
    eth_getBalance: (p: unknown[]) => (p[1] === "pending" ? "0xde0b6b3a7640000" : "0x64"), // the pending balance (asked before a transaction is held) is 1 ether; the finalized one is 100 wei
    eth_getCode: "0x",
    eth_getStorageAt: "0x" + "0".repeat(64),
    eth_getTransactionCount: "0x3", // the default signed() transaction has nonce 3: the next one the chain expects
    eth_call: "0x",
    eth_estimateGas: "0x5208",
    eth_gasPrice: "0x1",
    eth_feeHistory: { oldestBlock: "0x1" },
    eth_getLogs: [{ logIndex: "0x0" }],
    eth_sendRawTransaction: (p: unknown[]) => keccak256(p[0] as Hex),
    eth_syncing: false,
    web3_clientVersion: "reth/test",
    ...over,
  };
  reth = await startFakeReth(Object.fromEntries(Object.entries(handlers).map(([m, f]) => [m, rec(m, f)])));
  const tracked: unknown[][] = [];
  const clock = { now: 1_000_000 };
  const rpc = createPublicRpc({ rethUrl: reth.url, timeoutMs: opts.timeoutMs ?? 1000, chainId: CHAIN, ratePerMinute: opts.rate ?? 100000, sendsPerHour: opts.sends?.sendsPerHour ?? 100000, sendBurst: opts.sends?.sendBurst ?? 100000, maxInFlight: opts.maxInFlight,
    tracker: opts.tracker ?? { admit: () => opts.admit?.() ?? null, track: (...a) => { if (opts.trackThrows) throw new Error("disk"); tracked.push(a); } }, now: () => clock.now, finalizedTtlMs: opts.ttl ?? 0, ...(opts.pub ?? {}) });
  let n = 0;
  const call = async (method: string, ...params: unknown[]) => {
    const answer = await rpc(JSON.stringify({ jsonrpc: "2.0", id: ++n, method, params }), "1.2.3.4");
    expect(answer.status).toBe(200);
    return answer.body as { result?: unknown; error?: { code: number; message: string } };
  };
  return { rpc, seen, tracked, clock, call };
}

async function signed(over: Record<string, unknown> = {}): Promise<Hex> {
  return ACCOUNT.signTransaction({ type: "eip1559", chainId: CHAIN, nonce: 3, to: "0x" + "ab".repeat(20), value: 1n, gas: 21000n, maxFeePerGas: 10n ** 9n, maxPriorityFeePerGas: 1n, ...over } as never);
}

describe("the methods", () => {
  it("answers the twenty methods on the list and says -32601 to anything else", async () => {
    expect(PUBLIC_METHODS.size).toBe(20);
    const { call, seen } = await boot();
    for (const m of ["eth_getBlockReceipts", "debug_traceTransaction", "txpool_content", "eth_accounts", "eth_sign", "admin_peers", "eth_subscribe"]) {
      expect((await call(m)).error?.code).toBe(-32601);
    }
    expect(Object.keys(seen)).toEqual([]);
    expect((await call("eth_chainId")).result).toBe(hx(CHAIN));
    expect((await call("net_version")).result).toBe(String(CHAIN));
  });

  it("answers a body that is not JSON, and one that is not a call, with the standard errors", async () => {
    const { rpc } = await boot();
    expect(((await rpc("{nope", "ip")).body as { error: { code: number } }).error.code).toBe(-32700);
    expect(((await rpc("5", "ip")).body as { error: { code: number } }).error.code).toBe(-32600);
    expect(((await rpc('{"method":"eth_chainId","params":5}', "ip")).body as { error: { code: number } }).error.code).toBe(-32600);
  });

  it("says it cannot reach the chain when reth is down, and does not hang", async () => {
    const { call } = await boot();
    await reth!.close();
    vi.spyOn(console, "error").mockImplementation(() => {});
    expect((await call("eth_chainId")).error).toMatchObject({ code: -32603 });
  });
});

describe("the final-only view", () => {
  it("answers the finalized number for eth_blockNumber, not reth's head", async () => {
    const { call } = await boot();
    expect((await call("eth_blockNumber")).result).toBe(hx(FINAL));
  });

  it("rewrites latest, safe, pending and finalized to the finalized number in a state read", async () => {
    const { call, seen } = await boot();
    for (const tag of ["latest", "safe", "pending", "finalized"]) await call("eth_getBalance", "0x" + "11".repeat(20), tag);
    await call("eth_getBalance", "0x" + "11".repeat(20));
    expect(seen.eth_getBalance!.map((p) => p[1])).toEqual([hx(FINAL), hx(FINAL), hx(FINAL), hx(FINAL), hx(FINAL)]);
    await call("eth_getCode", "0x" + "11".repeat(20), "latest");
    await call("eth_getStorageAt", "0x" + "11".repeat(20), "0x0", "latest");
    await call("eth_call", { to: "0x" + "11".repeat(20) }, "latest");
    await call("eth_estimateGas", { to: "0x" + "11".repeat(20) });
    expect(seen.eth_getCode![0]![1]).toBe(hx(FINAL));
    expect(seen.eth_getStorageAt![0]![2]).toBe(hx(FINAL));
    expect(seen.eth_call![0]![1]).toBe(hx(FINAL));
    expect(seen.eth_estimateGas![0]![1]).toBe(hashOf(HEAD));
  });

  it("runs eth_call at reth's newest block, in the next block's context, for pending only, and keeps latest, safe and finalized at the finalized block", async () => {
    const { call, seen } = await boot();
    const tx = { to: "0x" + "11".repeat(20) };
    for (const tag of ["pending", "latest", "safe", "finalized"]) await call("eth_call", tx, tag);
    await call("eth_call", tx);
    expect(seen.eth_call!.map((p) => p[1])).toEqual([hashOf(HEAD), hx(FINAL), hx(FINAL), hx(FINAL), hx(FINAL)]);
    expect(seen.eth_call![0]).toEqual([tx, hashOf(HEAD), null, NEXT]);
    expect(seen.eth_call![1]).toEqual([tx, hx(FINAL)]);
  });

  it("gives eth_call at pending the state overrides and block overrides of the client, which win over the next block's", async () => {
    const { call, seen } = await boot();
    const tx = { to: "0x" + "11".repeat(20) }, state = { ["0x" + "22".repeat(20)]: { balance: "0x1" } };
    await call("eth_call", tx, "pending", state, { time: "0x5" });
    expect(seen.eth_call![0]).toEqual([tx, hashOf(HEAD), state, { ...NEXT, time: "0x5" }]);
  });

  it("falls back to reth's newest block as it was for eth_call at pending when the head cannot be read", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const { call, seen } = await boot({ eth_getBlockByNumber: (p: unknown[]) => { if (p[0] === "latest") throw new Error("down"); return block(FINAL); } });
    const tx = { to: "0x" + "11".repeat(20) }, state = { ["0x" + "22".repeat(20)]: { balance: "0x1" } };
    expect((await call("eth_call", tx, "pending", state)).result).toBe("0x");
    expect(seen.eth_call![0]).toEqual([tx, "latest", state]);
  });

  it("keeps pending the finalized block for every other state read, and the pool for the count", async () => {
    const { call, seen } = await boot();
    const who = "0x" + "11".repeat(20);
    await call("eth_getBalance", who, "pending");
    await call("eth_getCode", who, "pending");
    await call("eth_getStorageAt", who, "0x0", "pending");
    await call("eth_getTransactionCount", who, "pending");
    expect(seen.eth_getBalance![0]![1]).toBe(hx(FINAL));
    expect(seen.eth_getCode![0]![1]).toBe(hx(FINAL));
    expect(seen.eth_getStorageAt![0]![2]).toBe(hx(FINAL));
    expect(seen.eth_getTransactionCount![0]![1]).toBe("pending");
  });

  it("prices eth_estimateGas at reth's newest block, in the next block's context, when no block, latest or pending is asked, and keeps the other blocks as they were", async () => {
    const { call, seen } = await boot();
    const tx = { to: "0x" + "11".repeat(20) };
    await call("eth_estimateGas", tx);
    await call("eth_estimateGas", tx, "latest");
    await call("eth_estimateGas", tx, "pending");
    await call("eth_estimateGas", tx, null);
    await call("eth_estimateGas", tx, "safe");
    await call("eth_estimateGas", tx, "finalized");
    await call("eth_estimateGas", tx, "0x3");
    await call("eth_estimateGas", tx, hashOf(4));
    expect(seen.eth_estimateGas!.map((p) => p[1])).toEqual([hashOf(HEAD), hashOf(HEAD), hashOf(HEAD), hashOf(HEAD), hx(FINAL), hx(FINAL), "0x3", hashOf(4)]);
    // The state and the context come from one header: reth's newest, by its hash, with that block's number plus one and a time.
    for (const i of [0, 1, 2, 3]) expect(seen.eth_estimateGas![i]).toEqual([tx, hashOf(HEAD), null, NEXT]);
    // A pinned block carries no override: it is a block that has been, and runs as it was.
    for (const i of [4, 5, 6, 7]) expect(seen.eth_estimateGas![i]).toHaveLength(2);
    expect((await call("eth_estimateGas", tx, hx(HEAD))).error?.message).toMatch(/not final/);
    expect((await call("eth_estimateGas", tx, hashOf(HEAD))).error?.message).toMatch(/not final/);
  });

  it("stamps the next block with the clock when the clock is ahead of the newest block, and with the newest block's time plus one when it is not", async () => {
    let time = 100;
    const { call, seen, clock } = await boot({ eth_getBlockByNumber: (p: unknown[]) => (p[0] === "finalized" ? block(FINAL) : { ...block(HEAD), timestamp: hx(time) }) });
    const tx = { to: "0x" + "11".repeat(20) };
    clock.now = 1_000_999; // 1,000 s and a fraction: whole seconds, as the builder stamps
    for (const t of [100, 1000, 1001, 5000]) { time = t; await call("eth_estimateGas", tx); } // the clock ahead; the same second as the newest block; one second ahead; the clock behind it
    expect(seen.eth_estimateGas!.map((p) => (p[3] as { time: string }).time)).toEqual([hx(1000), hx(1001), hx(1002), hx(5001)]);
  });

  it("reads reth's newest block for every estimate, never from a cache, so the state and the context come from one header", async () => {
    let head = HEAD;
    const { call, seen } = await boot({ eth_getBlockByNumber: (p: unknown[]) => (p[0] === "finalized" ? block(FINAL) : block(head)) }, { ttl: 60_000 });
    const tx = { to: "0x" + "11".repeat(20) };
    await call("eth_estimateGas", tx);
    head = HEAD + 1;
    await call("eth_estimateGas", tx);
    expect(seen.eth_estimateGas!.map((p) => [p[1], (p[3] as { number: string }).number])).toEqual([[hashOf(HEAD), hx(HEAD + 1)], [hashOf(HEAD + 1), hx(HEAD + 2)]]);
  });

  it("passes the state overrides of an estimate on, and the transaction as it was sent", async () => {
    const { call, seen } = await boot();
    const tx = { to: "0x" + "11".repeat(20), data: "0x1234" }, over = { ["0x" + "22".repeat(20)]: { balance: "0x1" } };
    await call("eth_estimateGas", tx, "pending", over);
    expect(seen.eth_estimateGas![0]).toEqual([tx, hashOf(HEAD), over, NEXT]);
  });

  it("lets the client's own block overrides win, field by field, over the next block's", async () => {
    const { call, seen } = await boot();
    const tx = { to: "0x" + "11".repeat(20) };
    await call("eth_estimateGas", tx, "latest", null, { time: "0x5", gasLimit: "0x1c9c380" });
    await call("eth_estimateGas", tx, "latest", {}, { number: "0x63" });
    await call("eth_estimateGas", tx, "latest", {}, {});
    expect(seen.eth_estimateGas![0]).toEqual([tx, hashOf(HEAD), null, { ...NEXT, time: "0x5", gasLimit: "0x1c9c380" }]);
    expect(seen.eth_estimateGas![1]).toEqual([tx, hashOf(HEAD), {}, { ...NEXT, number: "0x63" }]);
    expect(seen.eth_estimateGas![2]).toEqual([tx, hashOf(HEAD), {}, NEXT]);
  });

  it("leaves a block override that is not an object to reth, which says what is wrong with it", async () => {
    const { call, seen } = await boot();
    const tx = { to: "0x" + "11".repeat(20) };
    await call("eth_estimateGas", tx, "latest", null, "0x5");
    expect(seen.eth_estimateGas![0]).toEqual([tx, "latest", null, "0x5"]);
  });

  it("estimates as it did when reth's newest block cannot be read: never an error because of it", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const tx = { to: "0x" + "11".repeat(20) }, over = { ["0x" + "22".repeat(20)]: { balance: "0x1" } };
    const heads: Record<string, (p: unknown[]) => unknown> = {
      "reth fails the read": (p) => { if (p[0] === "latest") throw new Error("down"); return block(FINAL); },
      "no block yet": (p) => (p[0] === "latest" ? null : block(FINAL)),
      "not a block": (p) => (p[0] === "latest" ? "0x1" : block(FINAL)),
      "no time": (p) => (p[0] === "latest" ? { number: hx(HEAD), hash: hashOf(HEAD) } : block(FINAL)),
      "no hash": (p) => (p[0] === "latest" ? { number: hx(HEAD), timestamp: hx(100) } : block(FINAL)),
      "no number": (p) => (p[0] === "latest" ? { hash: hashOf(HEAD), timestamp: hx(100) } : block(FINAL)),
    };
    for (const [why, handler] of Object.entries(heads)) {
      const { call, seen } = await boot({ eth_getBlockByNumber: handler });
      const answer = await call("eth_estimateGas", tx, "pending", over);
      expect(answer.result, why).toBe("0x5208");
      expect(seen.eth_estimateGas![0], why).toEqual([tx, "latest", over]);
      await reth!.close();
      reth = undefined;
    }
  });

  it("estimates as it did when reth's newest block cannot be read in time", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const { call, seen } = await boot({ eth_getBlockByNumber: async (p: unknown[]) => { if (p[0] === "latest") await new Promise((ok) => setTimeout(ok, 300)); return block(p[0] === "latest" ? HEAD : FINAL); } }, { timeoutMs: 100 });
    // The head read times out; the call that follows it is reth's own answer, which does not need the head.
    expect((await call("eth_estimateGas", { to: "0x" + "11".repeat(20) })).result).toBe("0x5208");
    expect(seen.eth_estimateGas![0]).toEqual([{ to: "0x" + "11".repeat(20) }, "latest"]);
  });

  it("answers an estimate that reth refuses at the newest block with reth's error", async () => {
    const { rpc } = await boot({ eth_estimateGas: () => { throw Object.assign(new Error("execution reverted"), { code: 3 }); } });
    const answer = await rpc(JSON.stringify({ jsonrpc: "2.0", id: 1, method: "eth_estimateGas", params: [{ to: "0x" + "11".repeat(20) }] }), "1.2.3.4");
    expect(answer.status).toBe(200);
    expect((answer.body as { error?: unknown }).error).toBeDefined();
  });

  it("keeps a number at or below the finalized one, and the earliest block", async () => {
    const { call, seen } = await boot();
    await call("eth_getBalance", "0x" + "11".repeat(20), "0x3");
    await call("eth_getBalance", "0x" + "11".repeat(20), "earliest");
    await call("eth_getBalance", "0x" + "11".repeat(20), hx(FINAL));
    expect(seen.eth_getBalance!.map((p) => p[1])).toEqual(["0x3", "earliest", hx(FINAL)]);
  });

  it("gives an error for a state read above the finalized block, and does not ask reth", async () => {
    const { call, seen } = await boot();
    for (const m of ["eth_getBalance", "eth_getCode", "eth_getTransactionCount"]) {
      expect((await call(m, "0x" + "11".repeat(20), hx(HEAD))).error?.message).toMatch(/not final/);
    }
    expect((await call("eth_call", { to: "0x" + "11".repeat(20) }, hx(HEAD))).error?.code).toBe(-32000);
    expect(seen.eth_getBalance).toBeUndefined();
  });

  it("refuses a block argument that is nonsense", async () => {
    const { call } = await boot();
    expect((await call("eth_getBalance", "0x" + "11".repeat(20), "yesterday")).error?.code).toBe(-32602);
    expect((await call("eth_getBlockByNumber", 7, false)).error?.code).toBe(-32602);
  });

  it("reads a state call by block hash only when that block is final", async () => {
    const { call, seen } = await boot();
    expect((await call("eth_getBalance", "0x" + "11".repeat(20), { blockHash: hashOf(HEAD) })).error?.message).toMatch(/not final/);
    expect((await call("eth_getBalance", "0x" + "11".repeat(20), { blockHash: hashOf(2) })).result).toBe("0x64");
    expect(seen.eth_getBalance).toHaveLength(1);
  });

  it("keeps the pool's count for a wallet that asks for pending, and the finalized count for latest", async () => {
    const { call, seen } = await boot();
    await call("eth_getTransactionCount", "0x" + "11".repeat(20), "pending");
    await call("eth_getTransactionCount", "0x" + "11".repeat(20), "latest");
    expect(seen.eth_getTransactionCount!.map((p) => p[1])).toEqual(["pending", hx(FINAL)]);
  });

  it("answers a block read above the finalized block with null, and a block read at latest with the finalized block", async () => {
    const { call, seen } = await boot();
    expect((await call("eth_getBlockByNumber", hx(HEAD), false)).result).toBeNull();
    expect((await call("eth_getBlockByNumber", "latest", false)).result).toMatchObject({ number: hx(FINAL) });
    expect((await call("eth_getBlockByNumber", "pending", true)).result).toMatchObject({ number: hx(FINAL) });
    expect((await call("eth_getBlockByNumber", hx(2), false)).result).toMatchObject({ number: hx(2) });
    expect(seen.eth_getBlockByNumber!.filter((p) => p[0] !== "finalized").map((p) => p[0])).toEqual([hx(FINAL), hx(FINAL), hx(2)]);
  });

  it("answers a block by hash with null when the block is above the finalized one", async () => {
    const { call } = await boot();
    expect((await call("eth_getBlockByHash", hashOf(HEAD), false)).result).toBeNull();
    expect((await call("eth_getBlockByHash", hashOf(FINAL), false)).result).toMatchObject({ number: hx(FINAL) });
    expect((await call("eth_getBlockByHash", "0x" + "ee".repeat(32), false)).result).toBeNull();
  });

  it("answers a receipt in a block that is not final with null, and one in a final block as it is", async () => {
    const { call } = await boot();
    expect((await call("eth_getTransactionReceipt", TX_PROVING)).result).toBeNull();
    expect((await call("eth_getTransactionReceipt", TX_FINAL)).result).toMatchObject({ blockNumber: hx(4) });
    expect((await call("eth_getTransactionReceipt", TX_POOL)).result).toBeNull();
  });

  it("answers a transaction in a non-final block as a pending one (no block yet), one in the pool as pending, and a final one as it is", async () => {
    const { call } = await boot();
    expect((await call("eth_getTransactionByHash", TX_PROVING)).result).toMatchObject({ hash: TX_PROVING, blockHash: null, blockNumber: null, transactionIndex: null });
    expect((await call("eth_getTransactionByHash", TX_POOL)).result).toMatchObject({ hash: TX_POOL, blockNumber: null });
    expect((await call("eth_getTransactionByHash", TX_FINAL)).result).toMatchObject({ blockNumber: hx(4) });
  });

  it("clamps the logs' last block to the finalized one, and gives none when the first block is above it", async () => {
    const { call, seen } = await boot();
    await call("eth_getLogs", { fromBlock: "0x1", toBlock: "latest" });
    await call("eth_getLogs", { fromBlock: "0x1", toBlock: hx(HEAD) });
    await call("eth_getLogs", {});
    expect(seen.eth_getLogs!.map((p) => (p[0] as { fromBlock: string; toBlock: string }).toBlock)).toEqual([hx(FINAL), hx(FINAL), hx(FINAL)]);
    expect((seen.eth_getLogs![2]![0] as { fromBlock: string }).fromBlock).toBe(hx(FINAL));
    expect((await call("eth_getLogs", { fromBlock: hx(HEAD) })).result).toEqual([]);
    expect(seen.eth_getLogs).toHaveLength(3);
  });

  it("gives no logs for a block hash that is not final, and the logs of one that is", async () => {
    const { call } = await boot();
    expect((await call("eth_getLogs", { blockHash: hashOf(HEAD) })).result).toEqual([]);
    expect((await call("eth_getLogs", { blockHash: hashOf(3) })).result).toEqual([{ logIndex: "0x0" }]);
  });

  it("clamps the fee history's newest block", async () => {
    const { call, seen } = await boot();
    await call("eth_feeHistory", "0x4", "latest", [50]);
    await call("eth_feeHistory", "0x4", hx(HEAD), [50]);
    expect(seen.eth_feeHistory!.map((p) => p[1])).toEqual([hx(FINAL), hx(FINAL)]);
  });

  it("asks reth for the finalized number once for a whole batch", async () => {
    const { rpc, seen } = await boot();
    const answer = await rpc(JSON.stringify([
      { jsonrpc: "2.0", id: 1, method: "eth_blockNumber" }, { jsonrpc: "2.0", id: 2, method: "eth_getBalance", params: ["0x" + "11".repeat(20), "latest"] },
    ]), "ip");
    expect(answer.body).toEqual([{ jsonrpc: "2.0", id: 1, result: hx(FINAL) }, { jsonrpc: "2.0", id: 2, result: "0x64" }]);
    expect(seen.eth_getBlockByNumber).toHaveLength(1);
  });

  it("reuses the finalized number for the length of its lifetime and then asks again", async () => {
    const { call, seen, clock } = await boot({}, { ttl: 500 });
    await call("eth_blockNumber");
    await call("eth_blockNumber");
    expect(seen.eth_getBlockByNumber).toHaveLength(1);
    clock.now += 600;
    await call("eth_blockNumber");
    expect(seen.eth_getBlockByNumber).toHaveLength(2);
  });
});

describe("eth_sendRawTransaction", () => {
  it("hands reth the transaction, returns reth's hash, and gives the tracker the bytes, hash, sender and nonce", async () => {
    const { call, tracked, seen } = await boot();
    const raw = await signed();
    const answer = await call("eth_sendRawTransaction", raw);
    expect(answer.result).toBe(keccak256(raw));
    expect(seen.eth_sendRawTransaction).toEqual([[raw]]);
    expect(tracked).toEqual([[raw, keccak256(raw), ACCOUNT.address.toLowerCase(), 3, "rpc"]]);
  });

  it("refuses a transaction for another chain, and does not call reth or the tracker", async () => {
    const { call, tracked, seen } = await boot();
    const answer = await call("eth_sendRawTransaction", await signed({ chainId: 1 }));
    expect(answer.error).toMatchObject({ code: -32000 });
    expect(answer.error!.message).toMatch(/chain 1\b.*770101/);
    expect(seen.eth_sendRawTransaction).toBeUndefined();
    expect(tracked).toEqual([]);
  });

  it("refuses a transaction that is not tied to any chain", async () => {
    const { call, seen } = await boot();
    const legacy = await ACCOUNT.signTransaction({ type: "legacy", nonce: 0, to: "0x" + "ab".repeat(20), value: 1n, gas: 21000n, gasPrice: 10n ** 9n } as never);
    expect((await call("eth_sendRawTransaction", legacy)).error?.message).toMatch(/not tied to a chain/);
    expect(seen.eth_sendRawTransaction).toBeUndefined();
  });

  it("refuses bytes that are not a transaction", async () => {
    const { call, seen } = await boot();
    expect((await call("eth_sendRawTransaction", "0x1234")).error?.code).toBe(-32602);
    expect((await call("eth_sendRawTransaction", "nonsense")).error?.code).toBe(-32602);
    expect((await call("eth_sendRawTransaction")).error?.code).toBe(-32602);
    expect(seen.eth_sendRawTransaction).toBeUndefined();
  });

  it("returns reth's refusal as an error, with no hash, and tracks nothing", async () => {
    const { call, tracked } = await boot({ eth_sendRawTransaction: () => { throw "nonce too low"; } });
    const answer = await call("eth_sendRawTransaction", await signed());
    expect(answer.result).toBeUndefined();
    expect(answer.error).toMatchObject({ code: -32000, message: expect.stringContaining("nonce too low") });
    expect(tracked).toEqual([]);
  });
});

describe("a send that pays less than the base fee", () => {
  const withBase = (base: string | undefined) => ({ eth_getBlockByNumber: (p: unknown[]) => (p[0] === "finalized" ? block(FINAL) : p[0] === "latest" ? { ...block(HEAD), ...(base === undefined ? {} : { baseFeePerGas: base }) } : Number(p[0]) <= HEAD ? block(Number(p[0])) : null) });

  it("is refused before the tracker or reth see it, with the reason", async () => {
    const { call, seen, tracked } = await boot(withBase("0x3b9aca00")); // base fee 1 gwei
    const answer = await call("eth_sendRawTransaction", await signed({ maxFeePerGas: 10n ** 9n - 1n }));
    expect(answer.error).toMatchObject({ code: -32000, message: expect.stringContaining("max fee per gas is below the current base fee") });
    expect(seen.eth_sendRawTransaction).toBeUndefined();
    expect(tracked).toEqual([]);
  });

  it("is refused for a legacy transaction by its gas price", async () => {
    const { call, seen } = await boot(withBase("0x3b9aca00"));
    const legacy = await ACCOUNT.signTransaction({ type: "legacy", chainId: CHAIN, nonce: 3, to: "0x" + "ab".repeat(20), value: 1n, gas: 21000n, gasPrice: 5n } as never);
    expect((await call("eth_sendRawTransaction", legacy)).error?.message).toMatch(/below the current base fee/);
    expect(seen.eth_sendRawTransaction).toBeUndefined();
  });

  it("goes through when it pays exactly the base fee or more", async () => {
    const { call, tracked } = await boot(withBase("0x3b9aca00"));
    const raw = await signed({ maxFeePerGas: 10n ** 9n });
    expect((await call("eth_sendRawTransaction", raw)).result).toBe(keccak256(raw));
    expect(tracked).toHaveLength(1);
  });

  it("goes through when reth gives no base fee, and when it cannot be read: reth's own answer decides", async () => {
    const none = await boot(withBase(undefined));
    expect((await none.call("eth_sendRawTransaction", await signed({ maxFeePerGas: 1n }))).result).toBeDefined();
    await reth!.close();
    const broken = await boot({ eth_getBlockByNumber: (p: unknown[]) => { if (p[0] === "latest") throw "busy"; return p[0] === "finalized" ? block(FINAL) : null; } });
    expect((await broken.call("eth_sendRawTransaction", await signed({ maxFeePerGas: 1n }))).result).toBeDefined();
  });

  it("does not let dust-funded senders with a low fee fill the tracker, and an honest send still goes through", async () => {
    const tracker = createTracker({ reth: {} as never, index: {} as never, max: 5, maxPerSender: 2 });
    const { call, seen } = await boot({ ...withBase("0x3b9aca00"), eth_getTransactionCount: "0x0" }, { tracker });
    for (let i = 0; i < 50; i++) {
      const dust = privateKeyToAccount(generatePrivateKey());
      const raw = await dust.signTransaction({ type: "eip1559", chainId: CHAIN, nonce: 0, to: "0x" + "ab".repeat(20), value: 1n, gas: 21000n, maxFeePerGas: 7n, maxPriorityFeePerGas: 1n } as never);
      expect((await call("eth_sendRawTransaction", raw)).error?.message).toMatch(/below the current base fee/);
    }
    expect(tracker.size()).toBe(0);
    expect(seen.eth_sendRawTransaction).toBeUndefined();
    const honest = await signed({ nonce: 0 });
    expect((await call("eth_sendRawTransaction", honest)).result).toBe(keccak256(honest));
    expect(tracker.size()).toBe(1);
  });

  it("reads the base fee once for a burst, for as long as the finalized number is reused", async () => {
    const { call, seen, clock } = await boot(withBase("0x1"), { ttl: 500 });
    await call("eth_sendRawTransaction", await signed());
    await call("eth_sendRawTransaction", await signed());
    expect(seen.eth_getBlockByNumber!.filter((p) => p[0] === "latest")).toHaveLength(1);
    clock.now += 600;
    await call("eth_sendRawTransaction", await signed());
    expect(seen.eth_getBlockByNumber!.filter((p) => p[0] === "latest")).toHaveLength(2);
  });
});

describe("the tip floor (minTipWei)", () => {
  const FLOOR = 10n ** 13n, BASE = 7n;
  const withBase = (extra: Record<string, unknown> = {}) => ({ eth_getBlockByNumber: (p: unknown[]) => (p[0] === "finalized" ? block(FINAL) : p[0] === "latest" ? { ...block(HEAD), baseFeePerGas: "0x7" } : Number(p[0]) <= HEAD ? block(Number(p[0])) : null), ...extra });
  const legacy = (gasPrice: bigint) => ACCOUNT.signTransaction({ type: "legacy", chainId: CHAIN, nonce: 3, to: "0x" + "ab".repeat(20), value: 1n, gas: 21000n, gasPrice } as never);
  const on = () => boot(withBase(), { pub: { minTipWei: FLOOR } });

  it("refuses a send whose priority fee is under the floor, naming the floor, before reth or the tracker see it", async () => {
    const { call, seen, tracked } = await on();
    const answer = await call("eth_sendRawTransaction", await signed({ maxFeePerGas: 10n ** 15n, maxPriorityFeePerGas: FLOOR - 1n }));
    expect(answer.error).toMatchObject({ code: -32000, message: expect.stringContaining(`at least ${FLOOR} wei per gas`) });
    expect(answer.error?.message).toContain(`a tip of ${FLOOR - 1n} wei per gas`);
    expect(seen.eth_sendRawTransaction).toBeUndefined();
    expect(tracked).toEqual([]);
  });

  it("refuses a send whose priority fee is 0, which the encoding leaves out, however high its max fee is", async () => {
    const { call, seen, tracked } = await on();
    const answer = await call("eth_sendRawTransaction", await signed({ maxFeePerGas: 10n ** 15n, maxPriorityFeePerGas: 0n }));
    expect(answer.error).toMatchObject({ code: -32000, message: expect.stringContaining("a tip of 0 wei per gas") });
    expect(seen.eth_sendRawTransaction).toBeUndefined();
    expect(tracked).toEqual([]);
  });

  it("takes a send whose priority fee is exactly the floor, or more", async () => {
    const { call, tracked } = await on();
    for (const tip of [FLOOR, FLOOR + 1n]) {
      const raw = await signed({ maxFeePerGas: 10n ** 15n, maxPriorityFeePerGas: tip });
      expect((await call("eth_sendRawTransaction", raw)).result).toBe(keccak256(raw));
    }
    expect(tracked).toHaveLength(2);
  });

  it("counts the tip as the lesser of the priority fee and what the max fee leaves above the base fee", async () => {
    const { call } = await on();
    // a priority fee as high as the max fee, which leaves too little above the base fee
    expect((await call("eth_sendRawTransaction", await signed({ maxFeePerGas: BASE + FLOOR - 1n, maxPriorityFeePerGas: BASE + FLOOR - 1n }))).error?.message).toContain(`a tip of ${FLOOR - 1n} wei per gas`);
    const raw = await signed({ maxFeePerGas: BASE + FLOOR, maxPriorityFeePerGas: BASE + FLOOR });
    expect((await call("eth_sendRawTransaction", raw)).result).toBe(keccak256(raw));
  });

  it("counts a legacy transaction's gas price above the base fee as its tip", async () => {
    const { call, seen } = await on();
    expect((await call("eth_sendRawTransaction", await legacy(BASE + FLOOR - 1n))).error?.message).toMatch(/transaction underpriced/);
    expect(seen.eth_sendRawTransaction).toBeUndefined();
    const ok = await legacy(BASE + FLOOR);
    expect((await call("eth_sendRawTransaction", ok)).result).toBe(keccak256(ok));
  });

  it("refuses a send ahead of the next nonce too, so a held transaction cannot go round the floor", async () => {
    const { call } = await on();
    expect((await call("eth_sendRawTransaction", await signed({ nonce: 5, maxFeePerGas: 10n ** 15n, maxPriorityFeePerGas: 1n }))).error?.message).toMatch(/transaction underpriced/);
  });

  it("holds the floor when reth gives no base fee: the priority fee alone is counted", async () => {
    const { call } = await boot({}, { pub: { minTipWei: FLOOR } });
    expect((await call("eth_sendRawTransaction", await signed({ maxFeePerGas: 10n ** 15n, maxPriorityFeePerGas: 1n }))).error?.message).toMatch(/transaction underpriced/);
    const raw = await signed({ maxFeePerGas: 10n ** 15n, maxPriorityFeePerGas: FLOOR });
    expect((await call("eth_sendRawTransaction", raw)).result).toBe(keccak256(raw));
  });

  it("answers eth_gasPrice with twice the base fee plus the floor, and eth_maxPriorityFeePerGas with the floor", async () => {
    const { call } = await boot(withBase({ eth_maxPriorityFeePerGas: "0x3b9aca00" }), { pub: { minTipWei: FLOOR } });
    expect((await call("eth_gasPrice")).result).toBe("0x" + (2n * BASE + FLOOR).toString(16));
    expect((await call("eth_maxPriorityFeePerGas")).result).toBe("0x" + FLOOR.toString(16));
  });

  it("never lowers what reth suggests when that is already above the floor", async () => {
    const { call } = await boot(withBase({ eth_gasPrice: "0xffffffffffffffff", eth_maxPriorityFeePerGas: "0xffffffffffffffff" }), { pub: { minTipWei: FLOOR } });
    expect((await call("eth_gasPrice")).result).toBe("0xffffffffffffffff");
    expect((await call("eth_maxPriorityFeePerGas")).result).toBe("0xffffffffffffffff");
  });

  it("raises every reward of eth_feeHistory to the floor and leaves the rest, so a wallet's tip from the history is the floor", async () => {
    const history = { oldestBlock: "0x1", baseFeePerGas: ["0x7", "0x7", "0x7"], gasUsedRatio: [0.1, 0.2], reward: [["0x1", "0x2"], ["0x" + (FLOOR * 2n).toString(16), "0x0"]] };
    const { call } = await boot(withBase({ eth_feeHistory: history }), { pub: { minTipWei: FLOOR } });
    const floor = "0x" + FLOOR.toString(16);
    expect((await call("eth_feeHistory", "0x2", "latest", [25, 75])).result).toEqual({ ...history, reward: [[floor, floor], ["0x" + (FLOOR * 2n).toString(16), floor]] });
  });

  it("passes a fee history that has no rewards as it is", async () => {
    const history = { oldestBlock: "0x1", baseFeePerGas: ["0x7"], gasUsedRatio: [] };
    const { call } = await boot(withBase({ eth_feeHistory: history }), { pub: { minTipWei: FLOOR } });
    expect((await call("eth_feeHistory", "0x1", "latest")).result).toEqual(history);
  });

  it("is off by default and at 0: a send with no tip goes through and reth's answers are passed as they are", async () => {
    const history = { oldestBlock: "0x1", reward: [["0x1"]] };
    for (const pub of [undefined, { minTipWei: 0n }]) {
      const { call, tracked } = await boot(withBase({ eth_feeHistory: history, eth_maxPriorityFeePerGas: "0x5" }), pub && { pub });
      const raw = await signed({ maxFeePerGas: 10n ** 9n, maxPriorityFeePerGas: 0n });
      expect((await call("eth_sendRawTransaction", raw)).result).toBe(keccak256(raw));
      expect(tracked).toHaveLength(1);
      expect((await call("eth_gasPrice")).result).toBe("0x1");
      expect((await call("eth_maxPriorityFeePerGas")).result).toBe("0x5");
      expect((await call("eth_feeHistory", "0x1", "latest", [50])).result).toEqual(history);
      await reth!.close();
    }
  });
});

describe("a send ahead of the sender's next nonce", () => {
  it("holds it, as a node queues it: the answer is its hash, and neither the tracker nor reth sees it yet", async () => {
    const { call, seen, tracked } = await boot({ eth_getTransactionCount: "0x1" });
    const raw = await signed(); // nonce 3, the chain expects 1
    expect((await call("eth_sendRawTransaction", raw)).result).toBe(keccak256(raw));
    expect(seen.eth_sendRawTransaction).toBeUndefined();
    expect(tracked).toEqual([]);
    expect(seen.eth_getTransactionCount).toEqual([[ACCOUNT.address.toLowerCase(), "pending"]]); // the pool's count, not the finalized one
  });

  it("refuses one that is more nonces ahead than a transaction may wait for, and says what to do", async () => {
    const { call, seen } = await boot({ eth_getTransactionCount: "0x1" });
    const near = await signed({ nonce: 1 + MAX_NONCE_AHEAD }), far = await signed({ nonce: 2 + MAX_NONCE_AHEAD });
    expect((await call("eth_sendRawTransaction", near)).result).toBe(keccak256(near));
    expect((await call("eth_sendRawTransaction", far)).error).toMatchObject({ code: -32000, message: expect.stringMatching(/nonce too far ahead.*nonce 18.*expects 1.*at most 16 missing nonces.*send the missing transactions first/) });
    expect(seen.eth_sendRawTransaction).toBeUndefined();
  });

  it("takes the next nonce, and passes a nonce that is already used to reth, which says what is wrong", async () => {
    const next = await boot({ eth_getTransactionCount: "0x3" });
    expect((await next.call("eth_sendRawTransaction", await signed())).result).toBeDefined();
    await reth!.close();
    const used = await boot({ eth_getTransactionCount: "0x9", eth_sendRawTransaction: () => { throw "nonce too low"; } });
    expect((await used.call("eth_sendRawTransaction", await signed())).error?.message).toContain("nonce too low");
  });

  it("returns reth's error when it cannot tell the sender's count", async () => {
    const { call, seen } = await boot({ eth_getTransactionCount: () => { throw "pool busy"; } });
    expect((await call("eth_sendRawTransaction", await signed())).error?.message).toContain("pool busy");
    expect(seen.eth_sendRawTransaction).toBeUndefined();
  });

  it("does not let senders with gapped transactions from many addresses fill the tracker, reth or the held list, and an honest send still goes through", async () => {
    const tracker = createTracker({ reth: {} as never, index: {} as never, max: 3, maxPerSender: 2 });
    const { call, seen } = await boot({ eth_getTransactionCount: "0x3" }, { tracker, pub: { maxQueued: 10 } });
    let held = 0, refused = 0;
    for (let i = 0; i < 6; i++) {
      const griefer = privateKeyToAccount(generatePrivateKey());
      for (const nonce of [4, 5, 9]) {
        const raw = await griefer.signTransaction({ type: "eip1559", chainId: CHAIN, nonce, to: "0x" + "ab".repeat(20), value: 1n, gas: 21000n, maxFeePerGas: 10n ** 9n, maxPriorityFeePerGas: 1n } as never);
        const answer = await call("eth_sendRawTransaction", raw);
        if (answer.result) held++;
        else { refused++; expect(answer.error).toMatchObject({ code: -32005, message: expect.stringMatching(/holding as many transactions as it can for a missing nonce/) }); }
      }
    }
    expect([held, refused]).toEqual([10, 8]); // ten are held, the rest are told to come back
    expect(tracker.size()).toBe(0);
    expect(seen.eth_sendRawTransaction).toBeUndefined();
    const raw = await signed();
    expect((await call("eth_sendRawTransaction", raw)).result).toBe(keccak256(raw)); // an honest send still goes through
    expect(tracker.size()).toBe(1);
  });

  it("holds no more hex than its byte limit", async () => {
    const { call } = await boot({ eth_getTransactionCount: "0x1" }, { pub: { maxQueuedBytes: 500 } });
    const a = await signed({ nonce: 3 }), b = await signed({ nonce: 4 }), c = await signed({ nonce: 5 });
    expect(a.length).toBeGreaterThan(150);
    expect((await call("eth_sendRawTransaction", a)).result).toBeDefined();
    expect((await call("eth_sendRawTransaction", b)).result).toBeDefined();
    expect((await call("eth_sendRawTransaction", c)).error?.code).toBe(-32005);
  });

  it("says plainly that the list is full when it really is, with the limit", async () => {
    const tracker = createTracker({ reth: {} as never, index: {} as never, max: 1, maxPerSender: 2 });
    const { call } = await boot({ eth_getTransactionCount: "0x3" }, { tracker });
    expect((await call("eth_sendRawTransaction", await signed())).result).toBeDefined();
    const other = privateKeyToAccount(generatePrivateKey());
    const raw = await other.signTransaction({ type: "eip1559", chainId: CHAIN, nonce: 3, to: "0x" + "ab".repeat(20), value: 1n, gas: 21000n, maxFeePerGas: 10n ** 9n, maxPriorityFeePerGas: 1n } as never);
    expect((await call("eth_sendRawTransaction", raw)).error).toMatchObject({ code: -32005, message: expect.stringMatching(/following as many unconfirmed transactions as it can follow.*limit is 1 transactions/) });
  });
});

describe("sends from one sender that arrive together", () => {
  /** A reth whose pending count follows its pool, as the real one's does. */
  async function pooled(start = 3) {
    let pool = start;
    const setup = await boot({
      eth_getTransactionCount: () => hx(pool),
      eth_sendRawTransaction: (p: unknown[]) => { pool++; return keccak256(p[0] as Hex); },
    });
    return { ...setup, pool: () => pool };
  }
  const raws = (...nonces: number[]) => Promise.all(nonces.map((nonce) => signed({ nonce })));

  it("takes the next nonces of a JSON-RPC batch, in order", async () => {
    const { rpc, tracked, pool } = await pooled();
    const [a, b, c] = (await raws(3, 4, 5)) as [Hex, Hex, Hex];
    const body = JSON.stringify([a, b, c].map((raw, i) => ({ jsonrpc: "2.0", id: i + 1, method: "eth_sendRawTransaction", params: [raw] })));
    const answer = (await rpc(body, "1.2.3.4")).body as { result?: string; error?: unknown }[];
    expect(answer.map((r) => r.result)).toEqual([a, b, c].map((raw) => keccak256(raw)));
    expect(pool()).toBe(6);
    expect(tracked.length).toBe(3);
  });

  it("takes the next nonces of two overlapping requests", async () => {
    const { call, pool } = await pooled(5);
    const [a, b] = (await raws(5, 6)) as [Hex, Hex];
    const answers = await Promise.all([call("eth_sendRawTransaction", a), call("eth_sendRawTransaction", b)]);
    expect(answers.map((r) => r.result)).toEqual([keccak256(a), keccak256(b)]);
    expect(pool()).toBe(7);
  });

  it("still refuses a send that is too far ahead inside a batch, and goes on with the sends after it", async () => {
    const { rpc, pool } = await pooled();
    const [a, gap, ok] = (await raws(3, 30, 4)) as [Hex, Hex, Hex];
    const body = JSON.stringify([a, gap, ok].map((raw, i) => ({ jsonrpc: "2.0", id: i + 1, method: "eth_sendRawTransaction", params: [raw] })));
    const answer = (await rpc(body, "1.2.3.4")).body as { result?: string; error?: { message: string } }[];
    expect(answer[0]!.result).toBe(keccak256(a));
    expect(answer[1]!.error?.message).toMatch(/nonce too far ahead.*nonce 30.*expects 4/);
    expect(answer[2]!.result).toBe(keccak256(ok));
    expect(pool()).toBe(5);
  });

  it("does not make one sender wait for another's slow send", async () => {
    const other = privateKeyToAccount(generatePrivateKey());
    const slow = other.address.toLowerCase();
    let release: () => void = () => {};
    const gate = new Promise<void>((ok) => { release = ok; });
    const { call } = await boot({
      eth_getTransactionCount: (p: unknown[]) => (String(p[0]).toLowerCase() === slow ? "0x0" : "0x3"),
      eth_sendRawTransaction: async (p: unknown[]) => { const t = await import("viem").then((v) => v.parseTransaction(p[0] as Hex)); if (t.nonce === 0) await gate; return keccak256(p[0] as Hex); },
    });
    const slowRaw = await other.signTransaction({ type: "eip1559", chainId: CHAIN, nonce: 0, to: "0x" + "ab".repeat(20), value: 1n, gas: 21000n, maxFeePerGas: 10n ** 9n, maxPriorityFeePerGas: 1n } as never);
    const first = call("eth_sendRawTransaction", slowRaw);
    const raw = await signed();
    expect((await call("eth_sendRawTransaction", raw)).result).toBe(keccak256(raw));
    release();
    expect((await first).result).toBe(keccak256(slowRaw));
  });

  it("goes on with the next send after one that failed", async () => {
    let n = 0;
    const { rpc } = await boot({ eth_sendRawTransaction: (p: unknown[]) => { if (n++ === 0) throw "insufficient funds"; return keccak256(p[0] as Hex); } });
    const [a, b] = (await raws(3, 3)) as [Hex, Hex];
    const body = JSON.stringify([a, b].map((raw, i) => ({ jsonrpc: "2.0", id: i + 1, method: "eth_sendRawTransaction", params: [raw] })));
    const answer = (await rpc(body, "1.2.3.4")).body as { result?: string; error?: { message: string } }[];
    expect(answer[0]!.error?.message).toContain("insufficient funds");
    expect(answer[1]!.result).toBeDefined();
  });
});

describe("a send that goes wrong around reth", () => {
  it("refuses a send before reth sees it when the tracker cannot follow it, and tracks nothing", async () => {
    const { call, seen, tracked } = await boot({}, { admit: () => "This sender has 64 transactions waiting to be confirmed." });
    const answer = await call("eth_sendRawTransaction", await signed());
    expect(answer.error).toMatchObject({ code: -32005, message: expect.stringContaining("waiting to be confirmed") });
    expect(seen.eth_sendRawTransaction).toBeUndefined();
    expect(tracked).toEqual([]);
  });

  it("returns reth's hash even when the tracker throws", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const { call } = await boot({}, { trackThrows: true });
    const raw = await signed();
    expect((await call("eth_sendRawTransaction", raw)).result).toBe(keccak256(raw));
    expect(console.error).toHaveBeenCalledWith(expect.stringContaining("cannot follow"));
  });

  it("tracks a transaction that reth took although its answer did not come in time", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const { call, tracked } = await boot({ eth_sendRawTransaction: () => new Promise((ok) => setTimeout(ok, 400)) }, { timeoutMs: 100 });
    const raw = await signed();
    expect((await call("eth_sendRawTransaction", raw)).error?.code).toBe(-32603);
    expect(tracked).toEqual([[raw, keccak256(raw), ACCOUNT.address.toLowerCase(), 3, "rpc"]]);
  });

  it("tracks a transaction that reth says it knows already, and still returns reth's error", async () => {
    const { call, tracked } = await boot({ eth_sendRawTransaction: () => { throw "already known"; } });
    const raw = await signed();
    expect((await call("eth_sendRawTransaction", raw)).error).toMatchObject({ message: expect.stringContaining("already known") });
    expect(tracked).toHaveLength(1);
  });

  it("answers a JSON-RPC error, not a thrown one, when something unexpected breaks inside a call", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const { call } = await boot({}, { admit: () => { throw new Error("boom"); } });
    expect((await call("eth_sendRawTransaction", await signed())).error).toMatchObject({ code: -32603 });
  });
});

describe("reading the finalized number before the block", () => {
  it("asks for the finalized number before it reads a block, a transaction or a receipt", async () => {
    const order: string[] = [];
    const { call } = await boot({}, { order });
    for (const [m, a] of [["eth_getBlockByHash", hashOf(4)], ["eth_getTransactionByHash", TX_FINAL], ["eth_getTransactionReceipt", TX_FINAL]] as const) {
      order.length = 0;
      await call(m, a);
      expect(order[0]).toBe("eth_getBlockByNumber"); // the finalized number
      expect(order.indexOf(m)).toBeGreaterThan(0);
    }
  });

  it("does not show a block, transaction or receipt whose block is not the one at that height", async () => {
    // reth serves a block at height 4 whose hash is not the block it has at height 4 now.
    const stale = "0x" + "ee".repeat(32);
    const { call } = await boot({
      eth_getBlockByHash: (p: unknown[]) => (p[0] === stale ? { number: hx(4), hash: stale, transactions: [] } : null),
      eth_getTransactionByHash: () => ({ hash: TX_FINAL, blockNumber: hx(4), blockHash: stale }),
      eth_getTransactionReceipt: () => ({ transactionHash: TX_FINAL, blockNumber: hx(4), blockHash: stale }),
    });
    expect((await call("eth_getBlockByHash", stale)).result).toBeNull();
    expect((await call("eth_getTransactionByHash", TX_FINAL)).result).toBeNull();
    expect((await call("eth_getTransactionReceipt", TX_FINAL)).result).toBeNull();
    expect((await call("eth_getBalance", "0x" + "11".repeat(20), { blockHash: stale })).error?.message).toMatch(/not final/);
    expect((await call("eth_getLogs", { blockHash: stale })).result).toEqual([]);
  });

  it("reads a block hash given as a plain string in a state call, as reth allows", async () => {
    const { call, seen } = await boot();
    expect((await call("eth_getBalance", "0x" + "11".repeat(20), hashOf(4))).result).toBe("0x64");
    expect(seen.eth_getBalance![0]![1]).toBe(hashOf(4));
    expect((await call("eth_getBalance", "0x" + "11".repeat(20), hashOf(6))).error?.message).toMatch(/not final/); // above the finalized block
    expect((await call("eth_getBlockByNumber", hashOf(4), false)).error?.code).toBe(-32602); // a number is asked for here
  });
});

describe("the limits", () => {
  it("gives every address in one IPv6 /64 the same bucket, and a different /64 its own", () => {
    expect(clientKey("2001:db8:1:2:aaaa:bbbb:cccc:dddd")).toBe(clientKey("2001:0db8:0001:0002::1"));
    expect(clientKey("2001:db8:1:2::1")).not.toBe(clientKey("2001:db8:1:3::1"));
    expect(clientKey("::ffff:10.0.0.7")).toBe("10.0.0.7");
    expect(clientKey("10.0.0.7")).toBe("10.0.0.7");
    expect(clientKey("::1")).toBe("0:0:0:0::/64");
  });

  it("does not give a fresh bucket to each address of one /64", async () => {
    const { rpc } = await boot({}, { rate: 2 });
    const one = JSON.stringify({ jsonrpc: "2.0", id: 1, method: "eth_chainId" });
    expect((await rpc(one, "2001:db8:1:2::1")).status).toBe(200);
    expect((await rpc(one, "2001:db8:1:2::2")).status).toBe(200);
    expect((await rpc(one, "2001:db8:1:2::3")).status).toBe(429);
  });

  it("holds all clients together to a number of requests at one time, and tells the rest to come back", async () => {
    let release!: () => void;
    const held = new Promise<void>((ok) => { release = ok; });
    const { rpc } = await boot({ eth_chainId: () => held.then(() => hx(CHAIN)) }, { maxInFlight: 2 });
    const one = JSON.stringify({ jsonrpc: "2.0", id: 1, method: "eth_chainId" });
    const first = [rpc(one, "a"), rpc(one, "b")];
    await new Promise((ok) => setTimeout(ok, 50));
    const busy = await rpc(one, "c");
    expect(busy.status).toBe(503);
    expect(busy.headers?.["retry-after"]).toBe("1");
    release();
    expect((await Promise.all(first)).map((a) => a.status)).toEqual([200, 200]);
    expect((await rpc(one, "c")).status).toBe(200); // room again
  });

  it("refuses a batch of more than 20 calls, and takes one of exactly 20", async () => {
    const { rpc } = await boot();
    const calls = (n: number) => JSON.stringify(Array.from({ length: n }, (_, i) => ({ jsonrpc: "2.0", id: i, method: "eth_chainId" })));
    expect(((await rpc(calls(MAX_BATCH + 1), "ip")).body as { error: { code: number } }).error.code).toBe(-32600);
    expect((await rpc(calls(MAX_BATCH), "ip")).body).toHaveLength(MAX_BATCH);
    expect(((await rpc("[]", "ip")).body as { error: { code: number } }).error.code).toBe(-32600);
  });

  it("limits each client address with a token bucket: a burst, then a steady rate, counting each call of a batch", async () => {
    const { rpc, clock } = await boot({}, { rate: 60 });
    const one = JSON.stringify({ jsonrpc: "2.0", id: 1, method: "eth_chainId" });
    for (let i = 0; i < 60; i++) expect((await rpc(one, "a")).status).toBe(200);
    const refused = await rpc(one, "a");
    expect(refused.status).toBe(429);
    expect(refused.headers?.["retry-after"]).toBe("1");
    expect((refused.body as { error: { code: number } }).error.code).toBe(-32005);
    expect((await rpc(one, "b")).status).toBe(200); // another client has its own bucket
    clock.now += 2000; // 60 a minute is one a second
    expect((await rpc(one, "a")).status).toBe(200);
    expect((await rpc(one, "a")).status).toBe(200);
    expect((await rpc(one, "a")).status).toBe(429);
    clock.now += 60000;
    const batch = JSON.stringify(Array.from({ length: 20 }, () => ({ jsonrpc: "2.0", id: 1, method: "eth_chainId" })));
    for (let i = 0; i < 3; i++) expect((await rpc(batch, "a")).status).toBe(200);
    expect((await rpc(batch, "a")).status).toBe(429);
  });

  it("keeps the bucket of the client in hand when the table is swept, so a new client is not let through for free", async () => {
    const { rpc } = await boot({}, { rate: 2 });
    for (let i = 0; i < 10000; i++) await rpc("x", `10.${i >> 16}.${(i >> 8) & 255}.${i & 255}`); // fills the table
    expect((await rpc("x", "9.9.9.9")).status).toBe(200);
    expect((await rpc("x", "9.9.9.9")).status).toBe(200);
    expect((await rpc("x", "9.9.9.9")).status).toBe(429);
  });

  it("charges a body that is not JSON too", async () => {
    const { rpc } = await boot({}, { rate: 2 });
    expect((await rpc("x", "a")).status).toBe(200);
    expect((await rpc("x", "a")).status).toBe(200);
    expect((await rpc("x", "a")).status).toBe(429);
  });
});

describe("the send limit", () => {
  const send = (rpc: (b: string, ip: string) => Promise<{ status: number; body: unknown }>, raw: string, ip: string) =>
    rpc(JSON.stringify({ jsonrpc: "2.0", id: 1, method: "eth_sendRawTransaction", params: [raw] }), ip);
  const errOf = (a: { body: unknown }) => (a.body as { error?: { code: number; message: string } }).error;

  it("takes a burst of sends from one client, then refuses with -32005 'Rate limited' and refills by the hour", async () => {
    const { rpc, seen, clock } = await boot({}, { sends: { sendsPerHour: 6, sendBurst: 2 } });
    const raw = await signed();
    expect(errOf(await send(rpc, raw, "9.9.9.9"))).toBeUndefined();
    expect(errOf(await send(rpc, raw, "9.9.9.9"))).toBeUndefined();
    const refused = errOf(await send(rpc, raw, "9.9.9.9"));
    expect(refused?.code).toBe(-32005);
    expect(refused?.message).toMatch(/^Rate limited:/);
    expect(seen.eth_sendRawTransaction).toHaveLength(2); // the third never reached reth
    clock.now += 10 * 60_000; // ten minutes at 6 an hour: one token back
    expect(errOf(await send(rpc, raw, "9.9.9.9"))).toBeUndefined();
    expect(errOf(await send(rpc, raw, "9.9.9.9"))?.code).toBe(-32005);
  });

  it("counts a send that is malformed too, and every send of a batch", async () => {
    const { rpc } = await boot({}, { sends: { sendsPerHour: 1, sendBurst: 3 } });
    expect(errOf(await send(rpc, "0x1234", "9.9.9.9"))?.code).toBe(-32602);
    const batch = JSON.stringify([1, 2].map((id) => ({ jsonrpc: "2.0", id, method: "eth_sendRawTransaction", params: ["0x1234"] })));
    const answer = (await rpc(batch, "9.9.9.9")).body as { error?: { code: number } }[];
    expect(answer.map((a) => a.error?.code)).toEqual([-32602, -32602]);
    expect(errOf(await send(rpc, "0x1234", "9.9.9.9"))?.code).toBe(-32005);
  });

  it("gives each client its own bucket, one /64 one bucket, and leaves reads alone", async () => {
    const { rpc } = await boot({}, { sends: { sendsPerHour: 1, sendBurst: 1 } });
    const raw = await signed();
    expect(errOf(await send(rpc, raw, "2001:db8:1:2::1"))).toBeUndefined();
    expect(errOf(await send(rpc, raw, "2001:db8:1:2::2"))?.code).toBe(-32005); // the same /64
    expect(errOf(await send(rpc, raw, "2001:db8:1:3::1"))).toBeUndefined(); // another /64
    const read = JSON.stringify({ jsonrpc: "2.0", id: 1, method: "eth_chainId" });
    for (let i = 0; i < 50; i++) {
      const a = await rpc(read, "2001:db8:1:2::1");
      expect(a.status).toBe(200);
      expect(errOf(a)).toBeUndefined();
      expect((a.body as { result?: string }).result).toBe(hx(CHAIN));
    }
  });
});

describe("the HTTP door", () => {
  async function listen(handler: PublicRpc | null, ipHeader: string | null = null) {
    const api = async () => ({ status: 404, body: {} });
    server = createHttpServer(api, "/nonexistent", handler ? { handler, ipHeader } : undefined);
    await new Promise<void>((ok) => server!.listen(0, "127.0.0.1", ok));
    return `http://127.0.0.1:${(server.address() as AddressInfo).port}/rpc`;
  }
  const post = (url: string, body: string, headers: Record<string, string> = {}) => fetch(url, { method: "POST", body, headers: { "content-type": "application/json", ...headers } });

  it("is not there when the public RPC is off", async () => {
    const url = await listen(null);
    expect((await post(url, "{}")).status).toBe(404);
  });

  it("answers POST with JSON, lets a browser page call it, and refuses other methods", async () => {
    const seen: string[] = [];
    const url = await listen(async (body, ip) => { seen.push(ip); return { status: 200, body: { echo: body } }; });
    const res = await post(url, '{"a":1}');
    expect(res.status).toBe(200);
    expect(res.headers.get("access-control-allow-origin")).toBe("*");
    expect(await res.json()).toEqual({ echo: '{"a":1}' });
    expect(seen).toEqual(["127.0.0.1"]);
    const preflight = await fetch(url, { method: "OPTIONS" });
    expect(preflight.status).toBe(204);
    expect(preflight.headers.get("access-control-allow-headers")).toContain("content-type");
    const get = await fetch(url);
    expect(get.status).toBe(405);
    expect(get.headers.get("allow")).toContain("POST");
  });

  it("takes a body of 256 KiB and refuses one a byte bigger with 413, without calling the handler", async () => {
    let calls = 0;
    const url = await listen(async () => { calls++; return { status: 200, body: {} }; });
    expect((await post(url, "x".repeat(256 * 1024))).status).toBe(200);
    const big = await post(url, "x".repeat(256 * 1024 + 1));
    expect(big.status).toBe(413);
    expect(calls).toBe(1);
  });

  it("uses the socket's address, or the last address in the trusted header when one is set", async () => {
    const seen: string[] = [];
    const handler: PublicRpc = async (_b, ip) => { seen.push(ip); return { status: 200, body: {} }; };
    let url = await listen(handler);
    await post(url, "{}", { "x-real-ip": "9.9.9.9" });
    await new Promise<void>((ok) => server!.close(() => ok()));
    url = await listen(handler, "x-forwarded-for");
    await post(url, "{}", { "x-forwarded-for": "6.6.6.6, 9.9.9.9" });
    await post(url, "{}");
    expect(seen).toEqual(["127.0.0.1", "9.9.9.9", "127.0.0.1"]);
  });

  it("passes the handler's status and headers on, for a refused client", async () => {
    const url = await listen(async () => ({ status: 429, headers: { "retry-after": "7" }, body: { error: "slow down" } }));
    const res = await post(url, "{}");
    expect(res.status).toBe(429);
    expect(res.headers.get("retry-after")).toBe("7");
  });

  it("answers a handler that throws with a JSON-RPC error and the CORS headers, so a browser page can read it", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const url = await listen(async () => { throw new Error("boom"); });
    const res = await post(url, "{}", { origin: "https://dapp.example" });
    expect(res.headers.get("access-control-allow-origin")).toBe("*");
    const body = (await res.json()) as { jsonrpc: string; error: { code: number; message: string } };
    expect(body).toMatchObject({ jsonrpc: "2.0", error: { code: -32603 } });
    expect(body.error.message).not.toContain("boom");
  });
});

describe("sends from one sender that arrive out of order", () => {
  /** A reth whose pending count follows its pool, and which says in what order it was sent the transactions. */
  async function pooled(start = 3, opts: Parameters<typeof boot>[1] = {}) {
    let pool = start;
    const order: number[] = [], fail = new Set<number>();
    const setup = await boot({
      eth_getTransactionCount: () => hx(pool),
      eth_sendRawTransaction: async (p: unknown[]) => {
        const t = await import("viem").then((v) => v.parseTransaction(p[0] as Hex));
        if (fail.delete(t.nonce ?? -1)) throw "insufficient funds"; // refused once
        order.push(t.nonce ?? -1);
        pool = Math.max(pool, (t.nonce ?? 0) + 1);
        return keccak256(p[0] as Hex);
      },
    }, opts);
    return { ...setup, pool: () => pool, setPool: (n: number) => { pool = n; }, order, fail };
  }
  const raws = (...nonces: number[]) => Promise.all(nonces.map((nonce) => signed({ nonce })));

  it("sends a held transaction on, in nonce order, when the one before it arrives", async () => {
    const { call, order, tracked } = await pooled();
    const [later, first] = (await raws(4, 3)) as [Hex, Hex];
    expect((await call("eth_sendRawTransaction", later)).result).toBe(keccak256(later));
    expect(order).toEqual([]);
    expect((await call("eth_sendRawTransaction", first)).result).toBe(keccak256(first));
    expect(order).toEqual([3, 4]);
    expect(tracked.map((t) => t[3])).toEqual([3, 4]); // the tracker follows each once reth has it
  });

  it("takes a batch that arrives in reverse, as a forge script's parallel sends can, and sends it in order", async () => {
    const { rpc, order, pool, tracked } = await pooled();
    const list = (await raws(8, 7, 6, 5, 4, 3)) as Hex[];
    const body = JSON.stringify(list.map((raw, i) => ({ jsonrpc: "2.0", id: i + 1, method: "eth_sendRawTransaction", params: [raw] })));
    const answer = (await rpc(body, "1.2.3.4")).body as { result?: string; error?: unknown }[];
    expect(answer.map((r) => r.result)).toEqual(list.map((raw) => keccak256(raw)));
    expect(order).toEqual([3, 4, 5, 6, 7, 8]);
    expect(pool()).toBe(9);
    expect(tracked).toHaveLength(6);
  });

  it("takes two overlapping requests that arrive reversed", async () => {
    const { call, order } = await pooled(5);
    const [a, b] = (await raws(5, 6)) as [Hex, Hex];
    const answers = await Promise.all([call("eth_sendRawTransaction", b), call("eth_sendRawTransaction", a)]);
    expect(answers.map((r) => r.result)).toEqual([keccak256(b), keccak256(a)]);
    expect(order).toEqual([5, 6]);
  });

  it("keeps what comes after a missing nonce held until that nonce comes", async () => {
    const { call, order } = await pooled();
    const [n3, n5, n6] = (await raws(3, 5, 6)) as [Hex, Hex, Hex];
    await call("eth_sendRawTransaction", n5);
    await call("eth_sendRawTransaction", n6);
    await call("eth_sendRawTransaction", n3);
    expect(order).toEqual([3]); // 4 is still missing
    await call("eth_sendRawTransaction", (await signed({ nonce: 4 })) as Hex);
    expect(order).toEqual([3, 4, 5, 6]);
  });

  it("lets a new transaction with the same nonce take the place of a held one", async () => {
    const { call, order } = await pooled();
    const a = await signed({ nonce: 4 }), b = await signed({ nonce: 4, value: 2n }), first = await signed({ nonce: 3 });
    await call("eth_sendRawTransaction", a);
    expect((await call("eth_sendRawTransaction", a)).result).toBe(keccak256(a)); // sent twice: held once
    expect((await call("eth_sendRawTransaction", b)).result).toBe(keccak256(b));
    await call("eth_sendRawTransaction", first);
    expect(order).toEqual([3, 4]);
  });

  it("forgets a held transaction that has waited too long", async () => {
    const { call, order, clock } = await pooled(3, { pub: { queueTtlMs: 60_000 } });
    const later = await signed({ nonce: 4 }), first = await signed({ nonce: 3 });
    await call("eth_sendRawTransaction", later);
    clock.now += 61_000;
    await call("eth_sendRawTransaction", first);
    expect(order).toEqual([3]);
  });

  it("does not send a held transaction whose nonce was used some other way", async () => {
    const { call, order, setPool } = await pooled();
    const later = await signed({ nonce: 4 });
    await call("eth_sendRawTransaction", later);
    // another route took nonces 3 and 4: the next send is nonce 5, and the held 4 is dropped, not sent
    setPool(5);
    await call("eth_sendRawTransaction", (await signed({ nonce: 5 })) as Hex);
    expect(order).toEqual([5]);
  });

  it("sends a held transaction on by itself when the nonce before it was taken through another instance", async () => {
    const { call, order, pool, setPool } = await pooled();
    const later = await signed({ nonce: 4 });
    await call("eth_sendRawTransaction", later);
    expect(order).toEqual([]);
    setPool(4); // nonce 3 is in the pool now, sent through another instance
    await new Promise((ok) => setTimeout(ok, 1300)); // the held list is looked at every second
    expect(order).toEqual([4]);
    expect(pool()).toBe(5);
  });

  it("drops a held transaction that reth then refuses, and goes on with the sender's others in the next send", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const { call, order, fail } = await pooled(3, {});
    fail.add(4);
    const n4 = await signed({ nonce: 4 });
    await call("eth_sendRawTransaction", n4);
    await call("eth_sendRawTransaction", (await signed({ nonce: 3 })) as Hex);
    expect(order).toEqual([3]); // 4 was refused and dropped
  });
});

describe("the leg check before a send", () => {
  const WHY = "its deposit leg has no Canton side: no deposit request of this chain for this id and recipient";

  it("refuses a call whose leg has no Canton side, with the reason, before it takes a nonce or reaches reth or the tracker", async () => {
    const asked: unknown[] = [];
    const { call, seen, tracked } = await boot({}, { pub: { legCheck: async (c) => { asked.push(c); return WHY; } } });
    const answer = await call("eth_sendRawTransaction", await signed({ data: "0xabcd", value: 5n, gas: 90000n }));
    expect(answer.error).toMatchObject({ code: -32000, message: expect.stringContaining("no block would take it") });
    expect(answer.error!.message).toContain(WHY);
    expect(seen.eth_sendRawTransaction).toBeUndefined();
    expect(seen.eth_getTransactionCount).toHaveLength(1); // the check runs once the sender's next nonce is known, and nothing is sent
    expect(tracked).toEqual([]);
    expect(asked).toEqual([{ from: ACCOUNT.address.toLowerCase(), to: "0x" + "ab".repeat(20), data: "0xabcd", value: "0x5", gas: "0x15f90" }]);
  });

  it("lets the send go on when the check has no objection or no answer", async () => {
    const { call, seen } = await boot({}, { pub: { legCheck: async () => null } });
    const raw = await signed();
    expect((await call("eth_sendRawTransaction", raw)).result).toBe(keccak256(raw));
    expect(seen.eth_sendRawTransaction).toHaveLength(1);
  });

  it("does not ask about a contract creation, which records no leg, and asks for no other method", async () => {
    const asked: unknown[] = [];
    const { call } = await boot({}, { pub: { legCheck: async (c) => { asked.push(c); return null; } } });
    const creation = await ACCOUNT.signTransaction({ type: "eip1559", chainId: CHAIN, nonce: 3, value: 0n, data: "0x6000", gas: 90000n, maxFeePerGas: 10n ** 9n, maxPriorityFeePerGas: 1n } as never);
    expect((await call("eth_sendRawTransaction", creation)).result).toBeDefined();
    await call("eth_call", { to: "0x" + "11".repeat(20) }, "latest");
    await call("eth_estimateGas", { to: "0x" + "11".repeat(20) });
    expect(asked).toEqual([]);
  });

  it("checks a send that has to wait for a nonce too", async () => {
    const asked: unknown[] = [];
    const { call } = await boot({ eth_getTransactionCount: "0x1" }, { pub: { legCheck: async (c) => { asked.push(c); return WHY; } } });
    expect((await call("eth_sendRawTransaction", await signed())).error?.message).toContain(WHY);
    expect(asked).toHaveLength(1);
  });

  it("does not check a transaction whose nonce is used already: reth answers it (already known, nonce too low), not the check", async () => {
    const asked: unknown[] = [];
    const { call } = await boot({ eth_getTransactionCount: "0x9", eth_sendRawTransaction: () => { throw "nonce too low"; } }, { pub: { legCheck: async (c) => { asked.push(c); return WHY; } } });
    expect((await call("eth_sendRawTransaction", await signed())).error?.message).toContain("nonce too low");
    expect(asked).toEqual([]);
  });

  it("runs one sender's checks one after another, in the sender's lane", async () => {
    let running = 0, most = 0;
    const { rpc } = await boot({ eth_getTransactionCount: "0x3" }, { pub: { legCheck: async () => { running++; most = Math.max(most, running); await new Promise((ok) => setTimeout(ok, 30)); running--; return null; } } });
    const batch = await Promise.all([3, 3, 3].map((nonce) => signed({ nonce, value: BigInt(nonce + Math.floor(Math.random() * 1000)) })));
    await rpc(JSON.stringify(batch.map((raw, i) => ({ jsonrpc: "2.0", id: i, method: "eth_sendRawTransaction", params: [raw] }))), "1.2.3.4");
    expect(most).toBe(1);
  });
});

describe("a send that is held needs an account that can pay for it", () => {
  const balance = (wei: string) => ({ eth_getTransactionCount: "0x1", eth_getBalance: (p: unknown[]) => (p[1] === "pending" ? wei : "0x64") });
  const send = (rpc: PublicRpc, ip: string, raw: Hex) => rpc(JSON.stringify({ jsonrpc: "2.0", id: 1, method: "eth_sendRawTransaction", params: [raw] }), ip).then((a) => a.body as { result?: unknown; error?: { code: number; message: string } });

  it("refuses an account with no balance, as reth does, and holds nothing for it", async () => {
    const { rpc, seen, tracked } = await boot(balance("0x0"), { pub: { maxQueuedPerClient: 1 } });
    const answer = await send(rpc, "9.9.9.9", await signed({ nonce: 5 }));
    expect(answer.error).toMatchObject({ code: -32000, message: expect.stringContaining("insufficient funds") });
    expect(seen.eth_getBalance).toEqual([[ACCOUNT.address.toLowerCase(), "pending"]]);
    expect(seen.eth_sendRawTransaction).toBeUndefined();
    expect(tracked).toEqual([]);
    // the client's allowance is untouched: a funded account's transaction is held at once
    const funded = await boot(balance("0xde0b6b3a7640000"), { pub: { maxQueuedPerClient: 1 } });
    expect((await send(funded.rpc, "9.9.9.9", await signed({ nonce: 5 }))).result).toBeDefined();
  });

  it("refuses an account whose balance does not cover the value and the gas at the fee cap, and holds one that does", async () => {
    const need = 1n + 21000n * 10n ** 9n;
    const poor = await boot(balance("0x" + (need - 1n).toString(16)));
    expect((await send(poor.rpc, "9.9.9.9", await signed({ nonce: 5 }))).error?.message).toMatch(/insufficient funds.*needs 21000000000001/);
    const exact = await boot(balance("0x" + need.toString(16)));
    expect((await send(exact.rpc, "9.9.9.9", await signed({ nonce: 5 }))).result).toBeDefined();
  });

  it("refuses a transaction that pays no fee from an empty account, and prices a legacy one by its gas price", async () => {
    const free = await boot(balance("0x0"));
    expect((await send(free.rpc, "9.9.9.9", await signed({ nonce: 5, value: 0n, maxFeePerGas: 0n, maxPriorityFeePerGas: 0n }))).error?.message).toMatch(/insufficient funds/);
    const legacy = await ACCOUNT.signTransaction({ type: "legacy", chainId: CHAIN, nonce: 5, to: "0x" + "ab".repeat(20), value: 0n, gas: 21000n, gasPrice: 5n } as never);
    const low = await boot(balance("0x" + (21000n * 5n - 1n).toString(16)));
    expect((await send(low.rpc, "9.9.9.9", legacy)).error?.message).toMatch(/insufficient funds.*needs 105000/);
    const ok = await boot(balance("0x" + (21000n * 5n).toString(16)));
    expect((await send(ok.rpc, "9.9.9.9", legacy)).result).toBeDefined();
  });

  it("does not ask about the balance for a send at the next nonce or a nonce too far ahead: reth, or the bound, answers those", async () => {
    const next = await boot({ ...balance("0x0"), eth_getTransactionCount: "0x3" });
    expect((await send(next.rpc, "9.9.9.9", await signed({ nonce: 3 }))).result).toBeDefined();
    const far = await boot(balance("0x0"));
    expect((await send(far.rpc, "9.9.9.9", await signed({ nonce: 100 }))).error?.message).toMatch(/too far ahead/);
    expect(next.seen.eth_getBalance).toBeUndefined();
    expect(far.seen.eth_getBalance).toBeUndefined();
  });

  it("holds at most the nonces ahead for one account, and only so many for one client, whatever the accounts' number", async () => {
    const { rpc } = await boot(balance("0xde0b6b3a7640000"), { pub: { maxNonceAhead: 3, maxQueuedPerClient: 4, maxQueued: 100 } });
    const mine = privateKeyToAccount(generatePrivateKey());
    const sign = (nonce: number) => mine.signTransaction({ type: "eip1559", chainId: CHAIN, nonce, to: "0x" + "ab".repeat(20), value: 1n, gas: 21000n, maxFeePerGas: 10n ** 9n, maxPriorityFeePerGas: 1n } as never);
    expect((await send(rpc, "9.9.9.9", await sign(2))).result).toBeDefined(); // 1 ahead
    expect((await send(rpc, "9.9.9.9", await sign(4))).result).toBeDefined(); // 3 ahead
    expect((await send(rpc, "9.9.9.9", await sign(5))).error?.message).toMatch(/too far ahead/);
    expect((await send(rpc, "9.9.9.9", await signed({ nonce: 2 }))).result).toBeDefined();
    expect((await send(rpc, "9.9.9.9", await signed({ nonce: 3 }))).result).toBeDefined();
    expect((await send(rpc, "9.9.9.9", await signed({ nonce: 4 }))).error?.code).toBe(-32005); // the client's fifth
  });
});

describe("a held transaction that cannot be sent on yet", () => {
  async function flaky(opts: Parameters<typeof boot>[1]) {
    let pool = 3, hang = false;
    const order: number[] = [];
    const setup = await boot({
      eth_getTransactionCount: () => hx(pool),
      eth_sendRawTransaction: async (p: unknown[]) => {
        const t = await import("viem").then((v) => v.parseTransaction(p[0] as Hex));
        if (hang && t.nonce === 4) { hang = false; await new Promise((ok) => setTimeout(ok, 400)); throw "late"; } // the answer comes after the explorer stopped waiting
        order.push(t.nonce ?? -1);
        pool = Math.max(pool, (t.nonce ?? 0) + 1);
        return keccak256(p[0] as Hex);
      },
    }, opts);
    return { ...setup, order, hangNext: () => { hang = true; } };
  }

  it("is kept when reth cannot be reached while it is sent on, and goes on the next look", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const { call, order, hangNext } = await flaky({ timeoutMs: 100 });
    await call("eth_sendRawTransaction", await signed({ nonce: 4 }));
    hangNext();
    await call("eth_sendRawTransaction", await signed({ nonce: 3 }));
    expect(order).toEqual([3]); // 4 was held, reth did not answer in time
    await new Promise((ok) => setTimeout(ok, 1300));
    expect(order).toEqual([3, 4]);
  }, 10000);

  it("is kept when the tracker is full while it is sent on, and goes on the next look", async () => {
    let admits = 0;
    const { call, order } = await flaky({ admit: () => (++admits === 2 ? "This RPC is following as many transactions as it can." : null) });
    await call("eth_sendRawTransaction", await signed({ nonce: 4 }));
    await call("eth_sendRawTransaction", await signed({ nonce: 3 }));
    expect(order).toEqual([3]);
    await new Promise((ok) => setTimeout(ok, 1300));
    expect(order).toEqual([3, 4]);
  }, 10000);
});

describe("what one client can hold back", () => {
  const send = (rpc: PublicRpc, ip: string, raw: Hex) => rpc(JSON.stringify({ jsonrpc: "2.0", id: 1, method: "eth_sendRawTransaction", params: [raw] }), ip).then((a) => a.body as { result?: unknown; error?: { code: number; message: string } });
  const gapped = async (nonce = 5) => privateKeyToAccount(generatePrivateKey()).signTransaction({ type: "eip1559", chainId: CHAIN, nonce, to: "0x" + "ab".repeat(20), value: 1n, gas: 21000n, maxFeePerGas: 10n ** 9n, maxPriorityFeePerGas: 1n } as never);

  it("holds only so many for one client, however many senders it signs with, and leaves room for the others", async () => {
    const { rpc } = await boot({ eth_getTransactionCount: "0x1" }, { pub: { maxQueuedPerClient: 3, maxQueued: 100 } });
    const answers = [];
    for (let i = 0; i < 6; i++) answers.push(await send(rpc, "9.9.9.9", await gapped()));
    expect(answers.filter((a) => a.result).length).toBe(3);
    for (const a of answers.filter((x) => x.error)) expect(a.error).toMatchObject({ code: -32005, message: expect.stringMatching(/already have 3 transactions held back/) });
    // another client is not shut out by it, and nor is the same client's own replacement of a held transaction
    expect((await send(rpc, "8.8.8.8", await gapped())).result).toBeDefined();
    const mine = privateKeyToAccount(generatePrivateKey());
    const sign = (nonce: number, value: bigint) => mine.signTransaction({ type: "eip1559", chainId: CHAIN, nonce, to: "0x" + "ab".repeat(20), value, gas: 21000n, maxFeePerGas: 10n ** 9n, maxPriorityFeePerGas: 1n } as never);
    expect((await send(rpc, "7.7.7.7", await sign(5, 1n))).result).toBeDefined();
    expect((await send(rpc, "7.7.7.7", await sign(5, 2n))).result).toBeDefined(); // the same nonce: a replacement
  });

  it("counts a client's held transactions down again when they expire", async () => {
    const { rpc, clock } = await boot({ eth_getTransactionCount: "0x1" }, { pub: { maxQueuedPerClient: 2, maxQueued: 100, queueTtlMs: 60_000 } });
    expect((await send(rpc, "9.9.9.9", await gapped())).result).toBeDefined();
    expect((await send(rpc, "9.9.9.9", await gapped())).result).toBeDefined();
    expect((await send(rpc, "9.9.9.9", await gapped())).error?.code).toBe(-32005);
    clock.now += 61_000;
    expect((await send(rpc, "9.9.9.9", await gapped())).result).toBeDefined();
  });

  it("asks reth about only so many held senders a second, in turn, so that reth is not kept busy by them", async () => {
    const asked: string[] = [];
    const { rpc } = await boot({ eth_getTransactionCount: (p: unknown[]) => { asked.push(p[0] as string); return "0x1"; } }, { pub: { sweepSendersPerTick: 4, maxQueuedPerClient: 100, maxQueued: 100 } });
    for (let i = 0; i < 12; i++) expect((await send(rpc, `10.0.0.${i}`, await gapped())).result).toBeDefined();
    expect(asked).toHaveLength(12); // one read for each send
    await new Promise((ok) => setTimeout(ok, 2400)); // two sweeps
    expect(asked.length - 12).toBe(8); // not 24: four senders for each sweep
    await new Promise((ok) => setTimeout(ok, 1000)); // a third
    expect(asked.length - 12).toBe(12);
    expect(new Set(asked.slice(12)).size).toBe(12); // every sender was asked about, in turn
  }, 15000);
});

describe("a type 0x06 (frame) transaction sent through the public RPC", () => {
  const vectors = JSON.parse(readFileSync(new URL("../test/fixtures/frames/frames.json", import.meta.url), "utf8")) as {
    hash: { name: string; tx: Hex; txHash: Hex }[]; fees: { name: string; tx: Hex }[]; static: { name: string; tx: Hex }[]; decode: { name: string; tx: Hex }[];
  };
  const pick = (list: { name: string; tx: Hex }[], name: string): Hex => list.find((v) => v.name === name)!.tx;
  /** A static vector with each of its frames changed by `edit`. */
  const reencoded = (name: string, edit: (f: ReturnType<typeof decodeFrameTx>["frames"][number]) => ReturnType<typeof decodeFrameTx>["frames"][number]): Hex => {
    const tx = decodeFrameTx(Buffer.from(pick(vectors.static, name).slice(2), "hex"));
    return ("0x" + Buffer.from(encodeFrameTx({ ...tx, frames: tx.frames.map(edit) })).toString("hex")) as Hex;
  };
  /** The core crate's good send: nonce 5, chain 770101, a max fee far above any base fee. */
  const SEND = vectors.hash.find((v) => v.name === "send-65")!;
  const SENDER = "0x" + "11".repeat(20);
  const withBase = (base: string) => ({ eth_getBlockByNumber: (p: unknown[]) => (p[0] === "finalized" ? block(FINAL) : p[0] === "latest" ? { ...block(HEAD), baseFeePerGas: base } : Number(p[0]) <= HEAD ? block(Number(p[0])) : null) });
  const NONCE5 = { eth_getTransactionCount: "0x5", eth_sendRawTransaction: (p: unknown[]) => frameTxHash(decodeFrameTx(Buffer.from((p[0] as string).slice(2), "hex"))) };

  it("is read by its own field, not by a signature: the sender, the EIP's hash for the tracker and the answer, and reth gets the bytes as they came", async () => {
    const { call, seen, tracked } = await boot({ ...withBase("0x7"), ...NONCE5 });
    const answer = await call("eth_sendRawTransaction", SEND.tx);
    expect(answer.result).toBe(SEND.txHash);
    expect(seen.eth_sendRawTransaction).toEqual([[SEND.tx]]);
    expect(tracked).toEqual([[SEND.tx, SEND.txHash, SENDER, 5, "rpc"]]);
  });

  it("refuses a transaction for another chain, with the same words as for any other type", async () => {
    const eipNoProofs = JSON.parse(readFileSync(new URL("../test/fixtures/frames/eip8141-transaction-hash-vectors.json", import.meta.url), "utf8"))[0].rawTransaction as string;
    const { call, seen } = await boot(NONCE5);
    expect((await call("eth_sendRawTransaction", eipNoProofs)).error).toMatchObject({ code: -32000, message: `This transaction is signed for chain 1. This chain is ${CHAIN}.` });
    expect(seen.eth_sendRawTransaction).toBeUndefined();
  });

  it("says a frame transaction it cannot read is not one this chain can read, and forwards nothing", async () => {
    const { call, seen } = await boot(NONCE5);
    for (const bad of [SEND.tx.slice(0, 40), SEND.tx + "00", "0x06c0", pick(vectors.decode, "c2-noncanonical-int-fee-zero-as-a-byte")]) {
      expect((await call("eth_sendRawTransaction", bad)).error).toMatchObject({ code: -32602, message: "That is not a signed transaction this chain can read." });
    }
    expect(seen.eth_sendRawTransaction).toBeUndefined();
  });

  it("refuses a transaction with nonce keys, which this chain does not take, and says why", async () => {
    const { call, seen } = await boot(NONCE5);
    const answer = await call("eth_sendRawTransaction", pick(vectors.static, "c6-nonce-keys-nonempty"));
    expect(answer.error).toMatchObject({ code: -32000, message: expect.stringContaining("nonce keys") });
    expect(seen.eth_sendRawTransaction).toBeUndefined();
  });

  describe("its max fee against the base fee", () => {
    it("is refused one wei below what the base fee needs for the gas it may use, before the tracker or reth see it", async () => {
      const { call, seen, tracked } = await boot({ ...withBase("0x7"), ...NONCE5 });
      const answer = await call("eth_sendRawTransaction", pick(vectors.fees, "c28-max-fee-one-wei-below"));
      expect(answer.error).toMatchObject({ code: -32000, message: expect.stringContaining("max fee is below") });
      expect(answer.error!.message).toContain("needs 1562799 wei"); // 223,257 gas at 7 wei: what the base fee needs
      expect(seen.eth_sendRawTransaction).toBeUndefined();
      expect(tracked).toEqual([]);
    });

    it("goes through at exactly what it needs, and when reth gives no base fee", async () => {
      const exact = await boot({ ...withBase("0x7"), ...NONCE5 });
      expect((await exact.call("eth_sendRawTransaction", pick(vectors.fees, "c28-max-fee-exact"))).result).toBeDefined();
      await reth!.close();
      const none = await boot({ ...NONCE5 });
      expect((await none.call("eth_sendRawTransaction", pick(vectors.fees, "c28-max-fee-one-wei-below"))).result).toBeDefined();
    });
  });

  describe("its tip against the floor", () => {
    // c28-tip-full pays 3 wei above the base fee for each unit of gas; c28-tip-capped asks for 3 but its max fee leaves room for none.
    it("is refused when what it pays above the base fee for each unit of gas is under the floor", async () => {
      const { call, seen } = await boot({ ...withBase("0x7"), ...NONCE5 }, { pub: { minTipWei: 4n } });
      const answer = await call("eth_sendRawTransaction", pick(vectors.fees, "c28-tip-full"));
      expect(answer.error).toMatchObject({ code: -32000, message: expect.stringContaining("transaction underpriced: this transaction pays a tip of 3 wei per gas") });
      const capped = await call("eth_sendRawTransaction", pick(vectors.fees, "c28-tip-capped"));
      expect(capped.error?.message).toContain("a tip of 0 wei per gas");
      expect(seen.eth_sendRawTransaction).toBeUndefined();
    });

    it("goes through at the floor", async () => {
      const { call } = await boot({ ...withBase("0x7"), ...NONCE5 }, { pub: { minTipWei: 3n } });
      expect((await call("eth_sendRawTransaction", pick(vectors.fees, "c28-tip-full"))).result).toBeDefined();
    });
  });

  describe("the leg check", () => {
    const WHY = "its deposit leg has no Canton side: no deposit request of this chain for this id and recipient";
    const ENTRY = "0x" + "00".repeat(19) + "aa", T3 = "0x" + "33".repeat(20);
    const call = (c: { from: string; to: string; value: string; gas: string; data: string }) => c;

    it("asks about a default frame from the entry point, with its own target or, when it has none, the sender, and refuses on a no", async () => {
      // c13-state-limit-1-in-default has a default frame to a set target (gas 1000), then a sender frame to the same target (gas 100000); its state limit is taken out, as the static rules need.
      const asked: unknown[] = [];
      const withTarget = await boot({ ...withBase("0x7"), ...NONCE5 }, { pub: { legCheck: async (c) => { asked.push(c); return c.from === SENDER ? WHY : null; } } });
      const answer = await withTarget.call("eth_sendRawTransaction", reencoded("c13-state-limit-1-in-default", (f) => ({ ...f, stateLimit: 0n })));
      expect(asked).toEqual([
        call({ from: ENTRY, to: T3, data: "0x", value: "0x0", gas: "0x3e8" }),
        call({ from: SENDER, to: T3, data: "0x01020304", value: "0x0", gas: "0x186a0" }),
      ]);
      expect(answer.error).toMatchObject({ code: -32000, message: expect.stringContaining(WHY) });
      expect(withTarget.seen.eth_sendRawTransaction).toBeUndefined();
      // c8-value-in-default has a default frame with no target: the call goes to the sender. Its 1 wei moves to the sender frame, the only kind a value is allowed in.
      const none: unknown[] = [];
      const noTarget = await boot({ ...withBase("0x7"), ...NONCE5 }, { pub: { legCheck: async (c) => { none.push(c); return null; } } });
      expect((await noTarget.call("eth_sendRawTransaction", reencoded("c8-value-in-default", (f) => ({ ...f, value: f.mode === 2 ? 1n : 0n })))).result).toBeDefined();
      expect(none[0]).toEqual(call({ from: ENTRY, to: SENDER, data: "0x", value: "0x0", gas: "0x3e8" }));
      expect(none[1]).toEqual(call({ from: SENDER, to: T3, data: "0x01020304", value: "0x1", gas: "0x186a0" }));
      expect(none).toHaveLength(2);
    });

    it("asks nothing about a verify frame or a proof frame, and lets a send with no objection go on", async () => {
      const asked: { from: string }[] = [];
      const { call, seen } = await boot({ ...withBase("0x7"), ...NONCE5 }, { pub: { legCheck: async (c) => { asked.push(c); return null; } } });
      expect((await call("eth_sendRawTransaction", SEND.tx)).result).toBe(SEND.txHash);
      const tx = decodeFrameTx(Buffer.from(SEND.tx.slice(2), "hex"));
      expect(asked).toHaveLength(tx.frames.filter((f) => f.mode === 0 || f.mode === 2).length);
      expect(seen.eth_sendRawTransaction).toHaveLength(1);
    });

    describe("one transaction's checks", () => {
      /** The core crate's good send with 64 default frames to one target, as `sender` names. */
      const many = (sender: string, nonce: bigint): Hex => {
        const tx = decodeFrameTx(Buffer.from(SEND.tx.slice(2), "hex"));
        const frame = { mode: 0, flags: 0, target: T3, execLimit: 1000n, stateLimit: 0n, value: 0n, data: new Uint8Array() };
        return ("0x" + Buffer.from(encodeFrameTx({ ...tx, sender, nonce, frames: Array.from({ length: 64 }, () => frame) })).toString("hex")) as Hex;
      };

      it("stop at one deadline: a transaction of 64 frames with a slow check does not hold its sender's lane for 64 checks, and goes on unchecked", async () => {
        let asked = 0;
        const slow: LegCheck = async (c) => { if (c.from === ENTRY) { asked++; await new Promise((ok) => setTimeout(ok, 50)); } return null; };
        const { call, seen } = await boot({ ...withBase("0x7"), eth_getTransactionCount: "0x5" }, { pub: { legCheck: slow, legCheckDeadlineMs: 150 } });
        const forged = call("eth_sendRawTransaction", many(ACCOUNT.address.toLowerCase(), 5n));
        await vi.waitFor(() => expect(asked).toBeGreaterThan(0));
        const started = Date.now();
        const own = await call("eth_sendRawTransaction", await signed({ nonce: 5 }));
        const waited = Date.now() - started;
        expect(own.result).toBeDefined();
        expect(waited).toBeLessThan(1000); // 64 checks of 50 ms would hold it for 3 s
        expect((await forged).result).toBeDefined(); // past the deadline it goes on, unchecked
        expect(asked).toBeLessThan(10);
        expect(seen.eth_sendRawTransaction).toHaveLength(2);
      }, 15000);

      it("still refuses on a no that comes inside the deadline", async () => {
        const { call, seen } = await boot({ ...withBase("0x7"), eth_getTransactionCount: "0x5" }, { pub: { legCheck: async () => WHY, legCheckDeadlineMs: 150 } });
        expect((await call("eth_sendRawTransaction", many(SENDER, 5n))).error?.message).toContain(WHY);
        expect(seen.eth_sendRawTransaction).toBeUndefined();
      });
    });
  });

  describe("the sends that name one account", () => {
    const DEADLINE = 200;
    const V = ACCOUNT.address.toLowerCase();
    const OTHER_SENDER = (i: number) => "0x" + (0x90 + i).toString(16).padStart(2, "0").repeat(20);
    const sleep = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
    /** A frame transaction that names `sender` at `nonce`, with a call to a contract; `salt` makes the bytes (and so the hash) differ. */
    const named = (sender: string, nonce: bigint, salt: number): Hex => {
      const tx = decodeFrameTx(Buffer.from(SEND.tx.slice(2), "hex"));
      const frame = { mode: 0, flags: 0, target: "0x" + "33".repeat(20), execLimit: 1000n + BigInt(salt), stateLimit: 0n, value: 0n, data: new Uint8Array() };
      return ("0x" + Buffer.from(encodeFrameTx({ ...tx, sender, nonce, frames: [frame, { ...frame, mode: 2 }] })).toString("hex")) as Hex;
    };
    const SENDS = { eth_sendRawTransaction: (p: unknown[]) => ((p[0] as string).startsWith("0x06") ? frameTxHash(decodeFrameTx(Buffer.from((p[0] as string).slice(2), "hex"))) : keccak256(p[0] as Hex)) };
    type Answer = { result?: unknown; error?: { code: number; message: string }; took: number };
    const sender = (rpc: PublicRpc) => {
      let id = 0;
      return async (raw: string, ip: string): Promise<Answer> => {
        const at = Date.now();
        const a = await rpc(JSON.stringify({ jsonrpc: "2.0", id: ++id, method: "eth_sendRawTransaction", params: [raw] }), ip);
        return { ...(a.body as { result?: unknown; error?: { code: number; message: string } }), took: Date.now() - at };
      };
    };

    it("do not hold the account's own send behind twenty checks: one client's twenty sends at its next nonce get one check, the rest are refused at once, and its own send is answered within one deadline", async () => {
      let asked = 0;
      const slow: LegCheck = async () => { asked++; await sleep(DEADLINE * 2); return null; };
      const { rpc, seen } = await boot({ ...withBase("0x7"), eth_getTransactionCount: "0x5", ...SENDS }, { pub: { legCheck: slow, legCheckDeadlineMs: DEADLINE } });
      const send = sender(rpc);
      const forged = Array.from({ length: 20 }, (_, i) => send(named(V, 5n, i), "9.9.9.1"));
      await vi.waitFor(() => expect(asked).toBeGreaterThan(0));
      const started = Date.now();
      const own = await send(await signed({ nonce: 5 }), "9.9.9.2");
      expect(own.result).toBeDefined();
      expect(Date.now() - started).toBeLessThan(DEADLINE + 250); // twenty checks of one deadline each would hold it for 4 s
      const answers = await Promise.all(forged);
      const refused = answers.filter((a) => a.error?.code === -32005);
      expect(refused).toHaveLength(19);
      for (const a of refused) {
        expect(a.error!.message).toMatch(/try again/i);
        expect(a.took).toBeLessThan(DEADLINE); // refused at once, not after waiting in the lane
      }
      expect(answers.filter((a) => a.result !== undefined)).toHaveLength(1);
      expect(seen.eth_sendRawTransaction).toHaveLength(2); // the one that was checked and the account's own
    }, 15000);

    it("keep the sends of one client from holding up another's: three other clients each keep a frame send naming the account in flight, and the account's own frame send and signed send are each answered within one deadline", async () => {
      const slow: LegCheck = async () => { await sleep(DEADLINE * 2); return null; };
      const { rpc, seen } = await boot({ ...withBase("0x7"), eth_getTransactionCount: "0x5", ...SENDS }, { pub: { legCheck: slow, legCheckDeadlineMs: DEADLINE, legCheckConcurrency: 16 } });
      const send = sender(rpc);
      const others = [1, 2, 3].map((i) => send(named(V, 5n, i), "9.9.9." + i));
      await sleep(30);
      const ownFrame = send(named(V, 5n, 9), "9.9.9.7");
      const ownSigned = send(await signed({ nonce: 5 }), "9.9.9.8");
      const [frame, plain] = await Promise.all([ownFrame, ownSigned]);
      expect(frame.error).toBeUndefined();
      expect(frame.result).toBeDefined();
      expect(frame.took).toBeLessThan(DEADLINE + 250);
      expect(plain.error).toBeUndefined();
      expect(plain.result).toBeDefined();
      expect(plain.took).toBeLessThan(DEADLINE + 250);
      for (const a of await Promise.all(others)) expect(a.result).toBeDefined(); // no count across clients refuses a send
      expect(seen.eth_sendRawTransaction).toHaveLength(5);
    }, 15000);

    it("run one client's frame sends for one account one after another in the client's own lane for it, refuse a second at once, and keep another account's lane and another client's lane apart", async () => {
      const slow: LegCheck = async () => { await sleep(DEADLINE * 2); return null; };
      const { rpc } = await boot({ ...withBase("0x7"), eth_getTransactionCount: "0x5", ...SENDS }, { pub: { legCheck: slow, legCheckDeadlineMs: DEADLINE } });
      const send = sender(rpc);
      const first = send(named(V, 5n, 1), "9.9.9.1"), second = send(named(V, 5n, 2), "9.9.9.2");
      await sleep(30);
      const third = await send(named(V, 5n, 3), "9.9.9.1"); // the first client's second one for this account
      expect(third.error).toMatchObject({ code: -32005 });
      expect(third.took).toBeLessThan(DEADLINE);
      const elsewhere = send(named(OTHER_SENDER(1), 5n, 4), "9.9.9.1"); // the same client, another account
      expect((await first).result).toBeDefined();
      expect((await second).result).toBeDefined();
      expect((await elsewhere).result).toBeDefined();
      expect((await send(named(V, 5n, 5), "9.9.9.1")).result).toBeDefined(); // the lane is free again
    }, 15000);

    it("send on the account's held transactions when a frame send is forwarded", async () => {
      let count = 5;
      const { rpc, seen } = await boot({ ...withBase("0x7"), eth_getTransactionCount: () => "0x" + count.toString(16), eth_sendRawTransaction: (p: unknown[]) => { count++; return (p[0] as string).startsWith("0x06") ? frameTxHash(decodeFrameTx(Buffer.from((p[0] as string).slice(2), "hex"))) : keccak256(p[0] as Hex); } });
      const send = sender(rpc);
      const held = await signed({ nonce: 6 });
      expect((await send(held, "9.9.9.1")).result).toBe(keccak256(held)); // held for nonce 5
      const frame = named(V, 5n, 1);
      expect((await send(frame, "9.9.9.2")).result).toBeDefined();
      expect(seen.eth_sendRawTransaction).toEqual([[frame], [held]]);
    });

    it("run at most legCheckConcurrency checks at one time, from all accounts together, and the sends that find none free go on unchecked", async () => {
      let running = 0, most = 0, asked = 0;
      const slow: LegCheck = async () => { asked++; running++; most = Math.max(most, running); await sleep(DEADLINE); running--; return null; };
      const { rpc, seen } = await boot({ ...withBase("0x7"), eth_getTransactionCount: "0x5", ...SENDS }, { pub: { legCheck: slow, legCheckDeadlineMs: DEADLINE * 4, legCheckConcurrency: 2 } });
      const send = sender(rpc);
      const answers = await Promise.all(Array.from({ length: 6 }, (_, i) => send(named(OTHER_SENDER(i), 5n, i), "9.9.9." + (10 + i))));
      expect(answers.every((a) => a.result !== undefined)).toBe(true);
      expect(most).toBeLessThanOrEqual(2);
      expect(asked).toBeLessThan(6 * 2);
      expect(seen.eth_sendRawTransaction).toHaveLength(6);
    }, 15000);

    it("are refused for the rule they break before any check is asked, and nothing is forwarded", async () => {
      const asked: unknown[] = [];
      const { call, seen } = await boot({ ...withBase("0x7"), ...NONCE5 }, { pub: { legCheck: async (c) => { asked.push(c); return null; } } });
      for (const [name, rule] of [["c13-state-limit-1-in-default", "StateLimitNotZero"], ["c8-value-in-default", "ValueOnNonSender"], ["c5-frames-0", "FrameCount"], ["c9-proof-key-zero", "ProofKeyZero"]] as const) {
        const answer = await call("eth_sendRawTransaction", pick(vectors.static, name));
        expect(answer.error, name).toMatchObject({ code: -32000, message: expect.stringContaining(rule) });
      }
      expect(asked).toEqual([]);
      expect(seen.eth_sendRawTransaction).toBeUndefined();
    });
  });

  describe("the nonce", () => {
    const next = (n: number) => ({ eth_getTransactionCount: "0x" + n.toString(16) });

    it("is never held: one above the sender's next nonce is refused with the reason, and neither the tracker nor reth sees it", async () => {
      const { call, seen, tracked } = await boot({ ...withBase("0x7"), ...next(3) });
      const answer = await call("eth_sendRawTransaction", SEND.tx); // nonce 5, the chain expects 3
      expect(answer.error).toMatchObject({ code: -32000, message: expect.stringMatching(/nonce too high.*nonce 5.*expects 3 next.*next nonce/) });
      expect(seen.eth_sendRawTransaction).toBeUndefined();
      expect(seen.eth_getBalance).toBeUndefined(); // no funding check either: nothing is held
      expect(tracked).toEqual([]);
    });

    it("never displaces a held transaction of the account it names: a forged frame transaction with the sender and the nonce of a held signed one leaves it, and reth gets the signed one", async () => {
      let count = 3;
      const { call, seen } = await boot({ ...withBase("0x7"), eth_getTransactionCount: () => "0x" + count.toString(16) });
      const heldRaw = await signed({ nonce: 4 }), first = await signed({ nonce: 3 });
      expect((await call("eth_sendRawTransaction", heldRaw)).result).toBe(keccak256(heldRaw)); // held for nonce 3
      const tx = decodeFrameTx(Buffer.from(SEND.tx.slice(2), "hex"));
      const forged = ("0x" + Buffer.from(encodeFrameTx({ ...tx, sender: ACCOUNT.address.toLowerCase(), nonce: 4n })).toString("hex")) as Hex;
      expect((await call("eth_sendRawTransaction", forged)).error).toMatchObject({ code: -32000, message: expect.stringContaining("nonce too high") });
      expect(seen.eth_sendRawTransaction).toBeUndefined();
      expect((await call("eth_sendRawTransaction", first)).result).toBe(keccak256(first));
      expect(seen.eth_sendRawTransaction).toEqual([[first], [heldRaw]]); // the signed transaction was released, not the forged one
    });

    it("at the sender's next nonce goes to reth as it is, and one with a nonce already used is reth's to answer", async () => {
      const ok = await boot({ ...withBase("0x7"), ...NONCE5 });
      expect((await ok.call("eth_sendRawTransaction", SEND.tx)).result).toBe(SEND.txHash);
      await reth!.close();
      const used = await boot({ ...withBase("0x7"), eth_getTransactionCount: "0x9", eth_sendRawTransaction: () => { throw "nonce too low"; } });
      expect((await used.call("eth_sendRawTransaction", SEND.tx)).error?.message).toContain("nonce too low");
    });
  });
});
