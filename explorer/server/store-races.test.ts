import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { keccak256, parseTransaction, type Hex } from "viem";
import { generatePrivateKey } from "viem/accounts";
import { checkRequired, makeDatabase, TEST_URL, type TestDatabase } from "./db/testing.ts";
import { createFaucet, type Faucet, type Ticket } from "./faucet.ts";
import { clientHasher, databaseFaucetStore } from "./faucet-store.ts";
import { advisoryLeader, FAUCET_LOCK, TRACKER_LOCK, type Leader } from "./leader.ts";
import { createReth, RethError } from "./reth.ts";
import { createTracker, type Entry } from "./tracker.ts";
import { databaseTrackerStore } from "./tracker-store.ts";
import { startFakeReth, type FakeReth } from "../test/fake-reth.ts";
import type { Pool } from "pg";

checkRequired();
vi.setConfig({ testTimeout: 30000 });

const COIN = 10n ** 18n;
const KEY = generatePrivateKey();
const addr = (n: number) => "0x" + n.toString(16).padStart(40, "0");
const hashOf = (n: number) => "0x" + n.toString(16).padStart(64, "0");

let db: TestDatabase;
let dir: string;
const closers: Array<() => Promise<unknown>> = [];
beforeEach(async () => {
  db = await makeDatabase(true);
  dir = mkdtempSync(join(tmpdir(), "races-"));
  for (const m of ["log", "error", "warn", "info"] as const) vi.spyOn(console, m).mockImplementation(() => {});
});
afterEach(async () => {
  vi.restoreAllMocks();
  for (const c of closers.splice(0).reverse()) await c().catch(() => undefined);
  rmSync(dir, { recursive: true, force: true });
  await db.drop();
});

/** A pool whose connections run `before` ahead of every statement that matches, so a test can change things while a write is in flight. */
function spied(pool: Pool, match: RegExp, before: (sql: string) => void | Promise<void>): Pool {
  return new Proxy(pool, {
    get(target, prop) {
      if (prop === "connect") {
        return async () => {
          const c = await target.connect();
          return new Proxy(c, {
            get(ct, cp) {
              if (cp === "query") return async (sql: unknown, ...rest: unknown[]) => { if (typeof sql === "string" && match.test(sql)) await before(sql); return (ct.query as (...a: unknown[]) => unknown)(sql, ...rest); };
              const v = (ct as never as Record<string | symbol, unknown>)[cp];
              return typeof v === "function" ? (v as (...a: unknown[]) => unknown).bind(ct) : v;
            },
          });
        };
      }
      const v = (target as never as Record<string | symbol, unknown>)[prop];
      return typeof v === "function" ? (v as (...a: unknown[]) => unknown).bind(target) : v;
    },
  });
}

const d = TEST_URL ? describe : describe.skip;

d("a change made while a write is in flight is not lost", () => {
  it("the tracker's store writes the entry's final state at the next save", async () => {
    const e: Entry = { hash: hashOf(1), raw: "0x" + "02".repeat(30), from: addr(7), nonce: 0, state: "pending", reason: null, block: null, blockHash: null, updateId: null, attempts: 1, refused: 0, addedAt: 1000, lastSendAt: 1000, settledAt: null, via: "rpc" };
    let armed = true;
    const store = databaseTrackerStore(spied(db.pool, /insert into tracked_transactions/, () => {
      if (!armed) return;
      armed = false;
      e.state = "final"; e.block = 5; e.settledAt = 2000; e.raw = null; // the poll moves the entry while the insert is on its way
    }), 100);
    await store.load();
    await store.save([e]);
    await store.save([e]);
    const row = (await db.pool.query("select state, open, raw is null as no_raw from tracked_transactions")).rows[0];
    expect(row).toEqual({ state: "final", open: false, no_raw: true });
    expect((await db.pool.query("select state from tx_lifecycle")).rows[0]).toEqual({ state: "final" });
  });

  it("the faucet's store writes the ticket's final state at the next save", async () => {
    const t: Ticket = { id: "ab".repeat(12), to: addr(9), ip: null, at: 1000, status: "queued", hash: null, block: null, reason: null, tries: 0 };
    let armed = true;
    const store = databaseFaucetStore(spied(db.pool, /insert into faucet_requests/, () => {
      if (!armed) return;
      armed = false;
      t.status = "failed"; t.reason = "the coins ran out";
    }), COIN);
    await store.load({ now: 2000, addressMs: 1000, ipMs: 1000, max: 100 });
    await store.save([t], () => ({ addresses: [], ips: [], hourly: [] }));
    await store.save([t], () => ({ addresses: [], ips: [], hourly: [] }));
    expect((await db.pool.query("select state, reason, counts from faucet_requests")).rows[0]).toEqual({ state: "failed", reason: "the coins ran out", counts: false });
  });
});

