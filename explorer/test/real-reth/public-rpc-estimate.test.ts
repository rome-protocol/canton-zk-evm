/**
 * The public RPC's estimate on a real reth (design: an estimate runs in the context of the block a transaction will be built in). Skipped unless
 * EXPLORER_TEST_EST_HTTP is set; test/real-reth/estimate.sh (the "estimate" job of .github/workflows/explorer.yml) starts reth, only through
 * network/reth/launch.sh with peer discovery off, and runs it. The contract (estimate-fixture.ts) does extra work only when `block.timestamp` has moved
 * since an earlier call used it. The test builds blocks by hand, as builder/builder.py does (testing_buildBlockV1, engine_newPayloadV4, engine_forkchoiceUpdatedV3):
 *
 *   1. A block holds a call, so the newest block has used its own time.
 *   2. The estimate reth gives for the newest block as it is ("latest", which is what the public RPC asked for before) leaves out the write. A call in the next
 *      block that has exactly that gas runs out of gas: status 0.
 *   3. A block holds a call again. The estimate through the public RPC (no block) includes the write, and a call in the next block that has exactly that gas succeeds: status 1.
 *
 * It also checks that reth takes the block overrides of an estimate at all, since the public RPC relies on that.
 */
import { createHmac } from "node:crypto";
import { readFileSync } from "node:fs";
import { keccak256, type Hex } from "viem";
import { privateKeyToAccount } from "viem/accounts";
import { describe, expect, it } from "vitest";
import { createPublicRpc } from "../../server/public-rpc.ts";
import { CONTRACT } from "./estimate-fixture.ts";

const HTTP = process.env.EXPLORER_TEST_EST_HTTP ?? "";
const ZERO32 = "0x" + "00".repeat(32), ZERO20 = "0x" + "00".repeat(20);
const hx = (n: number | bigint) => "0x" + n.toString(16);

type Json = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any

async function post(url: string, method: string, params: unknown[], jwtFile?: string): Promise<any> { // eslint-disable-line @typescript-eslint/no-explicit-any
  const headers: Record<string, string> = { "content-type": "application/json" };
  if (jwtFile) {
    const enc = (o: object | Buffer) => Buffer.from(o instanceof Buffer ? o : JSON.stringify(o)).toString("base64url");
    const signing = `${enc({ alg: "HS256", typ: "JWT" })}.${enc({ iat: Math.floor(Date.now() / 1000) })}`;
    headers.authorization = `Bearer ${signing}.${enc(createHmac("sha256", Buffer.from(readFileSync(jwtFile, "utf8").trim(), "hex")).update(signing).digest())}`;
  }
  const res = await fetch(url, { method: "POST", headers, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }) });
  const body = (await res.json()) as { result?: unknown; error?: unknown };
  if (body.error) throw new Error(`${method}: ${JSON.stringify(body.error)}`);
  return body.result;
}

/** One call on the WebSocket port, which serves the `testing` methods. */
function viaWs(url: string, method: string, params: unknown[]): Promise<any> { // eslint-disable-line @typescript-eslint/no-explicit-any
  return new Promise((ok, fail) => {
    const s = new WebSocket(url);
    s.onopen = () => s.send(JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }));
    s.onerror = () => fail(new Error(`${method}: the WebSocket failed`));
    s.onmessage = (m) => {
      s.close();
      const body = JSON.parse(String(m.data)) as { result?: unknown; error?: unknown };
      if (body.error) fail(new Error(`${method}: ${JSON.stringify(body.error)}`)); else ok(body.result);
    };
  });
}

