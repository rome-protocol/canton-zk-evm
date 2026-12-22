/** The trace route serves the frames and statuses of a frame transaction beside its trace, so that the page applies the same rule as the indexer. */
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import type { Pool } from "pg";
import { createApi, type Answer } from "../api.ts";
import { createChainDb } from "../chain-db.ts";
import { loadConfig } from "../config.ts";
import { migrate } from "../db/migrate.ts";
import { TEST_URL, checkRequired, makeDatabase, type TestDatabase } from "../db/testing.ts";
import { createIndexer } from "../indexer/indexer.ts";
import { RethError, type Reth } from "../reth.ts";
import { encodeFrameTx } from "../frame-tx.ts";
import { CHAIN_ID, GATEWAY, PINS, makeChain } from "../../test/synthetic-chain.ts";
import { SENDER, WB, WB_STATUSES, root, wbEntries, wbFrames } from "../../test/frame-results.ts";
import type { TraceFrame } from "../../src/api.ts";
import { createChainRest } from "./chain-rest.ts";
import { CACHE_CONTROL } from "./cache.ts";
import { REST_FIELDS as F } from "./fields.ts";

const settings = `programVK=${PINS.programVK}\nrootC=${PINS.rootC}\n`;
/** A frame as reth's parity trace gives it. */
const parity = (f: TraceFrame) => ({
  type: "call", action: { callType: f.callType, from: f.from, to: f.to, value: "0x" + BigInt(f.value).toString(16), gas: "0x100", input: "0x" }, result: { gasUsed: "0x10" },
  ...(f.error === null ? {} : { error: f.error }), traceAddress: f.traceAddress, subtraces: 0,
});
const envelope = "0x" + Buffer.from(encodeFrameTx({ chainId: 1n, nonceKeysLen: 0, nonce: 1n, sender: SENDER, frames: wbFrames(), maxFee: 1n, maxPriorityFeePerGas: 1n, blobCount: 0, blobRaw: new Uint8Array() })).toString("hex");
const receipt = { status: "0x0", gasUsed: "0x5208", logs: [], frameReceipts: WB_STATUSES.map((s) => ({ status: "0x" + s.toString(16) })) };

describe.skipIf(!TEST_URL)("the trace route's frame transaction", () => {
  checkRequired();
  let db: TestDatabase, pool: Pool, chain: ReturnType<typeof makeChain>;
  let asked: string[], trace: unknown[], failOn: string | null;
  const get = async (target: string): Promise<Answer> => {
    const config = loadConfig({ READER_PARTY: "reader::1220" + "11".repeat(32), PINS_FILE: "pins.txt" }, () => settings);
    const reth = {
      rpc: async (m: string) => {
        asked.push(m);
        if (m === failOn) throw new RethError(`${m}: cannot reach reth`);
        return m === "trace_transaction" ? trace : m === "eth_getTransactionByHash" ? { type: "0x6", input: envelope } : m === "eth_getTransactionReceipt" ? receipt : null;
      },
    } as unknown as Reth;
    return createApi({ config, reth, ledger: { ledgerEnd: async () => 1 } as never, chain: createChainDb(pool), rest: createChainRest(pool) })("GET", target);
  };
  const hashAt = (k: number) => chain.blocks[0]!.block.transactions[k]!.hash;
  const body = (a: Answer) => a.body as Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any

  beforeAll(async () => {
    db = await makeDatabase();
    pool = db.pool;
    await migrate(pool);
    chain = makeChain([{ txs: 5, frameVariants: ["results"] }]);
    const indexer = createIndexer({ pool, reads: chain.reads, ledger: chain.ledger, pins: PINS, chainId: CHAIN_ID, gateway: GATEWAY, derive: "inline" });
    await indexer.open();
    try { await indexer.runOnce(); } finally { await indexer.close(); }
  });
  afterAll(async () => { await db?.drop(); });

  it("T9: serves the frames and statuses of a frame transaction, and nothing for any other type, with no further read", async () => {
    asked = [];
    failOn = null;
    trace = [root(), ...wbEntries()].map(parity);
    const a = await get(`/api/txs/${hashAt(5)}/trace`);
    expect(a.status).toBe(200);
    expect(Object.keys(body(a)).sort()).toEqual([...F.trace].sort());
    expect(body(a).frameTx).toEqual(WB());
    expect(body(a).frames).toHaveLength(4);
    expect(a.headers?.["cache-control"]).toBe(CACHE_CONTROL.immutable);
    asked = [];
    trace = [parity({ ...root(), from: SENDER }), parity({ ...wbEntries()[1]!, traceAddress: [0] })];
    const b = await get(`/api/txs/${hashAt(1)}/trace`);
    expect(b.status).toBe(200);
    expect(body(b).frameTx).toBeNull();
    expect(asked).toEqual(["trace_transaction"]);
  });

  it("answers an error, never an immutable answer without the frames, when a read for them fails", async () => {
    trace = [root(), ...wbEntries()].map(parity);
    for (const method of ["eth_getTransactionByHash", "eth_getTransactionReceipt"]) {
      asked = [];
      failOn = method;
      const a = await get(`/api/txs/${hashAt(5)}/trace`);
      expect(a.status, method).toBeGreaterThanOrEqual(500);
      expect(a.headers?.["cache-control"]).not.toBe(CACHE_CONTROL.immutable);
    }
  });
});