d("the faucet on a shared database", () => {
  const fakeFor = async (raws: string[]): Promise<FakeReth> => {
    const fake = await startFakeReth({
      eth_getTransactionCount: () => "0x" + (3 + raws.length).toString(16),
      eth_getBlockByNumber: () => ({ number: "0x1", hash: hashOf(1), parentHash: hashOf(0), timestamp: "0x1", gasUsed: "0x0", gasLimit: "0x1c9c380", baseFeePerGas: "0x7", miner: addr(0), stateRoot: hashOf(2), transactions: [] }),
      eth_getCode: "0x", eth_gasPrice: "0x3b9aca07", eth_maxPriorityFeePerGas: "0x3b9aca00", eth_getBalance: () => "0x" + (10n ** 30n).toString(16),
      eth_getTransactionByHash: () => null,
      eth_sendRawTransaction: (p: unknown[]) => { raws.push(p[0] as string); return keccak256(p[0] as Hex); },
    });
    closers.push(() => fake.close());
    return fake;
  };
  async function faucetOn(reth: { url: string }, pool: Pool = db.pool, leader?: (real: Leader) => Leader, balance?: () => string, extra: { tracker?: boolean; sendRaw?: (send: (raw: string) => Promise<string>, raw: string) => Promise<string> } = {}): Promise<Faucet> {
    const real = createReth(reth.url, 5000);
    const real_ = advisoryLeader({ connectionString: db.url }, FAUCET_LOCK);
    // A tracker that does what the real one does with the bytes it is handed: it sends them to reth.
    const held = new Set<string>();
    const tracker = extra.tracker ? { track: (raw: string, hash: string) => { held.add(hash); void real.sendRaw(raw as Hex).catch(() => undefined); }, state: (h: string) => (held.has(h) ? ({ state: "final" } as never) : undefined), admit: () => null } : undefined;
    const f = createFaucet({
      key: KEY, chainId: 770101, amountWei: COIN, perAddressSeconds: 86400, perIpSeconds: 600, maxPerHour: 100000, batch: 5, queueMax: 5000, stateFile: null, captcha: null, tracker,
      reth: { ...(balance ? { ...real, balance: async () => BigInt(balance()) } : real), ...(extra.sendRaw ? { sendRaw: (raw: string) => extra.sendRaw!((r) => real.sendRaw(r), raw) } : {}) },
      store: databaseFaucetStore(pool, COIN), leader: leader ? leader(real_) : real_, clientKeyHash: clientHasher(Buffer.alloc(32, 9)),
    });
    await f.ready();
    closers.push(() => f.close());
    return f;
  }
  const paid = (raws: string[]) => raws.map((r) => parseTransaction(r as Hex).to);

  it("a lookup on the leader before its catch-up does not hide the request from it", async () => {
    const raws: string[] = [];
    const fake = await fakeFor(raws);
    const a = await faucetOn(fake);
    const b = await faucetOn(fake);
    await a.process(); // a takes the lead
    const r = await b.request(addr(1), { ip: "8.8.1.1" });
    expect(r.status).toBe(202);
    const id = (r.body as { ticket: string }).ticket;
    expect((await a.find(id))?.status).toBe("queued"); // the page polls and the balancer sends it to the leader
    for (let i = 0; i < 8; i++) await a.process();
    expect(paid(raws)).toEqual([addr(1)]);
  });

  it("a lookup in a store does not mark the row as written, and the store lists the queued rows apart from its changes", async () => {
    const raws: string[] = [];
    const fake = await fakeFor(raws);
    const b = await faucetOn(fake);
    const store = databaseFaucetStore(db.pool, COIN);
    await store.load({ now: Date.now(), addressMs: 1000, ipMs: 1000, max: 100 });
    const r = await b.request(addr(2), { ip: "8.8.2.1" });
    expect(r.status).toBe(202);
    const id = (r.body as { ticket: string }).ticket;
    expect((await store.find!(id))?.status).toBe("queued");
    expect((await store.changes!()).map((t) => t.id)).toEqual([id]);
    expect((await store.changes!()).length).toBe(0);
    expect((await store.queued!()).map((t) => t.id)).toEqual([id]);
  });

  it("a ticket made in memory and the same ticket read back sign the same, so an idle leader writes nothing", async () => {
    const raws: string[] = [];
    const fake = await fakeFor(raws);
    let inserts = 0;
    const counting = spied(db.pool, /insert into faucet_requests/, () => { inserts++; });
    const a = await faucetOn(fake, counting);
    expect((await a.request(addr(3), { ip: "8.8.3.1" })).status).toBe(202);
    await a.process();
    await a.flush();
    expect((await db.pool.query("select state from faucet_requests")).rows).toEqual([{ state: "sent" }]);
    for (let i = 0; i < 2; i++) await a.process(); // let the write of the sent ticket and its read back settle
    const before = inserts;
    for (let i = 0; i < 6; i++) await a.process();
    expect(inserts).toBe(before);
  });

  it("a hand-over between a follower's read and its lock pays each request once", async () => {
    const raws: string[] = [];
    const fake = await fakeFor(raws);
    const a = await faucetOn(fake);
    let armed = false, a2: Promise<void> | null = null;
    const b = await faucetOn(fake, db.pool, (real) => ({
      isLeader: async () => {
        if (armed) { armed = false; await a.process(); await a.close(); a2 = Promise.resolve(); } // the old leader pays and gives the lock up inside the new one's pass
        return real.isLeader();
      },
      release: () => real.release(),
    }));
    await a.process(); // a takes the lead
    for (let i = 1; i <= 3; i++) expect((await b.request(addr(i), { ip: `8.8.${i}.1` })).status).toBe(202);
    await b.process(); // one follower pass: b reads the three requests as queued
    armed = true;
    await b.process();
    for (let i = 0; i < 5; i++) await b.process();
    expect(a2).not.toBeNull();
    expect(raws.length).toBe(3);
    expect(new Set(paid(raws)).size).toBe(3);
  });

  it("does not send a batch whose signed bytes the database refused, and pays no one twice after a restart", async () => {
    const raws: string[] = [];
    const fake = await fakeFor(raws);
    let fail = false;
    const flaky = spied(db.pool, /insert into faucet_requests/, () => { if (fail) throw new Error("the database is down"); });
    const a = await faucetOn(fake, flaky);
    for (let i = 1; i <= 3; i++) expect((await a.request(addr(i), { ip: `8.8.${i}.1` })).status).toBe(202);
    await a.flush();
    fail = true;
    await a.process();
    expect(raws).toEqual([]); // nothing went out
    fail = false;
    await a.close();
    // A restart: the new instance has the requests queued, with no signed bytes, and pays each once.
    const b = await faucetOn(fake);
    for (let i = 0; i < 5; i++) await b.process();
    expect(paid(raws).sort()).toEqual([addr(1), addr(2), addr(3)]);
    const rows = (await db.pool.query("select state from faucet_requests")).rows;
    expect(rows.every((r) => r.state === "sent" || r.state === "final")).toBe(true);
  });

  /** The paid addresses, one entry for each distinct signed transfer reth was handed. */
  const distinctPaid = (raws: string[]) => paid([...new Set(raws)]);

  it("a leader that loses the lock before its first send does not write over the new leader's sent rows, and a second hand-over pays each request once", async () => {
    const raws: string[] = [];
    const fake = await fakeFor(raws);
    let realA: Leader | null = null, armed = false, calls = 0;
    const a = await faucetOn(fake, db.pool, (real) => {
      realA = real;
      return {
        isLeader: async () => {
          if (armed && ++calls === 2) { // the pre-send check: the lock is gone, and another instance takes the lead inside this pass
            armed = false;
            await real.release();
            await b.process();
            await b.flush();
            return false;
          }
          return real.isLeader();
        },
        release: () => real.release(),
      };
    }, undefined, { tracker: true });
    const b: Faucet = await faucetOn(fake, db.pool, undefined, undefined, { tracker: true });
    expect(realA).not.toBeNull();
    await a.process(); // a takes the lead
    for (let i = 1; i <= 3; i++) expect((await a.request(addr(i), { ip: `8.8.${i}.1` })).status).toBe(202);
    await a.flush();
    armed = true; calls = 0;
    await a.process(); // signs and saves the batch, then finds the lock gone
    await a.flush();
    const rows = (await db.pool.query("select state, tx_hash is not null as has_hash from faucet_requests order by requested_at")).rows;
    expect(rows.map((r) => [["sent", "final"].includes(r.state), r.has_hash])).toEqual([[true, true], [true, true], [true, true]]); // b's rows are not moved back to queued
    await b.close(); // a second hand-over before b's rows are final
    for (let i = 0; i < 6; i++) await a.process();
    await a.flush();
    expect(distinctPaid(raws).sort()).toEqual([addr(1), addr(2), addr(3)]);
    expect(new Set(raws).size).toBe(3);
  });

  it("a leader that loses the lock in the middle of a batch leaves the unsent rows as the new leader found them", async () => {
    const raws: string[] = [];
    const fake = await fakeFor(raws);
    let realA: Leader | null = null, armed = false, sends = 0;
    const a: Faucet = await faucetOn(fake, db.pool, (real) => { realA = real; return real; }, undefined, {
      tracker: true,
      sendRaw: async (send, raw) => {
        if (!armed) return send(raw);
        if (++sends === 1) return send(raw);
        // the second send: the lock is gone, another instance takes the lead, and reth refuses this transfer
        armed = false;
        await realA!.release();
        await b.process();
        await b.flush();
        throw new RethError("transaction underpriced", true);
      },
    });
    const b: Faucet = await faucetOn(fake, db.pool, undefined, undefined, { tracker: true });
    await a.process();
    for (let i = 1; i <= 3; i++) expect((await a.request(addr(i), { ip: `8.8.${i}.1` })).status).toBe(202);
    await a.flush();
    armed = true;
    await a.process();
    await a.flush();
    const rows = (await db.pool.query("select state, tx_hash is not null as has_hash from faucet_requests order by requested_at")).rows;
    expect(rows.every((r) => ["sent", "final"].includes(r.state) && r.has_hash)).toBe(true);
    await b.close();
    for (let i = 0; i < 6; i++) await a.process();
    await a.flush();
    expect(distinctPaid(raws).sort()).toEqual([addr(1), addr(2), addr(3)]);
    expect(new Set(raws).size).toBe(3);
  });

  it("a read takes a row that committed late, with a time behind rows already read", async () => {
    const lim = () => ({ addresses: [], ips: [], hourly: [] });
    const t = (n: number): Ticket => ({ id: n.toString(16).padStart(24, "0"), to: addr(n), ip: null, at: 1000 + n, status: "queued", hash: null, block: null, reason: null, tries: 0 });
    const writer = databaseFaucetStore(db.pool, COIN), reader = databaseFaucetStore(db.pool, COIN);
    await writer.load({ now: 2000, addressMs: 1000, ipMs: 1000, max: 100 });
    await reader.load({ now: 2000, addressMs: 1000, ipMs: 1000, max: 100 });
    await writer.save([t(1), t(2)], lim);
    expect((await reader.changes!()).length).toBe(2);
    // a transaction that began 30 seconds before it committed: its row carries the time of its start
    await db.pool.query("update faucet_requests set reason = 'late', updated_at = now() - interval '30 seconds' where ticket = '00000000-0000-0000-0000-000100000000'");
    expect((await reader.changes!()).map((x) => x.reason)).toEqual(["late"]);
  });

  it("the store never moves a row back from sent to queued, or drops a sent row's hash and nonce", async () => {
    const raws: string[] = [];
    const fake = await fakeFor(raws);
    const lim = () => ({ addresses: [], ips: [], hourly: [] });
    const t: Ticket = { id: "cd".repeat(12), to: addr(9), ip: null, at: 1000, status: "queued", hash: hashOf(5), block: null, reason: null, tries: 0, nonce: 7, raw: "0x" + "02".repeat(30) };
    const stale = databaseFaucetStore(db.pool, COIN), fresh = databaseFaucetStore(db.pool, COIN);
    await stale.load({ now: 2000, addressMs: 1000, ipMs: 1000, max: 100 });
    await fresh.load({ now: 2000, addressMs: 1000, ipMs: 1000, max: 100 });
    await stale.save([t], lim); // queued with its bytes
    await fresh.save([{ ...t, status: "sent", raw: null, sentNonce: 7 }], lim); // the new leader's copy
    t.raw = null; t.hash = null; t.nonce = null; // the old leader's late reset
    await stale.save([t], lim);
    expect((await db.pool.query("select state, tx_hash is not null as has_hash, sent_nonce::int as sent_nonce from faucet_requests")).rows).toEqual([{ state: "sent", has_hash: true, sent_nonce: 7 }]);
    // the stale store learns what the database says at its next read, although the refused write left no newer time on the row
    const back = await stale.changes!();
    expect(back.map((x) => [x.id, x.status])).toEqual([[t.id, "sent"]]);
    // a settled row stays settled
    await fresh.save([{ ...t, status: "final", block: 4, hash: hashOf(5), sentNonce: 7 }], lim);
    await stale.save([{ ...t, status: "sent", hash: hashOf(5), sentNonce: 7 }], lim);
    expect((await db.pool.query("select state from faucet_requests")).rows).toEqual([{ state: "final" }]);
    void raws; void fake;
  });

  it("a new leader reads every open row in full, so a row that committed late and was missed by the windowed read is not signed again", async () => {
    const raws: string[] = [];
    const fake = await fakeFor(raws);
    const a = await faucetOn(fake);
    const b = await faucetOn(fake);
    await a.process(); // a takes the lead
    for (let i = 1; i <= 2; i++) expect((await a.request(addr(i), { ip: `8.8.${i}.1` })).status).toBe(202);
    await a.flush();
    await b.process(); // b reads them as queued
    await a.process(); // a signs and sends them
    await a.flush();
    expect(raws.length).toBe(2);
    // a's writes reached the database with times far behind what b has read (a transaction that was slow to commit)
    await db.pool.query("update faucet_requests set updated_at = now() - interval '10 minutes'");
    await a.close();
    for (let i = 0; i < 6; i++) await b.process();
    expect(raws.length).toBe(2);
    expect(paid(raws).sort()).toEqual([addr(1), addr(2)]);
  });

  it("gives a failed request's limits back on the instance that did not fail it", async () => {
    const raws: string[] = [];
    const fake = await fakeFor(raws);
    let coins = (10n ** 30n).toString();
    const a = await faucetOn(fake, db.pool, undefined, () => coins);
    const b = await faucetOn(fake);
    await a.process();
    coins = "0"; // the leader has no coins: it fails the request
    expect((await b.request(addr(5), { ip: "8.8.5.1" })).status).toBe(202);
    await b.process(); // b reads its own request
    await a.process(); // a reads it and fails it
    expect(raws).toEqual([]);
    await b.process(); // b reads the failure
    expect((await b.request(addr(5), { ip: "8.8.5.1" })).status).toBe(202); // the address and the client may ask again
  });
});

