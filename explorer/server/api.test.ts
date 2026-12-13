import { afterEach, describe, expect, it, vi } from "vitest";
import { keccak256, type Hex } from "viem";
import { generatePrivateKey, privateKeyToAccount, type PrivateKeyAccount } from "viem/accounts";
import { createApi, FIELDS, NOT_FOUND } from "./api.ts";
import { createChainDb, type ChainDb } from "./chain-db.ts";
import { TEST_URL, checkRequired, makeDatabase, type TestDatabase } from "./db/testing.ts";
import { loadConfig } from "./config.ts";
import { createLedger } from "./ledger.ts";
import { createFaucet, type FaucetOptions } from "./faucet.ts";
import type { FaucetStore } from "./faucet-store.ts";
import type { BuilderOptions } from "./faucet-builder.ts";
import type { QuantumRest } from "./rest/quantum-rest.ts";
import { createTracker } from "./tracker.ts";
import type { Tracked } from "./tracker.ts";
import { ALLOWED_METHODS, createReth, RethError } from "./reth.ts";
import { FakeChain, hashOf, txHash, updateIdOf } from "../test/fake-chain.ts";
import { FAKE_CONFIRMER, FAKE_OPERATOR, FAKE_READER, startFakeLedger, type FakeLedger } from "../test/fake-ledger.ts";
import { seedBlocks } from "../test/seed-chain.ts";
import { startFakeReth, type FakeReth } from "../test/fake-reth.ts";

const TOKEN = "0x" + "ca".repeat(20), ALICE = "0x" + "9a".repeat(20), BOB = "0x" + "5b".repeat(20), POOL_TX = "0x" + "ab".repeat(32);
const TRANSFER = "0xa9059cbb" + "0".repeat(24) + "5b".repeat(20) + (10n * 10n ** 18n).toString(16).padStart(64, "0");
const FAUCET_KEY = generatePrivateKey(), FAUCET_ADDRESS = privateKeyToAccount(FAUCET_KEY).address.toLowerCase();
const settings = "programVK=0x" + "cd".repeat(32) + "\nrootC=0x" + "ef".repeat(32) + "\n";

let reth: FakeReth | undefined, ledger: FakeLedger | undefined;
const databases: TestDatabase[] = [];
afterEach(async () => { await reth?.close(); await ledger?.close(); for (const d of databases.splice(0)) await d.drop(); });

/** What reth says about transaction `i` of block `n`, and what the indexer stored of it. */
const txOf = (_n: number, _i: number) => ({ from: ALICE, to: TOKEN, value: 0n, nonce: 1, type: 2, gas: 0x186a0, input: TRANSFER });

/** reth's methods for the pages: the chain's own handlers, `latest`, full transactions, and the lookups by hash. */
function handlers(chain: FakeChain, finalized: () => number) {
  const tx = (n: number, i: number) => ({
    hash: txHash(n, i), blockNumber: "0x" + n.toString(16), blockHash: hashOf(n), transactionIndex: "0x" + i.toString(16), from: ALICE, to: TOKEN,
    value: "0x0", nonce: "0x1", type: "0x2", gas: "0x186a0", input: TRANSFER,
  });
  const pool = { ...tx(1, 0), hash: POOL_TX, blockNumber: null, blockHash: null, transactionIndex: null };
  const base = chain.rethHandlers;
  const find = (h: string) => chain.blocks.flatMap((b, n) => (b.transactions as string[]).flatMap((x, i) => (x === h ? [[n, i] as const] : [])))[0];
  const read = (b: { number: string; transactions: string[] } | undefined, full: unknown) => (!b ? null : full ? { ...b, transactions: b.transactions.map((_, i) => tx(Number(b.number), i)) } : b);
  return {
    ...base,
    eth_getBlockByNumber: (p: unknown[]) => read(chain.blocks[p[0] === "latest" ? chain.blocks.length - 1 : p[0] === "finalized" ? finalized() : Number(p[0])] as never, p[1]),
    eth_getBlockByHash: (p: unknown[]) => read(chain.blocks.find((b) => b.hash === p[0]) as never, p[1]),
    eth_getTransactionByHash: (p: unknown[]) => { const f = find(p[0] as string); return f ? tx(...f) : p[0] === POOL_TX ? pool : null; },
    eth_getTransactionReceipt: (p: unknown[]) => { const f = find(p[0] as string); return f ? chain.receipts[f[0]]![f[1]] : null; },
    eth_blockNumber: () => "0x" + (chain.blocks.length - 1).toString(16),
    eth_getBalance: (p: unknown[]) => "0x" + (p[0] === FAUCET_ADDRESS ? 1000n * 10n ** 18n : 5n * 10n ** 17n).toString(16),
    eth_gasPrice: "0x3b9aca07",
    eth_maxPriorityFeePerGas: "0x3b9aca00",
    eth_sendRawTransaction: (p: unknown[]) => keccak256(p[0] as Hex),
    eth_getTransactionCount: () => "0x3",
    eth_getCode: (p: unknown[]) => (chain.tokens.has(p[0] as string) ? "0x6080" : "0x"),
    // What the chain says a transfer to a Quantum Safe account takes (the public TestNet's answer for the real factory's account).
    eth_estimateGas: "0x52d2",
  };
}

/** Adds a `leaked` field to every object it holds, as a careless pass-through of the index's or the config's own objects would send it on. */
const leaky = <T>(x: T): T => (Array.isArray(x) ? (x.map(leaky) as T) : x && typeof x === "object" ? ({ ...Object.fromEntries(Object.entries(x).map(([k, v]) => [k, leaky(v)])), leaked: "x" } as T) : x);

interface Options { proofs?: boolean; pagePassFetch?: typeof fetch; pinsText?: string; tracker?: ReturnType<typeof createTracker>; leak?: boolean; faucet?: boolean; store?: FaucetStore; indexed?: number; empty?: boolean; finalized?: number | "unreadable"; missFirstBlockRead?: boolean; checksWritten?: boolean; builder?: BuilderOptions; githubFetch?: typeof fetch; quantum?: FaucetOptions["quantum"]; quantumRest?: QuantumRest; swapUrl?: string; estimateFails?: boolean; estimated?: unknown[] }

/**
 * `indexed` is the newest block the database holds, for an indexer that is behind Canton; `empty` is a database the indexer has not written to at all.
 * `finalized` is what reth's finalized tag says: the newest block Canton holds unless given, or "unreadable" for a reth that cannot answer for the tag.
 */
const REFRESHED = ["C4", "C5", "derive_lag", "C10"];
/** The refreshed checks, ok, looked at `age` ago; a row that is there is replaced. */
const writeFreshChecks = (pool: import("pg").Pool, age = "0 seconds") =>
  pool.query(`insert into health_checks (check_id, status, changed_at, checked_at) select c, 'ok', now() - interval '${age}', now() - interval '${age}' from unnest($1::text[]) as c
    on conflict (check_id) do update set status = 'ok', checked_at = excluded.checked_at, changed_at = excluded.changed_at`, [REFRESHED]);