describe.skipIf(!HTTP)("the public RPC's estimate, on a real reth", () => {
  const WS = process.env.EXPLORER_TEST_EST_WS ?? "", ENGINE = process.env.EXPLORER_TEST_EST_ENGINE ?? "", JWT = process.env.EXPLORER_TEST_EST_JWT ?? "";
  /** The caller, from the key estimate.sh made for this run; read when a test runs, so that a skipped run needs no file. */
  let held: ReturnType<typeof privateKeyToAccount> | undefined;
  const caller = () => (held ??= privateKeyToAccount(`0x${readFileSync(process.env.EXPLORER_TEST_EST_KEY ?? "", "utf8").trim()}` as Hex));
  let nonce = 0;

  const newest = (): Promise<Json> => post(HTTP, "eth_getBlockByNumber", ["latest", false]);

  /** A call to the contract with this gas limit, signed for the next nonce (used up whether or not the call fails). */
  async function call(gas: bigint): Promise<Hex> {
    const chainId = Number(BigInt(await post(HTTP, "eth_chainId", [])));
    return caller().signTransaction({ type: "eip1559", chainId, nonce: nonce++, to: CONTRACT, value: 0n, data: "0x", gas, maxFeePerGas: 10n ** 10n, maxPriorityFeePerGas: 10n ** 9n });
  }

  /** Builds a block on reth's newest, 12 s after it, that holds exactly these transactions, makes it the newest, and returns each one's receipt. */
  async function block(raws: Hex[]): Promise<Json[]> {
    const parent = await newest();
    const attributes = { timestamp: hx(BigInt(parent.timestamp) + 12n), prevRandao: ZERO32, suggestedFeeRecipient: ZERO20, withdrawals: [], parentBeaconBlockRoot: ZERO32 };
    const built = await viaWs(WS, "testing_buildBlockV1", [parent.hash, attributes, raws, null]);
    const accepted = await post(ENGINE, "engine_newPayloadV4", [built.executionPayload, [], ZERO32, built.executionRequests], JWT);
    expect(accepted.status).toBe("VALID");
    const head = built.executionPayload.blockHash;
    const moved = await post(ENGINE, "engine_forkchoiceUpdatedV3", [{ headBlockHash: head, safeBlockHash: head, finalizedBlockHash: head }, null], JWT);
    expect(moved.payloadStatus.status).toBe("VALID");
    return Promise.all(raws.map((raw) => post(HTTP, "eth_getTransactionReceipt", [keccak256(raw)])));
  }

  const rpc = () => createPublicRpc({ rethUrl: HTTP, timeoutMs: 30_000, chainId: 0, ratePerMinute: 1_000_000, tracker: { admit: () => null, track: () => {} }, finalizedTtlMs: 0 });
  const request = () => ({ from: caller().address, to: CONTRACT, data: "0x" });
  /** The estimate through the public RPC, with no block. */
  async function publicEstimate(): Promise<bigint> {
    const answer = (await rpc()(JSON.stringify({ jsonrpc: "2.0", id: 1, method: "eth_estimateGas", params: [request()] }), "127.0.0.1")).body as { result?: string; error?: unknown };
    expect(answer.error).toBeUndefined();
    return BigInt(answer.result as string);
  }
  /** The estimate the public RPC gave before: reth's own, at its newest block as it is. */
  const oldEstimate = async () => BigInt(await post(HTTP, "eth_estimateGas", [request(), "latest"]));

  it("takes block overrides on an estimate: the next block's time makes the call dearer", async () => {
    const [receipt] = await block([await call(100_000n)]);
    expect(receipt!.status).toBe("0x1");
    const head = await newest();
    const asIs = BigInt(await post(HTTP, "eth_estimateGas", [request(), head.hash, null, {}]));
    const next = BigInt(await post(HTTP, "eth_estimateGas", [request(), head.hash, null, { number: hx(BigInt(head.number) + 1n), time: hx(BigInt(head.timestamp) + 1n) }]));
    expect(next - asIs).toBeGreaterThan(15_000n); // a write to a fresh slot is 20,000 gas
  });

  it("gives an estimate that the next block runs: the old estimate runs out of gas in it, the public RPC's does not", async () => {
    // The newest block holds a call: the contract has used that block's time.
    await block([await call(100_000n)]);
    const before = await oldEstimate(), after = await publicEstimate();
    expect(after - before).toBeGreaterThan(15_000n);

    // The old estimate, sent with exactly that gas in the next block: out of gas.
    const [stale] = await block([await call(before)]);
    expect(stale!.status, "the estimate at the newest block's own context").toBe("0x0");

    // The newest block holds a call again; the public RPC's estimate, sent with exactly that gas in the next block: it runs.
    await block([await call(100_000n)]);
    const exact = await publicEstimate();
    const [done] = await block([await call(exact)]);
    expect(done!.status, "the estimate in the next block's context").toBe("0x1");
    expect(BigInt(done!.gasUsed)).toBeLessThanOrEqual(exact);
  });
});