d("the tracker's leader follows a transaction a follower added again", () => {
  it("takes the row that reopens a transaction it holds as dropped", async () => {
    let t = 1_000_000;
    const calls: string[] = [];
    const make = async (name: string) => {
      const reth = {
        block: async () => ({ number: 1 }) as never,
        transaction: async (h: string) => { calls.push(`${name}:${h}`); return { hash: h, blockNumber: null, blockHash: null } as never; },
        rpc: async () => "0x0", sendRaw: async () => hashOf(0),
      };
      const tr = createTracker({ reth, index: { byNumber: () => undefined }, store: databaseTrackerStore(db.pool, 100), leader: advisoryLeader({ connectionString: db.url }, TRACKER_LOCK), saveMs: 10, pollMs: 60000, maxPendingMs: 1000, now: () => t });
      await tr.ready();
      closers.push(() => tr.close());
      return tr;
    };
    const a = await make("a"), b = await make("b");
    const raw = "0x" + "02".repeat(30);
    a.track(raw, hashOf(1), addr(7), 0, "rpc");
    await a.flush();
    await a.poll();
    t += 5000;
    await a.poll(); // a stops following it
    expect(a.state(hashOf(1))?.state).toBe("dropped");
    await a.flush();
    await b.poll(); // b learns that it is dropped
    expect(b.state(hashOf(1))?.state).toBe("dropped");
    b.track(raw, hashOf(1), addr(7), 0, "rpc"); // the wallet sends the same bytes again, through b
    await b.flush();
    calls.length = 0;
    await a.poll();
    expect(a.state(hashOf(1))?.state).toBe("pending");
    await a.poll();
    expect(calls.filter((c) => c.startsWith("a:"))).not.toEqual([]);
  });
});