async function boot(chain: FakeChain, { proofs = false, tracker, leak = false, faucet = false, store, indexed = Infinity, empty = false, finalized, missFirstBlockRead = false, checksWritten = true, pinsText = settings, builder, githubFetch, pagePassFetch, quantum, quantumRest, swapUrl, estimateFails = false, estimated }: Options = {}) {
  let finalizedAt = 0;
  const base = handlers(chain, () => finalizedAt);
  const served = estimateFails ? { ...base, eth_estimateGas: () => { throw new Error("execution reverted"); } } : estimated ? { ...base, eth_estimateGas: (p: unknown[]) => { estimated.push(p[0]); return "0x52d2"; } } : base;
  reth = await startFakeReth(finalized === "unreadable" ? { ...served, eth_getBlockByNumber: (p: unknown[]) => { if (p[0] === "finalized") throw new Error("finalized is not served"); return base.eth_getBlockByNumber(p); } } : served);
  ledger = await startFakeLedger(chain.items);
  const real = loadConfig({ READER_PARTY: FAKE_READER, PINS_FILE: "guest.txt", ...(swapUrl ? { SWAP_URL: swapUrl } : {}) }, () => pinsText);
  const config = leak ? leaky(real) : real;
  const r = createReth(reth.url, 2000), l = createLedger(ledger.url, 2000, FAKE_READER);
  const db = await makeDatabase(true);
  databases.push(db);
  const records = await l.records(0, await l.ledgerEnd());
  finalizedAt = typeof finalized === "number" ? finalized : Math.max(0, ...records.map((x) => x.number));
  if (!empty) await seedBlocks(db.pool, records.filter((x) => x.number <= indexed).map((record) => ({ record, raw: chain.blocks[record.number]!, receipts: chain.receipts[record.number]! })), txOf, real.pins);
  // A running indexer has written its four refreshed checks (checkOnce, every 2 s) as well as its records: without them the status is red.
  if (!empty && checksWritten) await writeFreshChecks(db.pool);
  const built = createChainDb(db.pool);
  const chainDb0: ChainDb = leak
    ? {
        head: async () => leaky(await built.head()), latest: async (n) => leaky(await built.latest(n)), block: async (k) => leaky(await built.block(k)), blockTxs: async (n) => leaky(await built.blockTxs(n)), blockLegs: async (n, l) => leaky(await built.blockLegs(n, l)), txLegs: async (h, l) => leaky(await built.txLegs(h, l)),
        tx: async (h) => leaky(await built.tx(h)), blockOfUpdate: built.blockOfUpdate, createdBy: async (a) => leaky(await built.createdBy(a)), finalOf: built.finalOf, lifecycleOf: built.lifecycleOf, inFlight: built.inFlight,
        indexer: async () => leaky(await built.indexer()), genesisReferenced: built.genesisReferenced, indexFacts: built.indexFacts, health: built.health,
      }
    : built;
  // The indexer commits a block between the route's first look in the database and its second: the first read of a block by number misses, the rest are true.
  let missed = !missFirstBlockRead;
  const chainDb: ChainDb = { ...chainDb0, block: async (k) => { if (!missed) { missed = true; return undefined; } return chainDb0.block(k); } };
  const key = faucet ? FAUCET_KEY : null;
  const faucetTracker = { track: (_raw: string, _hash: string, _from: string, _nonce: number, _via?: string) => {}, state: (_hash: string): Tracked | undefined => undefined };
  const faucetOf = createFaucet({ key, chainId: real.chainId, ...real.faucet, captcha: null, reth: r, ...(quantum ? { quantum } : {}), ...(builder ? { builder, fetch: githubFetch } : {}), ...(pagePassFetch ? { pagePass: true, fetch: pagePassFetch, captcha: { secret: "s", verifyUrl: "https://check.example/verify", scriptUrl: "https://check.example/api.js", siteKey: "k", widgetClass: "c" } } : {}), ...(store ? { store } : {}), tracker: { track: (...a) => faucetTracker.track(...a), state: (h) => faucetTracker.state(h) } });
  const api = createApi({ config, ...(proofs ? { proofs: true } : {}), reth: r, ledger: l, chain: chainDb, tracker, faucet: faucetOf, ...(quantumRest ? { quantum: quantumRest } : {}) });
  return { api, pool: db.pool, get: (target: string) => api("GET", target), faucet: faucetOf, tracker: faucetTracker };
}

const chain = () => {
  const c = new FakeChain();
  c.tokens.set(TOKEN, ["Token A", "TKA", 18]);
  c.add({ txs: 0 });
  c.add({ txs: 1, creates: TOKEN });
  c.add({ txs: 1, onCanton: false }); // made by reth, not on Canton yet
  return c;
};
const keys = (o: unknown) => Object.keys(o as object).sort();
const same = (o: unknown, fields: readonly string[]) => expect(keys(o)).toEqual([...fields].sort());
type Obj = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any

/** Every object in an answer carries exactly its listed fields, the nested ones too. */
function checkLeg(l: Obj) {
  same(l, FIELDS.blockLeg);
  if (l.canton) { same(l.canton, FIELDS.legCanton); if (l.canton.instrument) same(l.canton.instrument, FIELDS.legInstrument); }
}

function checkFields(kind: "status" | "block" | "tx" | "address", body: unknown) {
  const b = body as Obj;
  same(b, kind === "status" && !("paidPath" in b) ? FIELDS.status.filter((f) => f !== "paidPath") : FIELDS[kind]); // paidPath is there only while the buy worker is on
  if (kind === "status") {
    same(b.coin, FIELDS.coin); same(b.pins, FIELDS.pins); for (const k of (b.pins as { keys: Obj[] }).keys) same(k, FIELDS.pinsKey); same(b.faucet, FIELDS.faucet);
    expect(typeof b.publicRpc).toBe("boolean");
    expect(typeof b.proofRoute).toBe("boolean");
    expect(typeof b.rpcMinTipWei).toBe("string");
    expect(typeof b.ownTraffic).toBe("boolean");
    expect([b.swapUrl, b.bridgeUrl]).toEqual([null, null]);   // no related app is named in this setup
    expect(b.quantumSafe).toBe(false);   // no Quantum Safe page is wired in this setup
    if (b.final) same(b.final, FIELDS.final);
    if (b.proving) same(b.proving, FIELDS.proving);
    if (b.signers) same(b.signers, FIELDS.signers);
    for (const l of b.latest) same(l, FIELDS.latest);
  } else if (kind === "block") {
    if (b.canton) {
      same(b.canton, FIELDS.canton);
      if (b.canton.proof) { same(b.canton.proof, FIELDS.proof); for (const f of ["programVK", "rootC", "blockHash"]) same(b.canton.proof[f], FIELDS.fact); }
    }
    for (const t of b.transactions) { same(t, FIELDS.blockTx); if (t.transfer) same(t.transfer, FIELDS.transfer); }
    for (const l of b.legs) checkLeg(l);
  } else if (kind === "tx") {
    if (b.lifecycle) same(b.lifecycle, FIELDS.lifecycle);
    if (b.block) same(b.block, FIELDS.txBlock);
    if (b.transfer) same(b.transfer, FIELDS.transfer);
    for (const l of b.logs) same(l, FIELDS.log);
    for (const l of b.legs) checkLeg(l);
  } else {
    if (b.token) same(b.token, FIELDS.token);
    if (b.createdBy) same(b.createdBy, FIELDS.createdBy);
  }
}

checkRequired();

/** One of each answer, with a log on the transaction in block 2. */
const answers = (chain: FakeChain): ["status" | "block" | "tx" | "address", string][] => {
  chain.receipts[2]![0]!.logs = [{ address: TOKEN, topics: ["0x" + "dd".repeat(32)], data: "0x01" }];
  return [
    ["status", "/api/status"], ["block", "/api/block/0"], ["block", "/api/block/1"], ["block", "/api/block/2"], ["block", "/api/block/3"],
    ["tx", `/api/tx/${txHash(2, 0)}`], ["tx", `/api/tx/${txHash(3, 0)}`], ["tx", `/api/tx/${POOL_TX}`],
    ["address", `/api/address/${TOKEN}`], ["address", `/api/address/${BOB}`],
  ];
};

describe.skipIf(!TEST_URL)("status and health", () => {
  it("says it is starting, not failed, while the indexer has written nothing", async () => {
    const { status, body } = await (await boot(chain(), { empty: true })).get("/api/status");
    checkFields("status", body);
    expect(status).toBe(503);
    expect(body).toMatchObject({ ok: false, starting: true, problems: [], evm: true, canton: true, final: null, proving: { number: 3 }, latest: [], signers: null });
  });

  it("says what the indexer's failed checks say, and that it has not merely started", async () => {
    const { get, pool } = await boot(chain());
    await pool.query("insert into health_checks (check_id, status, detail, changed_at, checked_at) values ('C3', 'down', 'block 3: the record does not hash to reth''s transactions', now(), now()), ('C9', 'ok', null, now(), now())");
    const { status, body } = await get("/api/status");
    expect(status).toBe(503);
    expect(body).toMatchObject({ ok: false, starting: false, problems: ["C3: block 3: the record does not hash to reth's transactions"], final: { number: 2 } });
  });

  it("tells how far the index and stage 2 are: the head, the lag behind Canton, the derive cursor, and the chain instance", async () => {
    const { get, pool } = await boot(chain(), { indexed: 1 });
    await pool.query("insert into cursors (stream, position, updated_at) values ('derive', 0, now()) on conflict (stream) do update set position = 0");
    await pool.query("insert into meta (key, value) values ('chain_instance', 'instance-1') on conflict (key) do update set value = excluded.value");
    expect((await get("/api/status")).body).toMatchObject({ indexHead: 1, indexLag: 1, deriveCursor: 0, chainInstance: "instance-1" });
    const { get: caughtUp } = await boot(chain());
    expect((await caughtUp("/api/status")).body).toMatchObject({ indexHead: 2, indexLag: 0 });
  });

  it("says a block that is final on Canton but not in the database yet is final and not indexed yet, and a block that is not on Canton as being proven", async () => {
    const { get } = await boot(chain(), { indexed: 1 });
    expect((await get("/api/status")).body).toMatchObject({ final: { number: 1 }, proving: { number: 3 }, latest: [{ number: 1 }] });
    const behind = await get("/api/block/2");
    checkFields("block", behind.body);
    expect(behind.body).toMatchObject({ status: "unindexed", number: 2, hash: hashOf(2), canton: null, txCount: 1, transactions: [{ hash: txHash(2, 0) }] });
    expect((await get(`/api/tx/${txHash(2, 0)}`)).body).toMatchObject({ status: "unindexed", state: "unindexed", block: { number: 2, hash: hashOf(2), updateId: null }, success: true });
    expect((await get("/api/block/3")).body).toMatchObject({ status: "proving", number: 3, canton: null });
    expect((await get(`/api/tx/${txHash(3, 0)}`)).body).toMatchObject({ status: "proving", state: "proving", block: { number: 3, updateId: null } });
    expect((await get(`/api/block/${hashOf(2)}`)).body).toMatchObject({ status: "unindexed", number: 2 });
  });

  it("does not name a block as being proven when Canton already holds it: the indexer is behind, and the status says so by its problems", async () => {
    const { get } = await boot(chain(), { indexed: 1, finalized: 3 });
    const { body } = await get("/api/status");
    expect(body).toMatchObject({ final: { number: 1 }, proving: null });
    checkFields("status", body);
  });

  it("serves a block as final when the indexer wrote it while the route was asking reth, and not as 404", async () => {
    const { get } = await boot(chain(), { missFirstBlockRead: true });
    const r = await get("/api/block/2");
    expect(r.status).toBe(200);
    expect(r.body).toMatchObject({ status: "final", number: 2, hash: hashOf(2) });
    // A block that is nowhere is still 404 after the second look.
    expect((await get("/api/block/99")).status).toBe(404);
  });

  it("does not call a block final when reth's finalized block cannot be read: it only says it is being proven", async () => {
    const { get } = await boot(chain(), { indexed: 1, finalized: "unreadable" });
    expect((await get("/api/block/2")).body).toMatchObject({ status: "proving", number: 2 });
    expect((await get(`/api/tx/${txHash(2, 0)}`)).body).toMatchObject({ status: "proving" });
  });

  describe("an indexer that has stopped", () => {
    const writeChecks = writeFreshChecks;

    it("is fine while its checks are fresh", async () => {
      const { get, pool } = await boot(chain());
      await writeChecks(pool, "1 second");
      const { status, body } = await get("/api/status");
      expect(status).toBe(200);
      expect(body).toMatchObject({ ok: true, problems: [] });
    });

    it("answers 503 and names the checks that have not been refreshed, even when every row says ok", async () => {
      const { get, pool } = await boot(chain());
      await writeChecks(pool, "2 hours");
      const { status, body } = await get("/api/status");
      expect(status).toBe(503);
      const { ok: isOk, starting, problems } = body as { ok: boolean; starting: boolean; problems: string[] };
      expect(isOk).toBe(false);
      expect(starting).toBe(false);
      expect(problems).toHaveLength(4);
      expect(problems[0]).toMatch(/^C10: the indexer has not checked in 7\d{3} s$/);
      expect(problems.some((p) => /^C5: the indexer has not checked in 7\d{3} s$/.test(p))).toBe(true);
    });

    it("answers 503 and names each refreshed check that has no row, when the indexer has written a record but has not checked yet (a rebuild from an export leaves it so)", async () => {
      const { get } = await boot(chain(), { checksWritten: false });
      const { status, body } = await get("/api/status");
      expect(status).toBe(503);
      expect(body).toMatchObject({ ok: false, starting: false, problems: ["C4: the indexer has not checked yet", "C5: the indexer has not checked yet", "derive_lag: the indexer has not checked yet", "C10: the indexer has not checked yet"] });
    });

    it("counts a row as stale after about three of the indexer's two-second intervals, and no sooner", async () => {
      const { get, pool } = await boot(chain());
      await writeChecks(pool, "4 seconds");
      expect((await get("/api/status")).status).toBe(200);
      await pool.query("update health_checks set checked_at = now() - interval '8 seconds'");
      expect((await get("/api/status")).status).toBe(503);
    });

    it("does not count a check that is only written when it fails as stale: an old ok row of C1 is an indexer that never failed", async () => {
      const { get, pool } = await boot(chain());
      await writeChecks(pool, "1 second");
      await pool.query("insert into health_checks (check_id, status, changed_at, checked_at) values ('C1', 'ok', now() - interval '2 hours', now() - interval '2 hours')");
      expect((await get("/api/status")).status).toBe(200);
    });

    it("answers 200 for degraded rows, which it names in `problems`, and 503 only for a row that is down or no longer refreshed (design 6.5)", async () => {
      const { get, pool } = await boot(chain());
      await writeChecks(pool, "1 second");
      // what an indexer with no journal and no status file writes: all four are degraded, and the blocks are still indexed
      await pool.query(
        `insert into health_checks (check_id, status, detail, changed_at, checked_at) values
           ('journal', 'degraded', 'no journal folder is set', now(), now()), ('producer_alive', 'degraded', 'no producer status file is set', now(), now()),
           ('producer_state', 'degraded', 'no producer status file is set', now(), now()), ('C8', 'degraded', 'there is no producer journal loaded', now(), now())`,
      );
      const degraded = await get("/api/status");
      expect(degraded.status).toBe(200);
      expect(degraded.body).toMatchObject({ ok: false, starting: false });
      expect((degraded.body as Obj).problems).toEqual([
        "C8: there is no producer journal loaded", "journal: no journal folder is set", "producer_alive: no producer status file is set", "producer_state: no producer status file is set",
      ]);
      // /healthz is the same answer, and what the container's health check reads
      expect((await get("/healthz")).status).toBe(200);
      // one row down turns it 503; the others stay named
      await pool.query("insert into health_checks (check_id, status, detail, changed_at, checked_at) values ('C7', 'down', 'stopped', now(), now())");
      expect((await get("/api/status")).status).toBe(503);
    });

    it("keeps the check's own words for a check that has failed and is being refreshed", async () => {
      const { get, pool } = await boot(chain());
      await writeChecks(pool, "1 second");
      await pool.query("update health_checks set status = 'degraded', detail = 'the index is 3 blocks behind' where check_id = 'C5'");
      expect(((await get("/api/status")).body as Obj).problems).toEqual(["C5: the index is 3 blocks behind"]);
    });
  });

  it("goes red and names the database when it cannot be read", async () => {
    const { get, pool } = await boot(chain());
    await pool.query("alter table blocks rename to blocks_moved");
    const { status, body } = await get("/api/status");
    expect(status).toBe(503);
    expect(body).toMatchObject({ ok: false, evm: true, final: null, latest: [] });
    expect(JSON.stringify((body as Obj).problems)).toMatch(/database/);
    const block = await get("/api/block/2");
    expect(block.status).toBe(502);
    expect(JSON.stringify(block.body)).not.toMatch(/127\.0\.0\.1|postgres|relation/);
  });

  it("says what is final and what is being proven, with the settings the pages need", async () => {
    const { get } = await boot(chain());
    const { status, body } = await get("/api/status");
    expect(status).toBe(200);
    checkFields("status", body);
    expect(body).toMatchObject({
      latest: [
        { number: 2, hash: hashOf(2), txCount: 1, updateId: updateIdOf(2) },
        { number: 1, hash: hashOf(1), txCount: 0, updateId: updateIdOf(1) },
      ],
      chainId: 770101, coin: { symbol: "tROME", decimals: 18 }, pins: { programVK: "0x" + "cd".repeat(32), file: "guest.txt" }, ok: true, evm: true, canton: true,
      final: { number: 2, hash: hashOf(2) }, proving: { number: 3, hash: hashOf(3) }, signers: { operator: FAKE_OPERATOR, confirmer: FAKE_CONFIRMER }, faucet: { on: false },
    });
  });

  it("lists the newest ten final blocks, newest first, and no more", async () => {
    const c = new FakeChain();
    c.tokens.set(TOKEN, ["Token A", "TKA", 18]);
    for (let i = 0; i < 12; i++) c.add({ txs: 0 });
    const { body } = await (await boot(c)).get("/api/status");
    const latest = (body as Obj).latest as Obj[];
    expect(latest.map((x) => x.number)).toEqual([12, 11, 10, 9, 8, 7, 6, 5, 4, 3]);
    expect(latest[0]).toEqual({ number: 12, hash: hashOf(12), timestamp: 1_000_096, txCount: 0, updateId: updateIdOf(12), recordTime: expect.stringMatching(/^2026-10-04T/) });
  });

  it("has an empty list before any block is final", async () => {
    const c = new FakeChain();
    expect(((await (await boot(c)).get("/api/status")).body as Obj).latest).toEqual([]);
  });

  it("goes red, with the same answer on both routes, when reth cannot be reached", async () => {
    const { api, get } = await boot(chain());
    await reth!.close();
    const status = await get("/api/status"), health = await api("GET", "/healthz");
    expect(status.body).toMatchObject({ ok: false, evm: false, canton: true });
    expect(health).toEqual({ status: 503, body: status.body });
  });
});