d("the tracker's limits hold for what an instance adopts", () => {
  const make = async (max: number) => {
    const reth = {
      block: async () => ({ number: 1 }) as never,
      transaction: async (h: string) => ({ hash: h, blockNumber: null, blockHash: null }) as never,
      rpc: async () => "0x0", sendRaw: async () => hashOf(0),
    };
    const tr = createTracker({ reth, index: { byNumber: () => undefined }, store: databaseTrackerStore(db.pool, max), leader: advisoryLeader({ connectionString: db.url }, TRACKER_LOCK), max, saveMs: 10, pollMs: 60000, now: () => 1_000_000 });
    await tr.ready();
    closers.push(() => tr.close());
    return tr;
  };

  it("the leader does not hold more entries than max when a follower adds them, and a follower never marks an open entry dropped", async () => {
    const a = await make(3), b = await make(3), c = await make(3);
    await a.poll(); // a takes the lead
    for (let i = 1; i <= 4; i++) { b.track("0x" + "02".repeat(30), hashOf(i), addr(i), 0, "rpc"); await b.flush(); } // each one reaches the database before the next
    for (let i = 0; i < 2; i++) await a.poll();
    expect(a.size()).toBeLessThanOrEqual(3);
    const before = Number((await db.pool.query("select count(*) from tracked_transactions where state = 'dropped'")).rows[0].count);
    for (let i = 0; i < 2; i++) await c.poll(); // c follows: it takes what is there and does not run the loop
    await c.flush();
    const after = Number((await db.pool.query("select count(*) from tracked_transactions where state = 'dropped'")).rows[0].count);
    expect(after).toBe(before);
  });

  it("a read takes a row that committed late, with a time behind rows already read", async () => {
    const e = (n: number): Entry => ({ hash: hashOf(n), raw: "0x" + "02".repeat(30), from: addr(7), nonce: n, state: "pending", reason: null, block: null, blockHash: null, updateId: null, attempts: 1, refused: 0, addedAt: 1000 + n, lastSendAt: 1000 + n, settledAt: null, via: "rpc" });
    const writer = databaseTrackerStore(db.pool, 100), reader = databaseTrackerStore(db.pool, 100);
    await writer.load(); await reader.load();
    await writer.save([e(1), e(2)]);
    expect((await reader.changes!()).length).toBe(2);
    await db.pool.query("update tracked_transactions set reason = 'late', updated_at = now() - interval '30 seconds' where tx_hash = $1", [Buffer.from(hashOf(1).slice(2), "hex")]);
    expect((await reader.changes!()).map((x) => x.reason)).toEqual(["late"]);
  });
});

d("an import that runs twice changes nothing the second time", () => {
  it("the tracker's lifecycle keeps what the database says, and the faucet's limit rows are not added again", async () => {
    const e: Entry = { hash: hashOf(1), raw: "0x" + "02".repeat(30), from: addr(7), nonce: 0, state: "pending", reason: null, block: null, blockHash: null, updateId: null, attempts: 1, refused: 0, addedAt: 1000, lastSendAt: 1000, settledAt: null };
    const ts = databaseTrackerStore(db.pool, 100);
    await ts.importEntries!([e]);
    await db.pool.query("update tx_lifecycle set state = 'dropped', resends = 4");
    await ts.importEntries!([e]);
    expect((await db.pool.query("select state, resends from tx_lifecycle")).rows).toEqual([{ state: "dropped", resends: 4 }]);

    const fs = databaseFaucetStore(db.pool, COIN);
    const hash = clientHasher(Buffer.alloc(32, 9));
    const now = Date.now();
    const state = { addresses: [[addr(1), now - 1000]] as Array<[string, number]>, ips: [["8.8.8.8", now - 500]] as Array<[string, number]>, hourly: [now - 1000, now - 1000, now - 700], tickets: [] };
    await fs.importState!(state, hash);
    const count = async () => Number((await db.pool.query("select count(*) from faucet_requests")).rows[0].count);
    const first = await count();
    expect(first).toBeGreaterThan(0);
    await fs.importState!(state, hash);
    expect(await count()).toBe(first);
  });
});