describe.skipIf(!TEST_URL)("pin key ranges", () => {
  const OLD = "programVK=0x" + "cd".repeat(32) + "\nrootC=0x" + "ef".repeat(32) + "\n";
  const NEW = "zisk@2=1.3.1\nprogramVK@2=0x" + "ee".repeat(32) + "\nrootC@2=0x" + "ee".repeat(32) + "\n"; // the fake chain's proofs are under this key
  const proofOk = async (get: (p: string) => Promise<{ body: any }>, n: number) => { // eslint-disable-line @typescript-eslint/no-explicit-any
    const p = (await get(`/api/block/${n}`)).body.canton.proof;
    return [p.programVK.ok, p.rootC.ok];
  };

  it("checks a block's proof under the key for its height, and a proof under another range's key is not ok", async () => {
    const { get } = await boot(chain(), { pinsText: OLD + NEW });
    expect(await proofOk(get, 1)).toEqual([false, false]); // height 1 is under the first key, the proof is under the second
    expect(await proofOk(get, 2)).toEqual([true, true]);
    const { get: before } = await boot(chain(), { pinsText: "programVK=0x" + "ee".repeat(32) + "\nrootC=0x" + "ee".repeat(32) + "\nzisk@2=1.3.1\nprogramVK@2=0x" + "cd".repeat(32) + "\nrootC@2=0x" + "ef".repeat(32) + "\n" });
    expect(await proofOk(before, 1)).toEqual([true, true]);
    expect(await proofOk(before, 2)).toEqual([false, false]); // the proof is under the first key, the height is the second's
  });

  it("keeps the current key in /api/status as programVK, rootC and file, and lists every key", async () => {
    const { get } = await boot(chain(), { pinsText: OLD + NEW });
    const body = (await get("/api/status")).body as { pins: unknown };
    checkFields("status", body);
    expect(body.pins).toEqual({
      programVK: "0x" + "ee".repeat(32), rootC: "0x" + "ee".repeat(32), file: "guest.txt",
      keys: [{ fromBlock: 0, programVK: "0x" + "cd".repeat(32), rootC: "0x" + "ef".repeat(32), zisk: "1.3.1", kind: "plonk" }, { fromBlock: 2, programVK: "0x" + "ee".repeat(32), rootC: "0x" + "ee".repeat(32), zisk: "1.3.1", kind: "plonk" }],
      foldKeys: [],
    });
    const one = (await (await boot(chain())).get("/api/status")).body as { pins: { keys: unknown } };
    expect(one.pins.keys).toEqual([{ fromBlock: 0, programVK: "0x" + "cd".repeat(32), rootC: "0x" + "ef".repeat(32), zisk: "1.3.1", kind: "plonk" }]);
    expect(one.pins).toMatchObject({ programVK: "0x" + "cd".repeat(32), rootC: "0x" + "ef".repeat(32) });
  });

  it("gives each key's ZisK release in /api/status, 1.3.1 for a first range that names none", async () => {
    const { get } = await boot(chain(), { pinsText: OLD + NEW.replace("zisk@2=1.3.1", "zisk@2=1.3.2") });
    const body = (await get("/api/status")).body as { pins: { keys: { fromBlock: number; zisk: string }[] } };
    expect(body.pins.keys.map((k) => [k.fromBlock, k.zisk])).toEqual([[0, "1.3.1"], [2, "1.3.2"]]);
  });
});

describe.skipIf(!TEST_URL)("a block proven with the STARK", () => {
  const SHA = "ab".repeat(32);
  const OLD = "programVK=0x" + "cd".repeat(32) + "\nrootC=0x" + "ef".repeat(32) + "\nzisk=1.4.0\n";
  /** The STARK range starts at block 3 and keeps the program key and root of the PLONK range before it. */
  const SWITCH = "zisk@3=1.4.0-stark\nprogramVK@3=0x" + "cd".repeat(32) + "\nrootC@3=0x" + "ef".repeat(32) + "\nfoldRoot@3=0x" + "f1".repeat(32) + "\n";
  const stark = () => {
    const c = chain(); // block 3 is made by reth only: Canton commits it here, with the hash of its proof and no proof bytes
    c.commit(3, { proofSha256: SHA, proofHex: "" });
    return c;
  };

  it("gives the record's hash and kind, no proof facts and no size, and the PLONK block beside it as it was", async () => {
    const { get } = await boot(stark(), { pinsText: OLD + SWITCH });
    const three = (await get("/api/block/3")).body as Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
    checkFields("block", three);
    same(three.canton, FIELDS.canton);
    expect(three).toMatchObject({ status: "final", number: 3, canton: { proofKind: "stark", proofSha256: SHA, proofBytes: null, proof: null, proofHex: "" } });
    expect(three.canton.headerHex.length).toBeGreaterThan(0);
    expect(three.canton.hashesMatch).toBe(true);
    const two = (await get("/api/block/2")).body as Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
    expect(two.canton).toMatchObject({ proofKind: "plonk", proofSha256: null, proofBytes: 1344, proofHex: "ee".repeat(1344) });
    expect(two.canton.proof).not.toBeNull();
  });

  it("says the kind of each key in /api/status, and lists the fold keys", async () => {
    const { get } = await boot(stark(), { pinsText: OLD + SWITCH });
    const body = (await get("/api/status")).body as { pins: { keys: Record<string, unknown>[]; foldKeys: Record<string, unknown>[] } };
    checkFields("status", body);
    expect(body.pins.keys.map((k) => [k.fromBlock, k.zisk, k.kind])).toEqual([[0, "1.4.0", "plonk"], [3, "1.4.0", "stark"]]);
    expect(body.pins.foldKeys).toEqual([{ fromBlock: 3, foldRoot: "0x" + "f1".repeat(32) }]);
    for (const f of body.pins.foldKeys) same(f, FIELDS.pinsFoldKey);
  });
});

describe.skipIf(!TEST_URL)("blocks", () => {
  it("gives a final block's two sides, and the record's three fields as hex, by number, hash or update", async () => {
    const { get } = await boot(chain());
    const { status, body } = await get("/api/block/2");
    expect(status).toBe(200);
    checkFields("block", body);
    expect(body).toMatchObject({
      status: "final", number: 2, hash: hashOf(2), txCount: 1, genesisReferenced: null,
      canton: { updateId: updateIdOf(2), hashesMatch: true, proofHex: "ee".repeat(1344), txsHex: "02".repeat(20), proof: { programVK: { ok: false } } },
      transactions: [{ hash: txHash(2, 0), from: ALICE, to: TOKEN, success: true, transfer: { symbol: "TKA", decimals: 18, to: BOB, value: (10n ** 19n).toString() } }],
    });
    expect((await get(`/api/block/${hashOf(2)}`)).body).toEqual(body);
    expect((await get(`/api/block/${hashOf(2).toUpperCase().replace("0X", "0x")}`)).body).toEqual(body); // case does not matter
  });

  it("gives a block being proven with no Canton side, and the genesis with its link to block 1", async () => {
    const { get } = await boot(chain());
    expect((await get("/api/block/3")).body).toMatchObject({ status: "proving", number: 3, canton: null });
    expect((await get("/api/block/0")).body).toMatchObject({ status: "genesis", number: 0, canton: null, genesisReferenced: true });
  });

  it("answers 404 for a block nobody has, and 400 for something that is not a block", async () => {
    const { get } = await boot(chain());
    expect((await get("/api/block/9")).status).toBe(404);
    expect((await get("/api/block/nope")).status).toBe(400);
  });
});

describe.skipIf(!TEST_URL)("transactions and addresses", () => {
  it("gives a transaction as Final, Being proven or Waiting, with the decoded token transfer and the fee", async () => {
    const { get } = await boot(chain());
    const final = await get(`/api/tx/${txHash(2, 0)}`);
    checkFields("tx", final.body);
    expect(final.body).toMatchObject({
      status: "final", block: { number: 2, updateId: updateIdOf(2) }, success: true, fee: String(0x5208 * 7), toToken: "TKA", transfer: { symbol: "TKA", to: BOB }, created: TOKEN,
    });
    expect((await get(`/api/tx/${txHash(3, 0)}`)).body).toMatchObject({ status: "proving", block: { number: 3, updateId: null } });
    expect((await get(`/api/tx/${POOL_TX}`)).body).toMatchObject({ status: "waiting", block: null, success: null, fee: null });
    expect((await get(`/api/tx/0x${"00".repeat(32)}`)).status).toBe(404);
  });

  it("gives each transaction a state: pending, proving or final, with no reason of its own", async () => {
    const { get } = await boot(chain());
    expect((await get(`/api/tx/${txHash(2, 0)}`)).body).toMatchObject({ state: "final", reason: null });
    expect((await get(`/api/tx/${txHash(3, 0)}`)).body).toMatchObject({ state: "proving", reason: null });
    expect((await get(`/api/tx/${POOL_TX}`)).body).toMatchObject({ state: "pending", reason: null });
  });

  it("says what the tracker knows about a transaction reth no longer holds, with the same fields: dropped, replaced, or being sent again", async () => {
    const lost = hashOf(0x70), gone = hashOf(0x71), sending = hashOf(0x72);
    const stand = createTracker({
      reth: { block: async () => ({ number: 2 }) as never, transaction: async () => null, rpc: async () => "0x9" as never, sendRaw: async () => { throw new RethError('eth_sendRawTransaction: reth answered "underpriced"', true); } },
      index: { byNumber: () => undefined }, retryMs: 0, maxRefusals: 1,
    });
    stand.track("0x01", lost, ALICE, 4); // the sender's count is 9: replaced
    stand.track("0x02", gone, ALICE, 12);
    stand.track("0x03", sending, ALICE, 12);
    await stand.poll(); // lost: replaced; the others: refused once, so dropped
    const { get } = await boot(chain(), { tracker: stand });
    const replaced = await get(`/api/tx/${lost}`);
    checkFields("tx", replaced.body);
    expect(replaced).toMatchObject({ status: 200, body: { hash: lost, status: "replaced", state: "replaced", from: ALICE, nonce: 4, value: null, block: null, logs: [] } });
    const dropped = await get(`/api/tx/${gone}`);
    checkFields("tx", dropped.body);
    expect(dropped.body).toMatchObject({ state: "dropped", reason: expect.stringContaining("underpriced") });
    expect((await get(`/api/tx/0x${"00".repeat(32)}`)).status).toBe(404);
    expect((await get(`/api/tx/${sending}`)).body).toMatchObject({ state: "dropped" });
  });

  it("shows a transaction that is only waiting to be sent again as pending, with the tracker's note", async () => {
    const hash = hashOf(0x73);
    const stand = createTracker({ reth: { block: async () => ({ number: 2 }) as never, transaction: async () => null, rpc: async () => "0x0" as never, sendRaw: async () => hashOf(0) }, index: { byNumber: () => undefined }, retryMs: 0 });
    stand.track("0x01", hash, ALICE, 1);
    await stand.poll();
    const { get } = await boot(chain(), { tracker: stand });
    expect((await get(`/api/tx/${hash}`)).body).toMatchObject({ status: "waiting", state: "pending", reason: expect.stringMatching(/sent to the chain again/) });
  });

  it("says in the status whether the public RPC is on", async () => {
    const { get } = await boot(chain());
    expect((await get("/api/status")).body).toMatchObject({ publicRpc: false });
  });

  it("says in the status whether the proof route is on, which the proof cards link to only then", async () => {
    expect((await (await boot(chain())).get("/api/status")).body).toMatchObject({ proofRoute: false });
    expect((await (await boot(chain(), { proofs: true })).get("/api/status")).body).toMatchObject({ proofRoute: true });
  });

  it("says in the status the least tip the public RPC takes: 0 without a floor", async () => {
    const { get } = await boot(chain());
    expect((await get("/api/status")).body).toMatchObject({ rpcMinTipWei: "0" });
  });

  it("gives an account, a token, and the transaction that made a contract", async () => {
    const { get } = await boot(chain());
    const account = await get(`/api/address/${BOB}`);
    checkFields("address", account.body);
    expect(account.body).toMatchObject({ address: BOB, kind: "account", balance: String(5n * 10n ** 17n), nonce: 3, token: null, createdBy: null });
    expect((await get(`/api/address/${TOKEN}`)).body).toMatchObject({ kind: "token", token: { symbol: "TKA" }, createdBy: { txHash: txHash(2, 0), block: 2 } });
    expect((await get("/api/address/0x12")).status).toBe(400);
  });
});

describe.skipIf(!TEST_URL)("search", () => {
  it("works out what was typed from its shape, and says what it takes when nothing is found", async () => {
    const { get } = await boot(chain());
    const path = async (q: string) => (await get(`/api/search?q=${encodeURIComponent(q)}`)).body;
    expect(await path(" 2 ")).toEqual({ path: "/block/2" });
    expect(await path(txHash(2, 0))).toEqual({ path: `/tx/${txHash(2, 0)}` });
    expect(await path(POOL_TX)).toEqual({ path: `/tx/${POOL_TX}` });
    expect(await path(hashOf(1))).toEqual({ path: `/block/${hashOf(1)}` });
    expect(await path(BOB)).toEqual({ path: `/address/${BOB}` });
    expect(await path(updateIdOf(2))).toEqual({ path: `/canton/${updateIdOf(2)}` });
    for (const q of ["", "9", "hello", "0x" + "00".repeat(32), "1220" + "00".repeat(32)]) expect(await get(`/api/search?q=${q}`)).toEqual({ status: 404, body: { error: NOT_FOUND } });
  });
});

describe.skipIf(!TEST_URL)("fields", () => {
  it("gives every object of every answer exactly its listed fields", async () => {
    const c = chain(), targets = answers(c), { get } = await boot(c);
    for (const [kind, target] of targets) checkFields(kind, (await get(target)).body);
  });

  it("builds each object field by field, so nothing an inner object carries is passed on", async () => {
    const c = chain(), targets = answers(c), { get } = await boot(c, { leak: true });
    for (const [kind, target] of targets) {
      const { body } = await get(target);
      expect(JSON.stringify(body)).not.toContain("leaked");
      checkFields(kind, body);
    }
  });
});