d("the faucet's table keeps the payout's nonce, and requests older than 90 days leave only the daily counts", () => {
  it("the stores forget what they wrote about rows that left their lists", async () => {
    const t = (n: number): Ticket => ({ id: n.toString(16).padStart(24, "0"), to: addr(n), ip: null, at: 1000 + n, status: "final", hash: null, block: null, reason: null, tries: 0 });
    const lim = () => ({ addresses: [], ips: [], hourly: [] });
    const fstore = databaseFaucetStore(db.pool, COIN);
    await fstore.load({ now: 2000, addressMs: 1000, ipMs: 1000, max: 100 });
    const list = [t(1), t(2), t(3)];
    await fstore.save(list, lim);
    expect(fstore.remembered!()).toBe(3);
    await fstore.save(list.slice(2), lim);
    expect(fstore.remembered!()).toBe(1);

    const e = (n: number): Entry => ({ hash: hashOf(n), raw: "0x" + "02".repeat(30), from: addr(7), nonce: n, state: "pending", reason: null, block: null, blockHash: null, updateId: null, attempts: 1, refused: 0, addedAt: 1000 + n, lastSendAt: 1000 + n, settledAt: null, via: "rpc" });
    const tstore = databaseTrackerStore(db.pool, 100);
    await tstore.load();
    const entries = [e(1), e(2), e(3)];
    await tstore.save(entries);
    expect(tstore.remembered!()).toBe(3);
    await tstore.save(entries.slice(1));
    expect(tstore.remembered!()).toBe(2);
  });

  it("holds the nonce of a sent request, and counts then deletes the old ones", async () => {
    const raws: string[] = [];
    const fake = await startFakeReth({
      eth_getTransactionCount: () => "0x" + (3 + raws.length).toString(16),
      eth_getBlockByNumber: () => ({ number: "0x1", hash: hashOf(1), parentHash: hashOf(0), timestamp: "0x1", gasUsed: "0x0", gasLimit: "0x1c9c380", baseFeePerGas: "0x7", miner: addr(0), stateRoot: hashOf(2), transactions: [] }),
      eth_getCode: "0x", eth_gasPrice: "0x3b9aca07", eth_maxPriorityFeePerGas: "0x3b9aca00", eth_getBalance: () => "0x" + (10n ** 30n).toString(16),
      eth_getTransactionByHash: () => null,
      eth_sendRawTransaction: (p: unknown[]) => { raws.push(p[0] as string); return keccak256(p[0] as Hex); },
    });
    closers.push(() => fake.close());
    const store = databaseFaucetStore(db.pool, COIN);
    const f = createFaucet({
      key: KEY, chainId: 770101, amountWei: COIN, perAddressSeconds: 86400, perIpSeconds: 600, maxPerHour: 100000, batch: 5, queueMax: 5000, stateFile: null, captcha: null,
      reth: createReth(fake.url, 5000), store, leader: advisoryLeader({ connectionString: db.url }, FAUCET_LOCK), clientKeyHash: clientHasher(Buffer.alloc(32, 9)),
    });
    await f.ready();
    closers.push(() => f.close());
    expect((await f.request(addr(1), { ip: "8.8.1.1" })).status).toBe(202);
    await f.process();
    await f.flush();
    expect((await db.pool.query("select state, nonce::int n from faucet_requests")).rows).toEqual([{ state: "sent", n: 3 }]);

    // A request from long ago, settled: after the purge its row is gone and its day's count remains.
    const old = new Date(Date.now() - 100 * 86400_000);
    await db.pool.query(
      `insert into faucet_requests (ticket, address, client_key, amount, state, counts, requested_at, updated_at) values
        ('11111111-1111-1111-1111-111111111111', $1, ''::bytea, 1, 'final', true, $2, now()), ('22222222-2222-2222-2222-222222222222', $1, ''::bytea, 1, 'failed', false, $2, now())`,
      [Buffer.alloc(20, 1), old],
    );
    await store.purge!(Date.now());
    expect(Number((await db.pool.query("select count(*) from faucet_requests")).rows[0].count)).toBe(1);
    const days = (await db.pool.query("select day::text, requests::int, failed::int from faucet_daily_counts")).rows;
    expect(days).toEqual([{ day: old.toISOString().slice(0, 10), requests: 2, failed: 1 }]);
  });
});