describe.skipIf(!TEST_URL)("the faucet routes", () => {
  type Api = Awaited<ReturnType<typeof boot>>["api"];
  /** A person with a wallet: keys made for the test. `bob` and `alice` are their addresses. */
  const BOBKEY = privateKeyToAccount(generatePrivateKey()), ALICEKEY = privateKeyToAccount(generatePrivateKey());
  const bob = BOBKEY.address.toLowerCase(), alice = ALICEKEY.address.toLowerCase();
  const challengeOf = async (api: Api, who: PrivateKeyAccount) => ((await api("GET", `/api/faucet/challenge?address=${who.address}&kind=regular`)).body as { message: string }).message;
  /** A claim a wallet makes: the message the faucet gave and the wallet's personal_sign of it, sent as the page sends it. */
  const ask = async (api: Api, who: PrivateKeyAccount, ip?: string, extra: object = {}) => {
    const message = await challengeOf(api, who);
    return api("POST", "/api/faucet", JSON.stringify({ message, signature: await who.signMessage({ message }), ...extra }), ip);
  };
  /** The start of the builder grant a signed-in wallet's page sends the browser to. */
  const startOf = async (api: Api, who: PrivateKeyAccount) => {
    const message = await challengeOf(api, who);
    return `/api/faucet/github/start?message=${encodeURIComponent(message)}&signature=${await who.signMessage({ message })}`;
  };

  it("takes a request with 202 and answers with a ticket, its place in line, the address and the amount, and nothing else", async () => {
    const { api } = await boot(chain(), { faucet: true });
    const answer = await ask(api, BOBKEY);
    expect(answer.status).toBe(202);
    same(answer.body, FIELDS.faucetQueued);
    expect(answer.body).toMatchObject({ position: 1, to: bob, amount: (10n ** 18n).toString() });
    expect((answer.body as Obj).ticket).toMatch(/^[0-9a-f]{24}$/);
  });

  it("answers a ticket's status with exactly its fields: queued with a place, then sent with the transaction, then final with the block", async () => {
    const { api, faucet, tracker } = await boot(chain(), { faucet: true });
    const id = ((await ask(api, BOBKEY)).body as Obj).ticket as string;
    const queued = await api("GET", `/api/faucet/ticket/${id}`);
    expect(queued.status).toBe(200);
    same(queued.body, FIELDS.faucetTicket);
    expect(queued.body).toEqual({ ticket: id, status: "queued", position: 1, to: bob, amount: (10n ** 18n).toString(), hash: null, state: null, block: null, reason: null });
    let tracked: Tracked | undefined;
    tracker.track = (_raw, _hash, from, nonce) => { tracked = { state: "pending", reason: null, from, nonce, block: null, updateId: null, attempts: 1 }; };
    tracker.state = () => tracked;
    await faucet.process();
    const sent = (await api("GET", `/api/faucet/ticket/${id}`)).body as Obj;
    expect(sent).toMatchObject({ status: "sent", position: null, state: "pending", block: null });
    expect(sent.hash).toMatch(/^0x[0-9a-f]{64}$/);
    Object.assign(tracked!, { state: "final", block: 3 });
    expect((await api("GET", `/api/faucet/ticket/${id}`)).body).toMatchObject({ status: "final", block: 3, hash: sent.hash });
  });

  it("finds a ticket another instance wrote, through the store", async () => {
    const id = "cd".repeat(12);
    const store: FaucetStore = {
      load: () => ({ addresses: [], ips: [], hourly: [], tickets: [] }), save: async () => true,
      find: async (x) => (x === id ? { id, to: BOB, ip: null, at: 1, status: "sent", hash: "0x" + "11".repeat(32), block: null, reason: null, tries: 0 } : null),
    };
    const { api } = await boot(chain(), { faucet: true, store });
    const found = await api("GET", `/api/faucet/ticket/${id}`);
    expect(found.status).toBe(200);
    expect(found.body).toMatchObject({ ticket: id, status: "sent", to: BOB });
    expect((await api("GET", "/api/faucet/ticket/" + "ab".repeat(12))).status).toBe(404);
  });

  it("answers 404 to a ticket that is not known, 405 to other methods on it, and 404 to longer paths", async () => {
    const { api } = await boot(chain(), { faucet: true });
    expect((await api("GET", "/api/faucet/ticket/" + "ab".repeat(12))).status).toBe(404);
    expect((await api("POST", "/api/faucet/ticket/" + "ab".repeat(12), "{}")).status).toBe(405);
    expect((await api("GET", "/api/faucet/ticket/a/b")).status).toBe(404);
    expect((await api("GET", "/api/faucet/ticket")).status).toBe(404);
  });

  it("answers 429 with Retry-After for an address that was served and for a client that asked a moment ago, saying which", async () => {
    const { api } = await boot(chain(), { faucet: true });
    await ask(api, BOBKEY, "9.9.9.9");
    const again = await ask(api, BOBKEY, "8.8.8.8");
    expect(again).toMatchObject({ status: 429, headers: { "Retry-After": expect.stringMatching(/^\d+$/) } });
    expect(Object.keys(again.body as object)).toEqual(["error", "reason"]);
    expect(again.body).toMatchObject({ reason: "address" });
    const close = await ask(api, ALICEKEY, "9.9.9.9");
    expect(close).toMatchObject({ status: 429, body: { reason: "ip" } });
  });

  it("answers 400 to a body that is not JSON, and 403 with the reason challenge, in words that send the person to the page, to one with no signature or only an address", async () => {
    const { api } = await boot(chain(), { faucet: true });
    for (const body of ["not json", ""]) expect((await api("POST", "/api/faucet", body)).status).toBe(400);
    expect((await api("POST", "/api/faucet")).status).toBe(400);
    for (const body of ["[]", "null", "5", "{}", JSON.stringify({ address: bob }), JSON.stringify({ address: 5 }), JSON.stringify({ message: "x" }), JSON.stringify({ message: await challengeOf(api, BOBKEY) })]) {
      expect(await api("POST", "/api/faucet", body), body).toEqual({ status: 403, body: { error: "Open the faucet page, connect your wallet and sign the message there.", reason: "challenge" } });
    }
    expect((await api("GET", "/api/faucet")).body).toMatchObject({ queue: 0 });
  });

  it("gives a message to sign at GET /api/faucet/challenge, with exactly its field, and answers 400 for a bad address or kind, 405 to other methods, and 503 while the faucet is off", async () => {
    const { api } = await boot(chain(), { faucet: true });
    const made = await api("GET", `/api/faucet/challenge?address=${BOBKEY.address}&kind=regular`);
    expect(made.status).toBe(200);
    same(made.body, FIELDS.faucetChallenge);
    expect((made.body as Obj).message).toContain(`\nAddress: ${bob}\nKind: regular\nChain ID: `);
    for (const q of ["", "?address=0x12&kind=regular", `?address=${bob}`, `?address=${bob}&kind=quantum`, `?address=${bob}&kind=other`]) expect((await api("GET", `/api/faucet/challenge${q}`)).status, q).toBe(400);
    expect((await api("POST", "/api/faucet/challenge", "{}")).status).toBe(405);
    expect((await api("GET", "/api/faucet/challenge/x")).status).toBe(404);
    expect((await (await boot(chain())).api("GET", `/api/faucet/challenge?address=${bob}&kind=regular`)).status).toBe(503);
  });

  it("answers 503 when the faucet is off, whatever is asked", async () => {
    const { api } = await boot(chain());
    expect((await api("POST", "/api/faucet", JSON.stringify({ message: "x", signature: "0x00" }))).status).toBe(503);
    expect((await api("POST", "/api/faucet", "not json")).status).toBe(503);
    expect((await api("POST", "/api/faucet")).body).toEqual({ error: "The faucet is off." });
  });

  describe("the builder grant's browser routes", () => {
    const builder: BuilderOptions = { clientId: "Iv1.apitest", clientSecret: "api-test-" + Math.random().toString(36).slice(2), redirectUrl: "https://explorer.example.org/api/faucet/github/callback", key: Buffer.alloc(32, 3), amountWei: 100n * 10n ** 18n, perAccountSeconds: 604800, minAccountAgeDays: 30, maxPerDay: 200 };
    const github: typeof fetch = (async (url: unknown) => String(url).endsWith("/access_token")
      ? Response.json({ ["access_" + "token"]: "tok" })
      : Response.json({ id: 99, created_at: "2020-01-01T00:00:00Z" })) as typeof fetch;

    it("redirects the start to GitHub, and the return to the Faucet page with the ticket, and never sends the one-time return on as a referrer", async () => {
      const { api, get } = await boot(chain(), { faucet: true, builder, githubFetch: github });
      const start = await api("GET", await startOf(api, BOBKEY));
      expect(start.status).toBe(302);
      expect(start.headers).toMatchObject({ "referrer-policy": "no-referrer" });
      const to = new URL(start.headers!.location!);
      expect(`${to.origin}${to.pathname}`).toBe("https://github.com/login/oauth/authorize");
      expect(to.searchParams.get("client_id")).toBe("Iv1.apitest");
      // The start sets the cookie that binds the sign-in to the browser; the browser sends it back with the return, and it is cleared by the answer.
      const cookie = start.headers!["set-cookie"]!;
      expect(cookie).toMatch(/^faucet_github=[0-9a-f]{32}; Max-Age=600; Path=\/api\/faucet\/github; HttpOnly; SameSite=Lax; Secure$/);
      const returnUrl = `/api/faucet/github/callback?code=abc&state=${encodeURIComponent(to.searchParams.get("state")!)}`;
      // Another browser, with no cookie, is refused with the state word, and the state is still good for the right one.
      expect((await api("GET", returnUrl, undefined, "8.8.8.8")).headers).toMatchObject({ location: "/faucet?builder=state" });
      const back = await api("GET", returnUrl, undefined, "7.7.7.7", cookie.split(";")[0]);
      expect(back.headers!["set-cookie"]).toMatch(/^faucet_github=; Max-Age=0/);
      expect(back.status).toBe(302);
      const place = new URL(back.headers!.location!, "https://x");
      expect(place.pathname).toBe("/faucet");
      expect(place.searchParams.get("builder")).toBe("queued");
      const ticket = (await get(`/api/faucet/ticket/${place.searchParams.get("ticket")}`)).body as Obj;
      expect(ticket).toMatchObject({ status: "queued", to: bob, amount: (100n * 10n ** 18n).toString() });
      expect(JSON.stringify([start, back, ticket])).not.toContain(builder.clientSecret);
      const info = (await get("/api/faucet")).body as Obj;
      expect(info.builder).toEqual({ on: true, amount: (100n * 10n ** 18n).toString(), perAccountSeconds: 604800, minAccountAgeDays: 30, maxPerDay: 200 });
    });

    it("starts only from this site's own page: Sec-Fetch-Site must be same-origin or none, or absent, and any other value goes back to the page with a code", async () => {
      const { api } = await boot(chain(), { faucet: true, builder, githubFetch: github });
      const start = async (site?: string) => api("GET", await startOf(api, BOBKEY), undefined, "5.5.5.5", undefined, site);
      for (const site of [undefined, "same-origin", "none"]) {
        const ok = await start(site);
        expect(new URL(ok.headers!.location!).origin, String(site)).toBe("https://github.com");
        expect(ok.headers!["set-cookie"], String(site)).toMatch(/^faucet_github=/);
      }
      for (const site of ["cross-site", "same-site", "", "Cross-Site", "same-origin, cross-site", "other"]) {
        const refused = await start(site);
        expect(refused.status, site).toBe(302);
        expect(refused.headers!.location, site).toBe("/faucet?builder=origin");
        expect(refused.headers!["set-cookie"], site).toBeUndefined();
      }
      // The return comes from GitHub, so it is cross-site by nature and is not held to this rule.
      expect((await api("GET", "/api/faucet/github/callback?code=a&state=nope", undefined, "5.5.5.5", undefined, "cross-site")).headers!.location).toBe("/faucet?builder=state");
    });

    it("starts only for a visit: a Sec-Fetch-Mode that is present and is not navigate (an image, a frame, a script) is turned away with a code and no cookie", async () => {
      const { api } = await boot(chain(), { faucet: true, builder, githubFetch: github });
      const start = async (mode?: string, site?: string) => api("GET", await startOf(api, BOBKEY), undefined, "5.5.5.5", undefined, site, mode);
      for (const mode of [undefined, "navigate"]) expect(new URL((await start(mode)).headers!.location!).origin, String(mode)).toBe("https://github.com");
      expect(new URL((await start("navigate", "same-origin")).headers!.location!).origin).toBe("https://github.com");
      for (const mode of ["no-cors", "cors", "same-origin", "websocket", "nested-navigate", "", "Navigate"]) {
        const refused = await start(mode, "same-origin");
        expect(refused.status, mode).toBe(302);
        expect(refused.headers!.location, mode).toBe("/faucet?builder=origin");
        expect(refused.headers!["set-cookie"], mode).toBeUndefined();
      }
      // The return is a visit too, but it is not held to this rule.
      expect((await api("GET", "/api/faucet/github/callback?code=a&state=nope", undefined, "5.5.5.5", undefined, undefined, "no-cors")).headers!.location).toBe("/faucet?builder=state");
    });

    it("answers the two routes at their exact path only: another spelling (case, percent-encoding, a slash after) is a 404 that never reaches the sign-in", async () => {
      const { api, faucet } = await boot(chain(), { faucet: true, builder, githubFetch: github });
      const started = vi.spyOn(faucet, "builderStartSigned"), returned = vi.spyOn(faucet, "builderCallback");
      for (const path of [
        "/api/faucet/github/CALLBACK?code=a&state=b", "/api/faucet/github/%63allback?code=a&state=b", "/api/faucet/github/Callback?code=a&state=b", "/api/Faucet/github/callback?code=a&state=b",
        "/api/faucet/GITHUB/callback?code=a&state=b", "/api/faucet/%67ithub/callback?code=a&state=b", "/api/faucet/github/callback/?code=a&state=b",
        `/api/faucet/github/START?address=${BOB}`, `/api/faucet/github/%73tart?address=${BOB}`, `/api/FAUCET/github/start?address=${BOB}`, `/api/faucet/github/start/?address=${BOB}`, "/api/faucet/github", "/api/faucet/github/",
      ]) {
        const a = await api("GET", path);
        expect(a.status, path).toBe(404);
        expect(a.headers?.location, path).toBeUndefined();
        expect((await api("POST", path, "{}")).status, path).toBe(404);
      }
      expect(started).not.toHaveBeenCalled();
      expect(returned).not.toHaveBeenCalled();
      expect((await api("GET", "/api/faucet/github/callback?code=a&state=b")).status).toBe(302);
      expect(returned).toHaveBeenCalledTimes(1);
    });

    it("sends a state that is no good back to the page, and takes only GET", async () => {
      const { api } = await boot(chain(), { faucet: true, builder, githubFetch: github });
      expect((await api("GET", "/api/faucet/github/callback?code=abc&state=nope")).headers!.location).toBe("/faucet?builder=state");
      expect((await api("GET", "/api/faucet/github/start?address=zzz")).headers!.location).toBe("/faucet?builder=signature");
      expect((await api("GET", `/api/faucet/github/start?address=${bob}`)).headers!.location).toBe("/faucet?builder=signature");
      expect((await api("GET", (await startOf(api, BOBKEY)).replace(/signature=0x[0-9a-f]{2}/, "signature=0x00"))).headers!.location).toBe("/faucet?builder=signature");
      expect((await api("POST", "/api/faucet/github/start", "{}")).status).toBe(405);
      expect((await api("GET", "/api/faucet/github/other")).status).toBe(404);
    });

    it("says the grant is off, on the page, when no GitHub app is set", async () => {
      const { api, get } = await boot(chain(), { faucet: true });
      expect((await api("GET", `/api/faucet/github/start?address=${BOB}`)).headers!.location).toBe("/faucet?builder=off");
      expect((await api("GET", "/api/faucet/github/callback?code=a&state=b")).headers!.location).toBe("/faucet?builder=off");
      expect(((await get("/api/faucet")).body as Obj).builder).toMatchObject({ on: false });
    });
  });

  it("shows, on GET, whether it is on, its address and balance, and what it gives, with exactly its fields", async () => {
    const c = chain();
    expect(c.blocks.length - 1).toBeGreaterThan(2); // the newest block is not the final one below
    const on = await (await boot(c, { faucet: true, finalized: 2 })).get("/api/faucet");
    expect(on.status).toBe(200);
    same(on.body, FIELDS.faucetInfo);
    // The balance is named by the block it was read at: the final head (reth's finalized block, 2 here), not the newest block. With no database store (the file's way) no count of today's payouts is possible: null, not 0.
    expect(on.body).toEqual({ on: true, address: FAUCET_ADDRESS, balance: (1000n * 10n ** 18n).toString(), balanceBlock: 2, amount: (10n ** 18n).toString(), perAddressSeconds: 86400, oncePerAddress: false, networkLimits: false, swapUrl: null, perIpSeconds: 600, maxPerHour: 5000, queue: 0, batch: 100, sentToday: null, finalToday: null, beingProven: null, captcha: null, builder: { on: false, amount: null, perAccountSeconds: null, minAccountAgeDays: null, maxPerDay: null } });
    await reth?.close(); await ledger?.close();
    const off = await (await boot(chain())).get("/api/faucet");
    expect(off.body).toEqual({ on: false, address: null, balance: null, balanceBlock: null, amount: (10n ** 18n).toString(), perAddressSeconds: 86400, oncePerAddress: false, networkLimits: false, swapUrl: null, perIpSeconds: 600, maxPerHour: 5000, queue: 0, batch: 100, sentToday: null, finalToday: null, beingProven: null, captcha: null, builder: { on: false, amount: null, perAccountSeconds: null, minAccountAgeDays: null, maxPerDay: null } });
  });

  describe("the page pass", () => {
    const solved = (cdata: (token: string) => string): typeof fetch => (async (_url: unknown, init?: RequestInit) => new Response(JSON.stringify({ success: true, cdata: cdata(new URLSearchParams(String(init?.body)).get("response")!) }))) as typeof fetch;

    it("is given on GET with the faucet's fields, and is a new one each time", async () => {
      const { get } = await boot(chain(), { faucet: true, pagePassFetch: solved((t) => t) });
      const a = (await get("/api/faucet")).body as Obj, b = (await get("/api/faucet")).body as Obj;
      expect(a.pagePass).toMatch(/^[A-Za-z0-9_-]{1,255}$/);
      expect(b.pagePass).not.toBe(a.pagePass);
      expect(Object.keys(a).filter((k) => k !== "pagePass")).toEqual([...FIELDS.faucetInfo]);
    });

    it("is read from the body of a claim as `pagePass`, and refuses a claim without one in plain words", async () => {
      const { api, get } = await boot(chain(), { faucet: true, pagePassFetch: solved((t) => t) });
      const post = (who: PrivateKeyAccount, body: object) => ask(api, who, "9.9.9.9", body);
      expect(await post(BOBKEY, { captcha: "x" })).toMatchObject({ status: 403, body: { error: "Open the faucet page and try again.", reason: "page-pass" } });
      const given = ((await get("/api/faucet")).body as { pagePass: string }).pagePass;
      expect(await post(BOBKEY, { captcha: given, pagePass: given })).toMatchObject({ status: 202 });
      expect(await post(ALICEKEY, { captcha: given, pagePass: given })).toMatchObject({ status: 403, body: { reason: "page-pass" } });
    });

    it("is not in the answer when the setting is off", async () => {
      const { get } = await boot(chain(), { faucet: true });
      expect(Object.keys((await get("/api/faucet")).body as Obj)).not.toContain("pagePass");
    });
  });

  it("says no block, and the newest block's balance, when reth cannot name the final block", async () => {
    const { get } = await boot(chain(), { faucet: true, finalized: "unreadable" });
    expect((await get("/api/faucet")).body).toMatchObject({ on: true, balance: (1000n * 10n ** 18n).toString(), balanceBlock: null });
  });

  it("says how many payouts were sent today, how many are final, and how many are being proven, from the store", async () => {
    const asked: number[] = [];
    const store: FaucetStore = { load: () => ({ addresses: [], ips: [], hourly: [], tickets: [] }), save: async () => true, payouts: async (from) => { asked.push(from); return { sent: 42, final: 40, beingProven: 2 }; } };
    const { get } = await boot(chain(), { faucet: true, store });
    expect(await get("/api/faucet")).toMatchObject({ status: 200, body: { sentToday: 42, finalToday: 40, beingProven: 2, batch: 100 } });
    // asked from 00:00 UTC of today
    expect(asked[0]! % 86400_000).toBe(0);
    expect(Date.now() - asked[0]!).toBeLessThan(86400_000);
  });

  it("gives a faucet that cannot read its balance no balance and no block, and still answers", async () => {
    const { get } = await boot(chain(), { faucet: true });
    await reth?.close();
    expect((await get("/api/faucet")).body).toMatchObject({ on: true, balance: null, balanceBlock: null, batch: 100 });
  });

  it("says in the status whether the faucet is on", async () => {
    expect(((await (await boot(chain(), { faucet: true })).get("/api/status")).body as Obj).faucet).toEqual({ on: true });
    await reth?.close(); await ledger?.close();
    expect(((await (await boot(chain())).get("/api/status")).body as Obj).faucet).toEqual({ on: false });
  });

  it("answers 405 to other methods", async () => {
    const { api } = await boot(chain(), { faucet: true });
    for (const m of ["PUT", "DELETE", "PATCH"]) expect((await api(m, "/api/faucet")).status).toBe(405);
    expect((await api("POST", "/api/faucet/extra", "{}")).status).toBe(404);
  });

  it("shows the quantum amount in GET /api/faucet when it is set, and no quantum key when it is not", async () => {
    const quantum = { amountWei: 5n * 10n ** 18n, accounts: { accountsAmong: async () => ({ through: null, accounts: new Set<string>() }) } };
    const on = (await (await boot(chain(), { faucet: true, quantum })).api("GET", "/api/faucet")).body as Obj;
    // The link is the Swap's Quantum Safe page (the default Swap), and with no account to ask the chain about there is no gas figure.
    expect(on.quantum).toEqual({ on: true, amount: (5n * 10n ** 18n).toString(), url: "https://swap.ostia.testnet.romeprotocol.xyz/quantum-safe", transferGas: null });
    const off = (await (await boot(chain(), { faucet: true })).api("GET", "/api/faucet")).body as Obj;
    expect(off.quantum).toBeUndefined();
  });

  it("says in GET /api/faucet that direct claims are on exactly where the quantum amount is set", async () => {
    const quantum = { amountWei: 5n * 10n ** 18n, accounts: { accountsAmong: async () => ({ through: null, accounts: new Set<string>() }) } };
    const on = (await (await boot(chain(), { faucet: true, quantum })).api("GET", "/api/faucet")).body as Obj;
    expect(on.direct).toBe(true);
    await reth?.close(); await ledger?.close();
    const off = (await (await boot(chain(), { faucet: true })).api("GET", "/api/faucet")).body as Obj;
    expect(off.direct).toBeUndefined();
  });

  describe("what the page needs to word the Quantum Safe account's transfer", () => {
    const MADE = "0x" + "ce".repeat(20);
    const quantum = { amountWei: 5n * 10n ** 18n, accounts: { accountsAmong: async () => ({ through: null, accounts: new Set<string>() }) } };
    const rest = (items: { account: string }[]) => ({ activity: async () => ({ accounts: { items } }), accountsAmong: quantum.accounts.accountsAmong }) as unknown as QuantumRest;

    it("gives the link to the Swap's Quantum Safe page and reth's estimate of a transfer of the quantum amount to the newest account, as a decimal string", async () => {
      const { api } = await boot(chain(), { faucet: true, quantum, quantumRest: rest([{ account: MADE }]), swapUrl: "https://swap.example.org" });
      expect(((await api("GET", "/api/faucet")).body as Obj).quantum).toEqual({ on: true, amount: (5n * 10n ** 18n).toString(), url: "https://swap.example.org/quantum-safe", transferGas: "21202" });
    });

    it("asks reth for the estimate with the faucet's address, the account and the quantum amount", async () => {
      const estimated: unknown[] = [];
      const { api } = await boot(chain(), { faucet: true, quantum, quantumRest: rest([{ account: MADE }]), estimated });
      await api("GET", "/api/faucet");
      expect(estimated).toEqual([{ from: FAUCET_ADDRESS, to: MADE, value: "0x" + (5n * 10n ** 18n).toString(16) }]);
    });

    it("says null for the gas when reth cannot estimate it, when no account is made yet, or when the accounts cannot be read, and still answers", async () => {
      for (const o of [{ quantumRest: rest([{ account: MADE }]), estimateFails: true }, { quantumRest: rest([]) }, { quantumRest: ({ activity: async () => { throw new Error("database down"); } }) as unknown as QuantumRest }]) {
        const { api } = await boot(chain(), { faucet: true, quantum, ...o });
        const a = await api("GET", "/api/faucet");
        expect(a.status).toBe(200);
        expect((a.body as Obj).quantum).toMatchObject({ on: true, transferGas: null });
        await reth?.close(); await ledger?.close();
      }
    });

    it("asks reth for no estimate, and shows no quantum key, when the faucet gives no quantum amount", async () => {
      const { api } = await boot(chain(), { faucet: true, quantumRest: rest([{ account: MADE }]) });
      expect(((await api("GET", "/api/faucet")).body as Obj).quantum).toBeUndefined();
      expect(reth!.calls).not.toContain("eth_estimateGas");
    });
  });

  it("never lets the key into an answer", async () => {
    const { api } = await boot(chain(), { faucet: true });
    const text = JSON.stringify([await ask(api, BOBKEY), await ask(api, BOBKEY), await api("GET", "/api/faucet"), await api("GET", "/api/status")]);
    expect(text).not.toContain(FAUCET_KEY.slice(2));
  });
});

describe.skipIf(!TEST_URL)("the rest of the routes", () => {
  it("answers 404 or 405 elsewhere", async () => {
    const { api } = await boot(chain());
    expect((await api("POST", "/api/status")).status).toBe(405);
    expect((await api("GET", "/api/nothing")).status).toBe(404);
  });

  it("answers 404 for names that every object has, and never reads them as routes", async () => {
    const { api } = await boot(chain());
    for (const name of ["constructor", "__proto__", "toString", "hasOwnProperty", "valueOf"]) {
      expect(await api("GET", `/api/${name}`)).toEqual({ status: 404, body: { error: "No such route." } });
      expect((await api("GET", `/api/${name}/x`)).status).toBe(404);
    }
  });

  it("answers 400 for a target that is not a path, and does not throw", async () => {
    const { api } = await boot(chain());
    for (const target of ["//", "///", "//x/api/status"]) expect((await api("GET", target)).status).toBe(400);
  });

  it("answers 502, naming nothing internal, when reth fails mid-request", async () => {
    const { get } = await boot(chain());
    await reth!.close();
    const { status, body } = await get(`/api/tx/${txHash(2, 0)}`);
    expect(status).toBe(502);
    expect(JSON.stringify(body)).not.toMatch(/127\.0\.0\.1|fetch/);
  });
});

describe.skipIf(!TEST_URL)("tokens that no block created", () => {
  const unheld = () => {
    const c = new FakeChain();
    c.tokens.set(TOKEN, ["Token A", "TKA", 18]);
    c.add({ txs: 3 }); // three transfers to a token that no block created
    return c;
  };
  const tokenCalls = () => reth!.calls.filter((m) => m === "eth_call").length;

  it("asks reth for the token once, however many transfers of a block go to it, and once more for nothing", async () => {
    const { get } = await boot(unheld());
    const first = (await get("/api/block/1")).body as Obj;
    expect(first.transactions.map((t: Obj) => t.transfer.symbol)).toEqual(["TKA", "TKA", "TKA"]);
    expect(tokenCalls()).toBe(3); // name, symbol, decimals: one set, not three
    await get("/api/block/1");
    await get(`/api/tx/${txHash(1, 0)}`);
    expect(tokenCalls()).toBe(3);
  });

  it("keeps a token's details for as long as the process runs, and asks again after a failed read", async () => {
    const c = unheld();
    const { get } = await boot(c);
    const symbol = async () => ((await get("/api/block/1")).body as Obj).transactions[0].transfer.symbol;
    expect(await symbol()).toBe("TKA");
    c.tokens.set(TOKEN, ["Token B", "TKB", 18]);
    expect(await symbol()).toBe("TKA");
  });
});

describe.skipIf(!TEST_URL)("what the server touches", () => {
  it("calls only listed methods on reth and only the ledger end on Canton: the block records are the indexer's to read", async () => {
    const { get, api } = await boot(chain(), { faucet: true });
    ledger!.requests.length = 0; // what the test's own fixture read is not the server's
    const who = privateKeyToAccount(generatePrivateKey());
    const message = ((await api("GET", `/api/faucet/challenge?address=${who.address}&kind=regular`)).body as { message: string }).message;
    await api("POST", "/api/faucet", JSON.stringify({ message, signature: await who.signMessage({ message }) }));
    for (const t of ["/api/faucet", "/api/faucet/challenge?address=" + BOB + "&kind=regular", "/api/status", "/api/block/2", "/api/block/3", "/api/block/0", `/api/tx/${txHash(2, 0)}`, `/api/address/${TOKEN}`, `/api/search?q=${hashOf(1)}`]) await get(t);
    expect(reth!.calls.length).toBeGreaterThan(5);
    for (const m of reth!.calls) expect(ALLOWED_METHODS.has(m)).toBe(true);
    const seen = ledger!.requests.map((r) => `${r.method} ${r.path}`);
    expect(new Set(seen)).toEqual(new Set(["GET /v2/state/ledger-end"]));
  });

  it("never lets a party id other than the two signers into any answer", async () => {
    const { get } = await boot(chain());
    const search = `/api/search?q=${encodeURIComponent(updateIdOf(2))}`;
    for (const t of ["/api/status", "/api/block/0", "/api/block/1", "/api/block/2", "/api/block/3", `/api/tx/${txHash(2, 0)}`, `/api/address/${TOKEN}`, search, `/api/search?q=${BOB}`, `/api/search?q=${"1220" + "00".repeat(32)}`]) {
      const text = JSON.stringify((await get(t)).body);
      expect(text).not.toMatch(/builder::|reader::/);
    }
  });
});
