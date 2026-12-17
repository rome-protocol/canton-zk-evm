import { afterAll, describe, expect, it } from "vitest";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Pool } from "pg";
import { migrate } from "../db/migrate.ts";
import { TEST_URL, checkRequired, withDatabase } from "../db/testing.ts";
import { CHAIN_ID, GATEWAY, PINS, makeChain, type SyntheticChain } from "../../test/synthetic-chain.ts";
import { createIndexer, type Indexer } from "./indexer.ts";
import { createJournal } from "./journal.ts";
import { createLifecycleChecks } from "./lifecycle.ts";
import { SOFT_DEFAULTS, type SoftLimits } from "./soft.ts";
import { RUN1, Run, iso, makeFolder, putFile, removeFolders } from "./journal-fixtures.ts";

afterAll(removeFolders);
checkRequired();

const opened: Indexer[] = [];
async function inDb(fn: (pool: Pool) => Promise<void>): Promise<void> {
  await withDatabase(async (pool) => {
    try {
      await migrate(pool);
      await fn(pool);
    } finally {
      for (const i of opened.splice(0)) await i.close().catch(() => undefined);
    }
  });
}
async function start(pool: Pool, chain: SyntheticChain, over: Partial<Parameters<typeof createIndexer>[0]> = {}): Promise<Indexer> {
  const ix = createIndexer({ pool, reads: chain.reads, ledger: chain.ledger, pins: PINS, chainId: CHAIN_ID, gateway: GATEWAY, derive: "inline", ...over });
  opened.push(ix);
  await ix.open();
  return ix;
}
const hb = (h: string) => Buffer.from(h.slice(2), "hex");
const one = async (pool: Pool, sql: string, args: unknown[] = []) => (await pool.query(sql, args)).rows[0];
const health = async (pool: Pool, id: string) => one(pool, "select status, value, detail from health_checks where check_id = $1", [id]);
const life = (pool: Pool, hash: string) => one(pool, "select * from tx_lifecycle where tx_hash = $1", [hb(hash)]);
const T0 = Date.UTC(2026, 9, 21, 0, 0, 0);
const NOW = T0 + 3_600_000;
const addr = (b: string) => hb(b);

/** Two blocks, both committed and final, with the journal that says so, indexed and loaded. */
async function world(pool: Pool, o: { answerMs?: number; runStart?: number; second?: boolean } = {}) {
  const chain = makeChain([{ txs: 2 }, { txs: 1 }]);
  const dir = makeFolder();
  const r = new Run(RUN1);
  r.start(o.runStart ?? T0 - 60_000);
  r.committed(1, 1, chain, { answerMs: o.answerMs });
  if (o.second !== false) r.committed(2, 2, chain, { answerMs: o.answerMs });
  putFile(dir, "2026-10-21.jsonl", r.lines);
  const ix = await start(pool, chain, { journalDir: dir, producerStatusFile: null });
  await ix.runOnce();
  await ix.loadJournal();
  return { chain, dir, ix, run: r };
}
function statusFile(over: Record<string, unknown> = {}, at = NOW): string {
  const f = join(makeFolder(), "status.json");
  writeFileSync(f, JSON.stringify({ state: "running", updatedAt: iso(at), consecutiveFailures: 0, blocksUnknown: 0, journalError: null, lastError: null, ...over }));
  return f;
}
const checks = (pool: Pool, file: string | null, now: () => number = () => NOW) => createLifecycleChecks({ pool, statusFile: file, now });

describe.skipIf(!TEST_URL)("the state of a transaction, by the precedence of design section 4.6", () => {
  it("final beats a dropped written earlier, and a word of the journal that comes after", async () => {
    await inDb(async (pool) => {
      const chain = makeChain([{ txs: 2 }]);
      const [a, b] = chain.blocks[0]!.block.transactions;
      // the API's tracker dropped both before the block was indexed
      for (const t of [a!, b!]) {
        await pool.query("insert into tx_lifecycle (tx_hash, sender, nonce, state, state_reason, accepted_at, accepted_via, updated_at) values ($1, $2, $3, 'dropped', 'gave up', $4, 'rpc', $4)",
          [hb(t.hash), addr(t.from), t.nonce, iso(NOW)]);
      }
      const ix = await start(pool, chain);
      await ix.runOnce();
      expect(await life(pool, a!.hash)).toMatchObject({ state: "final", state_reason: null, final_block: "1", accepted_via: "rpc" });
      // the journal says `lost` for one of them after it is final: the word does not undo final
      const dir = makeFolder();
      const r = new Run(RUN1);
      r.start(NOW);
      r.add(NOW + 5000, "lost", { transactions: [{ transaction: a!.hash, error: "nonce too low" }] });
      putFile(dir, "2026-10-21.jsonl", r.lines);
      await createJournal({ pool, folder: dir }).load();
      expect(await life(pool, a!.hash)).toMatchObject({ state: "final", state_reason: null });
    });
  });

  it("the newer event wins when none is final, and an older one does not undo it", async () => {
    await inDb(async (pool) => {
      const chain = makeChain([{ txs: 1 }]);
      const h = "0x" + "ab".repeat(32);
      await pool.query("insert into tx_lifecycle (tx_hash, state, state_reason, updated_at) values ($1, 'dropped', 'gave up', $2)", [hb(h), iso(T0 + 10_000)]);
      const dir = makeFolder();
      const r = new Run(RUN1);
      r.start(T0);
      r.add(T0 + 5000, "lost", { transactions: [{ transaction: h, error: "older than the drop" }] }); // older: the drop stays
      r.add(T0 + 1000, "cut", { attempt: 1, number: 1, strategy: "on_demand", cut_reason: "pool", pool_waiting: 1, idle_before_cut_ms: 0, in_flight_at_cut: 0 });
      r.add(T0 + 20_000, "built", { attempt: 1, block_hash: chain.blocks[0]!.block.hash, parent_hash: chain.blocks[0]!.block.parentHash, tx_hashes: [h], gas_used: 1, legs: 0, rebuilds: 0, left_out: [] });
      putFile(dir, "2026-10-21.jsonl", r.lines);
      await createJournal({ pool, folder: dir }).load();
      // attempt 1 held it later than the drop: proving, with the later time
      expect(await life(pool, h)).toMatchObject({ state: "proving", attempts: 1 });
    });
  });

  it("marks a transaction replaced only when one with the same sender and nonce is final", async () => {
    await inDb(async (pool) => {
      const chain = makeChain([{ txs: 2 }]);
      const [a, b] = chain.blocks[0]!.block.transactions;
      const rows = [
        ["0x" + "01".repeat(32), a!.from, a!.nonce, "pending"], // same sender and nonce as a: replaced
        ["0x" + "02".repeat(32), a!.from, a!.nonce, "dropped"], // the same, though the tracker had dropped it: replaced
        ["0x" + "03".repeat(32), a!.from, a!.nonce + 1000, "pending"], // the same sender, another nonce: stays
        ["0x" + "04".repeat(32), b!.from, a!.nonce, "pending"], // another sender, the same nonce: stays
        ["0x" + "05".repeat(32), null, null, "pending"], // no sender known: stays
      ] as const;
      for (const [h, s, n, st] of rows) {
        await pool.query("insert into tx_lifecycle (tx_hash, sender, nonce, state, updated_at) values ($1, $2, $3, $4, $5)", [hb(h), s ? addr(s) : null, n, st, iso(NOW)]);
      }
      // b's own sender and nonce are not a's, unless the chain gave both the same sender: make sure 04 is not a match
      expect(b!.from === a!.from && b!.nonce === a!.nonce).toBe(false);
      const ix = await start(pool, chain);
      await ix.runOnce();
      const states = (await pool.query("select encode(tx_hash, 'hex') as h, state, state_reason from tx_lifecycle where tx_hash = any($1::bytea[]) order by h", [rows.map((r) => hb(r[0]))])).rows;
      expect(states.map((r) => [r.h.slice(0, 2), r.state])).toEqual([["01", "replaced"], ["02", "replaced"], ["03", "pending"], ["04", "pending"], ["05", "pending"]]);
      expect(states[0]!.state_reason).toMatch(/same sender took nonce/);
      // a replaced transaction is not brought back by a later word of the journal
      const dir = makeFolder();
      const r = new Run(RUN1);
      r.start(NOW);
      r.add(NOW + 1000, "lost", { transactions: [{ transaction: rows[0][0], error: "nonce too low" }] });
      putFile(dir, "2026-10-21.jsonl", r.lines);
      await createJournal({ pool, folder: dir }).load();
      expect(await life(pool, rows[0][0])).toMatchObject({ state: "replaced" });
    });
  });
});

describe.skipIf(!TEST_URL)("the checks that need the producer", () => {
  it("C8 and C9 are ok when every committed attempt has its update and every block its attempt, and the clocks agree", async () => {
    await inDb(async (pool) => {
      await world(pool);
      await checks(pool, statusFile()).run(true, true);
      expect(await health(pool, "C8")).toMatchObject({ status: "ok", detail: null, value: { committedWithoutUpdate: 0, blocksWithoutAttempt: 0 } });
      expect(await health(pool, "C9")).toMatchObject({ status: "ok", value: { checked: 2 } });
      expect(await health(pool, "producer_alive")).toMatchObject({ status: "ok" });
      expect(await health(pool, "producer_state")).toMatchObject({ status: "ok" });
      expect(await health(pool, "prover")).toMatchObject({ status: "ok", value: { number: 2, outcome: "ok" } });
    });
  });

  it("C8 is degraded for a block the producer says committed that the index does not have, and for an indexed block with no attempt", async () => {
    await inDb(async (pool) => {
      const { dir, run } = await world(pool, { second: false });
      // the journal says block 2 committed with an update that never reaches the index
      const chain2 = makeChain([{ txs: 2 }, { txs: 1 }]);
      run.committed(2, 2, chain2);
      putFile(dir, "2026-10-21.jsonl", run.lines.map((l) => l.replace(chain2.blocks[1]!.record.updateId, "1220" + "cd".repeat(32))));
      await createJournal({ pool, folder: dir }).load();
      await checks(pool, statusFile()).run(true, true);
      const c8 = await health(pool, "C8");
      expect(c8.status).toBe("degraded");
      expect(c8.detail).toMatch(/1 blocks the producer says committed have no update in the index after 10 s \(the first is block 2\)/);
      // another producer: a block the journal never saw
      await inDb(async (pool2) => {
        const w = await world(pool2, { second: false });
        const ix2 = w.ix;
        w.chain.ledger.ledgerHead = 2;
        await ix2.runOnce();
        expect(Number((await one(pool2, "select count(*) as n from blocks")).n)).toBe(2);
        await checks(pool2, statusFile()).run(true, true);
        const c = await health(pool2, "C8");
        expect(c.status).toBe("degraded");
        expect(c.detail).toMatch(/1 indexed blocks have no committed attempt in the journal \(the first is block 2\): another producer, or a lost journal/);
      });
    });
  }, 30_000);   // two databases: a busy runner needs more than the default 5 s

  it("C8 counts the blocks with no attempt of the last six hours only, and keeps the all-time number in its value", async () => {
    await inDb(async (pool) => {
      const w = await world(pool, { second: false });
      w.chain.ledger.ledgerHead = 2;
      await w.ix.runOnce(); // block 2 has no attempt in the journal
      await checks(pool, statusFile()).run(true, true);
      expect(await health(pool, "C8")).toMatchObject({ status: "degraded", value: { blocksWithoutAttempt: 1 } });
      // seven hours later the block is no news: ok, and the value still says one
      const later = NOW + 7 * 3_600_000;
      await checks(pool, statusFile({}, later), () => later).run(true, true);
      expect(await health(pool, "C8")).toMatchObject({ status: "ok", detail: null, value: { blocksWithoutAttempt: 1 } });
    });
  });

  it("C9 is degraded when the producer's answer is before Canton's record time by more than 100 ms, and not for less", async () => {
    await inDb(async (pool) => {
      await world(pool, { answerMs: -50 });
      await checks(pool, statusFile()).run(true, true);
      expect(await health(pool, "C9")).toMatchObject({ status: "ok", value: { worstMs: -50 } });
    });
    await inDb(async (pool) => {
      await world(pool, { answerMs: -500 });
      await checks(pool, statusFile()).run(true, true);
      const c9 = await health(pool, "C9");
      expect(c9.status).toBe("degraded");
      expect(c9.detail).toMatch(/500 ms before Canton's record time/);
    });
  });

  it("a quiet chain is ok: no new block for an hour, the journal old, the producer's status file fresh", async () => {
    await inDb(async (pool) => {
      await world(pool);
      const now = NOW + 24 * 3_600_000; // a day later
      await checks(pool, statusFile({ state: "running" }, now), () => now).run(true, true);
      for (const id of ["C8", "C9", "producer_alive", "producer_state", "prover"]) expect((await health(pool, id)).status, id).toBe("ok");
    });
  });

  it("says a producer that has stopped writing its status, one that fails, one that is unsure of a block, and one that cannot write its journal", async () => {
    await inDb(async (pool) => {
      await world(pool);
      let now = NOW;
      const c = checks(pool, statusFile({}, NOW - 60_000), () => now);
      await c.run(true, true);
      expect(await health(pool, "producer_alive")).toMatchObject({ status: "degraded", detail: expect.stringMatching(/last written 60 s ago/) });

      const failing = checks(pool, statusFile({ consecutiveFailures: 3, lastError: { kind: "proof", number: 7, error: "the prover is down" } }), () => now);
      await failing.run(true, true);
      expect(await health(pool, "producer_state")).toMatchObject({ status: "degraded", detail: "3 blocks in a row have failed; the last: the proof failed (block 7)" });

      // `blocksUnknown` counts since the loop started and never goes down: it is no news by itself. `waitingToBeResolved` is the block not settled.
      const waiting = { number: 3, hash: "0x" + "ab".repeat(32) };
      const settled = checks(pool, statusFile({ blocksUnknown: 1, waitingToBeResolved: null }), () => now);
      await settled.run(true, true);
      now += 61_000;
      await settled.run(true, true);
      expect(await health(pool, "producer_state")).toMatchObject({ status: "ok", value: { blocksUnknown: 1, waitingToBeResolved: null } });

      const f = join(makeFolder(), "s.json");
      const write = (w: unknown) => writeFileSync(f, JSON.stringify({ state: "running", updatedAt: iso(now), consecutiveFailures: 0, blocksUnknown: 1, waitingToBeResolved: w }));
      const unsure = checks(pool, f, () => now);
      write(waiting);
      await unsure.run(true, true);
      expect((await health(pool, "producer_state")).status).toBe("ok"); // not yet a minute
      now += 61_000;
      write(waiting);
      await unsure.run(true, true);
      expect(await health(pool, "producer_state")).toMatchObject({ status: "degraded", detail: expect.stringMatching(/outcome of block 3 has not been known for 61 s/) });
      // once the block is settled the timer is reset: a new wait starts from zero
      write(null);
      await unsure.run(true, true);
      expect((await health(pool, "producer_state")).status).toBe("ok");
      now += 30_000;
      write(waiting);
      await unsure.run(true, true);
      now += 30_000;
      write(waiting);
      await unsure.run(true, true);
      expect((await health(pool, "producer_state")).status).toBe("ok");

      await checks(pool, statusFile({ journalError: { time: iso(NOW), error: "disk full" } }), () => now).run(true, true);
      expect(await health(pool, "producer_state")).toMatchObject({ status: "degraded", detail: "the producer cannot write its journal" });
      await checks(pool, statusFile({ state: "stopped" }), () => now).run(true, true);
      expect(await health(pool, "producer_state")).toMatchObject({ status: "degraded", detail: expect.stringMatching(/the producer is stopped/) });
    });
  });

  it("never puts the text of a failure, a path or a host in a row: a fixed reason per kind of failure, and the detail stays in the producer's log", async () => {
    await inDb(async (pool) => {
      await world(pool);
      const dirty = "make-input.sh failed: error: failed to run custom build command for `aws-lc-sys` (/home/runner/.cargo/registry/src/aws-lc-sys/build.rs) on host builder-1.internal:22, see /Users/someone/work/log.txt";
      const wanted: [string, string][] = [
        ["input_tool", "the input tool failed"], ["proof", "the proof failed"], ["canton_refused", "Canton refused the block"], ["canton_not_taken", "Canton did not take the block"],
        ["head", "Canton's head is not the block's parent"], ["something_new", "the block failed"],
      ];
      for (const [kind, text] of wanted) {
        await checks(pool, statusFile({ consecutiveFailures: 3, lastError: { kind, number: 12, error: dirty, rewindError: dirty } })).run(true, true);
        const row = await health(pool, "producer_state");
        expect(row.detail).toBe(`3 blocks in a row have failed; the last: ${text} (block 12)`);
        expect(JSON.stringify(row)).not.toMatch(/home|Users|aws-lc|builder-1|make-input/);
      }
      // A status file from a producer that does not name the kind, or names it with a text, or gives no number, says only that the block failed.
      await checks(pool, statusFile({ consecutiveFailures: 3, lastError: { error: dirty } })).run(true, true);
      expect((await health(pool, "producer_state")).detail).toBe("3 blocks in a row have failed; the last: the block failed");
      await checks(pool, statusFile({ consecutiveFailures: 3, lastError: { kind: dirty, number: dirty, error: dirty } })).run(true, true);
      expect((await health(pool, "producer_state")).detail).toBe("3 blocks in a row have failed; the last: the block failed");
      // The journal's error and the block waiting to be resolved carry no text of the producer either.
      await checks(pool, statusFile({ journalError: { time: iso(NOW), error: dirty }, waitingToBeResolved: { number: 3, hash: "0xab", why: dirty, commandId: dirty } })).run(true, true);
      const row = await health(pool, "producer_state");
      expect(JSON.stringify(row)).not.toMatch(/home|Users|aws-lc|builder-1|make-input/);
      // A proof whose outcome is not one plain word is just `failed`.
      await pool.query("update block_attempts set proof_outcome = $1, proof_ended_at = $2 where number = 1", [dirty, new Date(NOW - 1000)]);
      await checks(pool, statusFile({})).run(true, true);
      expect(JSON.stringify(await health(pool, "prover"))).not.toMatch(/home|Users|aws-lc|builder-1|make-input/);
    });
  });

  it("says there is no status file, an unreadable one and one that is not an object", async () => {
    await inDb(async (pool) => {
      await checks(pool, null).run(false, true);
      expect(await health(pool, "producer_alive")).toMatchObject({ status: "degraded", detail: expect.stringMatching(/no producer status file is set/) });
      await checks(pool, join(makeFolder(), "missing.json")).run(false, true);
      expect(await health(pool, "producer_state")).toMatchObject({ status: "degraded", detail: "the producer's status file cannot be read" });
      const f = join(makeFolder(), "s.json");
      writeFileSync(f, "[1]");
      await checks(pool, f).run(false, true);
      expect(await health(pool, "producer_alive")).toMatchObject({ status: "degraded", detail: expect.stringMatching(/not a JSON object/) });
      expect(await health(pool, "C8")).toMatchObject({ status: "degraded" });
    });
  });

  it("the prover is degraded when the last proof failed", async () => {
    await inDb(async (pool) => {
      const chain = makeChain([{ txs: 1 }]);
      const dir = makeFolder();
      const r = new Run(RUN1);
      r.start(T0);
      r.add(T0 + 1000, "cut", { attempt: 1, number: 1, strategy: "on_demand", cut_reason: "pool", pool_waiting: 1, idle_before_cut_ms: 0, in_flight_at_cut: 0 });
      r.add(T0 + 1100, "built", { attempt: 1, block_hash: chain.blocks[0]!.block.hash, parent_hash: chain.blocks[0]!.block.parentHash, tx_hashes: [], gas_used: 1, legs: 0, rebuilds: 0, left_out: [] });
      r.add(T0 + 1200, "proof_started", { attempt: 1, prover: "prover-a" });
      r.add(T0 + 2000, "proof_ended", { attempt: 1, prover: "prover-a", outcome: "failed", seconds: 0.8 });
      putFile(dir, "2026-10-21.jsonl", r.lines);
      await createJournal({ pool, folder: dir }).load();
      await checks(pool, statusFile()).run(true, true);
      expect(await health(pool, "prover")).toMatchObject({ status: "degraded", detail: expect.stringMatching(/block 1\) ended failed/) });
    });
  });
});

describe.skipIf(!TEST_URL)("the soft-confirmation row", () => {
  /** Two blocks of five transactions each (the fifth of each fails), confirmed 10 s and 12 s after they were built; every transaction final 10 minutes before NOW, and accepted 1.5 s before it was built. */
  async function soft(pool: Pool) {
    const chain = makeChain([{ txs: 5 }, { txs: 5 }]);
    const dir = makeFolder();
    const r = new Run(RUN1);
    r.start(T0 - 60_000);
    r.committed(1, 1, chain, { answerMs: 3000 });
    r.committed(2, 2, chain, { answerMs: 5000 });
    putFile(dir, "2026-10-21.jsonl", r.lines);
    const ix = await start(pool, chain, { journalDir: dir, producerStatusFile: null });
    await ix.runOnce();
    await ix.loadJournal();
    await pool.query("update tx_lifecycle set final_at = $1, accepted_at = first_included_at - interval '1500 milliseconds'", [new Date(NOW - 600_000)]);
    return { chain, pool };
  }
  const run = async (pool: Pool, limits: SoftLimits = SOFT_DEFAULTS, now = NOW) => {
    await createLifecycleChecks({ pool, statusFile: null, now: () => now, soft: limits }).run(true, true);
    return health(pool, "soft_confirmation");
  };
  const attempt = (pool: Pool, seq: number, o: { number: number; txs: number; cutAgoMs: number; outcome?: string | null; resolved?: string | null; hash?: boolean; finalSeen?: boolean; takenBack?: boolean; dependsOn?: number; submittedAgoMs?: number; answeredAgoMs?: number }) =>
    pool.query(
      `insert into block_attempts (run_id, attempt_seq, number, block_hash, strategy, cut_reason, cut_at, tx_count, outcome, resolved_outcome, final_seen_at, held_taken_back, depends_on_seq, submitted_at, answered_at)
       values ($1, $2, $3, $4, 'on_demand', 'pool', $5, $6, $7, $8, $9, $10, $11, $12, $13)`,
      [RUN1, seq, o.number, o.hash === false ? null : Buffer.alloc(32, seq), new Date(NOW - o.cutAgoMs), o.txs, o.outcome ?? null, o.resolved ?? null, o.finalSeen ? new Date(NOW - o.cutAgoMs + 11_000) : null, o.takenBack ?? false, o.dependsOn ?? null,
        o.submittedAgoMs === undefined ? null : new Date(NOW - o.submittedAgoMs), o.answeredAgoMs === undefined ? null : new Date(NOW - o.answeredAgoMs)],
    );
  /** An undo event of the Canton-side cause, as the journal holds it: the Advance was sent, Canton did not answer (`unknown`), and the command was then settled as `not committed`; the block built on it was cancelled. */
  const cantonEvent = async (pool: Pool, seq: number, number: number, agoMs: number, answerMs = 20_060) => {
    await attempt(pool, seq, { number, txs: 2, cutAgoMs: agoMs + 6_000, outcome: "unknown", resolved: "not committed", submittedAgoMs: agoMs, answeredAgoMs: agoMs - answerMs });
    await attempt(pool, seq + 1, { number: number + 1, txs: 1, cutAgoMs: agoMs + 4_000, outcome: "cancelled", dependsOn: seq });
  };

  it("is ok for a chain whose blocks were all confirmed as built, and says how long the confirmation took", async () => {
    await inDb(async (pool) => {
      await soft(pool);
      const row = await run(pool);
      expect(row.status).toBe("ok");
      expect(row.value).toMatchObject({ undoneBlocksLastDay: 0, inBlockToConfirmedMs: { p50: 11_000, p99: 12_000, transactions: 10 }, sentToInBlockP99Ms: 1500 });
    });
  });

  it("counts the blocks with transactions that were built and not confirmed as built, and only those of the last day", async () => {
    await inDb(async (pool) => {
      await soft(pool);
      await attempt(pool, 100, { number: 50, txs: 2, cutAgoMs: 7_200_000, outcome: "refused" });                       // undone: refused
      await attempt(pool, 101, { number: 51, txs: 1, cutAgoMs: 3_600_000 });                                            // undone: the producer stopped, no answer ever
      await attempt(pool, 102, { number: 52, txs: 1, cutAgoMs: 3_600_000, outcome: "unknown", resolved: "committed" }); // settled as committed
      await attempt(pool, 103, { number: 53, txs: 1, cutAgoMs: 3_600_000, outcome: "committed", finalSeen: true });     // confirmed
      await attempt(pool, 104, { number: 54, txs: 1, cutAgoMs: 5_000 });                                                // still in flight
      await attempt(pool, 105, { number: 55, txs: 0, cutAgoMs: 3_600_000, outcome: "skipped" });                        // no transactions
      await attempt(pool, 106, { number: 56, txs: 1, cutAgoMs: 3_600_000, hash: false, outcome: "failed" });            // never built
      await attempt(pool, 107, { number: 57, txs: 3, cutAgoMs: 2 * 86_400_000, outcome: "refused" });                   // two days ago
      const row = await run(pool);
      expect(row.status).toBe("degraded");
      expect(row.value).toMatchObject({ undoneBlocksLastDay: 2, undoneAtPlannedStopLastDay: 0, firstUndoneBlock: 50 });
      expect(row.detail).toBe("2 blocks with transactions were undone in the last day, not at a planned stop (the first is block 50)");
      expect((await run(pool, { ...SOFT_DEFAULTS, undonePerDay: 2 })).status).toBe("ok");
    });
  });

  it("shows a block dropped when the producer stopped cleanly, but does not degrade the row for it", async () => {
    await inDb(async (pool) => {
      await soft(pool);
      await pool.query("update producer_runs set stop_state = 'stopped' where run_id = $1", [RUN1]);
      await attempt(pool, 100, { number: 50, txs: 2, cutAgoMs: 3_600_000 });                                    // no answer: dropped at the stop
      await attempt(pool, 101, { number: 51, txs: 1, cutAgoMs: 3_600_000, resolved: "restarted" });             // settled as restarted at the next start
      const row = await run(pool);
      expect(row.status).toBe("ok");
      expect(row.detail).toBeNull();
      expect(row.value).toMatchObject({ undoneBlocksLastDay: 2, undoneAtPlannedStopLastDay: 2, firstUndoneBlock: 50 });
      // a block Canton refused in the same run is not a planned stop
      await attempt(pool, 102, { number: 52, txs: 1, cutAgoMs: 3_600_000, outcome: "refused" });
      const refused = await run(pool);
      expect(refused.status).toBe("degraded");
      expect(refused.value).toMatchObject({ undoneBlocksLastDay: 3, undoneAtPlannedStopLastDay: 2 });
      expect(refused.detail).toBe("1 block with transactions was undone in the last day, not at a planned stop (the first is block 52)");
    });
  });

  it("shows the blocks dropped for a held deposit that was taken back in their own count, with the blocks cancelled behind them, and does not degrade the row for them", async () => {
    await inDb(async (pool) => {
      await soft(pool);
      await attempt(pool, 100, { number: 50, txs: 4, cutAgoMs: 3_600_000, outcome: "failed", takenBack: true });   // dropped before the Advance: a held deposit in it was taken back
      await attempt(pool, 101, { number: 51, txs: 3, cutAgoMs: 3_599_000, outcome: "cancelled", dependsOn: 100 });  // built on it, cancelled with it
      const row = await run(pool);
      expect(row.status).toBe("ok");
      expect(row.detail).toBeNull();
      expect(row.value).toMatchObject({ undoneBlocksLastDay: 2, undoneAtPlannedStopLastDay: 0, undoneTakenBackLastDay: 2, firstUndoneBlock: 50 });
      // every other undo counts as before: a refusal, a failure that is no take-back, and a cancel that depends on one of those
      await attempt(pool, 102, { number: 52, txs: 1, cutAgoMs: 3_000_000, outcome: "refused" });
      await attempt(pool, 103, { number: 53, txs: 1, cutAgoMs: 3_000_000, outcome: "failed" });
      await attempt(pool, 104, { number: 54, txs: 1, cutAgoMs: 2_900_000, outcome: "cancelled", dependsOn: 103 });
      await attempt(pool, 105, { number: 55, txs: 1, cutAgoMs: 2_900_000, outcome: "cancelled" });
      const mixed = await run(pool);
      expect(mixed.status).toBe("degraded");
      expect(mixed.value).toMatchObject({ undoneBlocksLastDay: 6, undoneTakenBackLastDay: 2, firstUndoneBlock: 50 });
      expect(mixed.detail).toBe("4 blocks with transactions were undone in the last day, not at a planned stop (the first is block 52)");
    });
  });

  it("counts a block dropped for a take-back at a planned stop once, as a stop", async () => {
    await inDb(async (pool) => {
      await soft(pool);
      await pool.query("update producer_runs set stop_state = 'stopped' where run_id = $1", [RUN1]);
      await attempt(pool, 100, { number: 50, txs: 2, cutAgoMs: 3_600_000, takenBack: true });   // no answer in a run that stopped cleanly, and a take-back said
      expect((await run(pool)).value).toMatchObject({ undoneBlocksLastDay: 1, undoneAtPlannedStopLastDay: 1, undoneTakenBackLastDay: 0 });
    });
  });

  it("degrades the row for the same blocks when the producer run crashed or never wrote its stop", async () => {
    await inDb(async (pool) => {
      await soft(pool);
      await attempt(pool, 100, { number: 50, txs: 2, cutAgoMs: 3_600_000 });
      await attempt(pool, 101, { number: 51, txs: 1, cutAgoMs: 3_600_000, resolved: "restarted" });
      for (const state of ["crashed", null]) {
        await pool.query("update producer_runs set stop_state = $2 where run_id = $1", [RUN1, state]);
        const row = await run(pool);
        expect(row.status).toBe("degraded");
        expect(row.value).toMatchObject({ undoneBlocksLastDay: 2, undoneAtPlannedStopLastDay: 0 });
        expect(row.detail).toBe("2 blocks with transactions were undone in the last day, not at a planned stop (the first is block 50)");
      }
    });
  });

  it("counts a transaction that ran more than once and ended failed, not one that failed on its first run, nor one that ran twice and succeeded", async () => {
    await inDb(async (pool) => {
      const { chain } = await soft(pool);
      const failed = [chain.blocks[0]!.block.transactions[4]!, chain.blocks[1]!.block.transactions[4]!];
      const ok = chain.blocks[0]!.block.transactions[0]!;
      expect(Number((await one(pool, "select status from transactions where hash = $1", [hb(failed[0]!.hash)])).status)).toBe(0);
      await pool.query("update tx_lifecycle set attempts = 2 where tx_hash = any($1::bytea[])", [[hb(failed[0]!.hash), hb(ok.hash)]]);   // the first failed transaction and a successful one ran twice
      const row = await run(pool);
      expect(row.status).toBe("degraded");
      expect(row.value).toMatchObject({ rerunFailedLastDay: 1, firstRerunFailed: failed[0]!.hash });
      expect(row.detail).toBe(`1 transaction that ran more than once ended failed in the last day (the first is ${failed[0]!.hash})`);
      // one that is older than a day is not counted
      await pool.query("update tx_lifecycle set final_at = $2 where tx_hash = $1", [hb(failed[0]!.hash), new Date(NOW - 2 * 86_400_000)]);
      expect((await run(pool)).value).toMatchObject({ rerunFailedLastDay: 0 });
    });
  });

  it("is degraded when the confirmation of the last hour is slower than the limit at the 99th percentile, and reads only the last hour", async () => {
    await inDb(async (pool) => {
      await soft(pool);
      expect((await run(pool, { ...SOFT_DEFAULTS, confirmP99Ms: 11_999 })).detail).toBe("a block takes 12 s to be confirmed at the 99th percentile of the last hour, over the limit of 12 s");
      // everything final more than an hour ago is left out: nothing to measure is ok
      const quiet = await run(pool, SOFT_DEFAULTS, NOW + 2 * 3_600_000);
      expect(quiet.status).toBe("ok");
      expect(quiet.value).toMatchObject({ inBlockToConfirmedMs: { p50: null, p99: null, transactions: 0 }, sentToInBlockP99Ms: null });
    });
  });

  it("replays the live case: an Advance that Canton answered with HTTP 503 after 20 s, settled as not committed, its dependent cancelled, both re-run and final: the row stays ok and names the event", async () => {
    await inDb(async (pool) => {
      const T = (h: number, m: number, s: number, ms = 0) => Date.UTC(2026, 11, 9, h, m, s, ms);
      // Block 166889 and 166890 of the live chain, as heights 1 and 2 of the synthetic chain; attempts 2819 and 2820 are the failed ones, 2821 and 2822 their re-runs.
      const chain = makeChain([{ txs: 3, at: iso(T(6, 2, 30)) }, { txs: 2, at: iso(T(6, 2, 40)) }]);
      const dir = makeFolder();
      const r = new Run(RUN1);
      r.start(T(6, 0, 0));
      const failedBlock = (attempt: number, n: number, hash: string, cutAt: number) => {
        r.add(cutAt, "cut", { attempt, number: n, strategy: "on_demand", cut_reason: "pool", pool_waiting: 1, idle_before_cut_ms: 0, in_flight_at_cut: 0 });
        r.add(cutAt + 100, "built", { attempt, block_hash: hash, parent_hash: n === 1 ? chain.blocks[0]!.block.parentHash : "0x" + "e1".repeat(32), tx_hashes: chain.blocks[n - 1]!.block.transactions.map((x) => x.hash), gas_used: 21000, legs: 0, rebuilds: 0, left_out: [] });
        r.add(cutAt + 6000, "proof_ended", { attempt, prover: "prover-a", outcome: "ok", seconds: 5.9 });
      };
      failedBlock(2819, 1, "0x" + "e1".repeat(32), T(6, 1, 20));
      r.add(T(6, 1, 26), "submitted", { attempt: 2819, command_id: "ostia-166889-aa-2819", argument_bytes: 4321 });
      failedBlock(2820, 2, "0x" + "e2".repeat(32), T(6, 1, 21));
      r.add(T(6, 1, 46, 50), "cancelled", { attempt: 2820, number: 2, depends_on: 2819, reason: "an earlier block did not commit" });
      r.add(T(6, 1, 46, 60), "answered", { attempt: 2819, outcome: "unknown", reason: "HTTP 503 after 20.06 s", update_id: null, completion_offset: null });
      r.add(T(6, 1, 59), "resolved", { attempt: 2819, outcome: "not committed", via: "completion" });
      r.committed(2821, 1, chain);
      r.committed(2822, 2, chain);
      putFile(dir, "2026-12-09.jsonl", r.lines);
      const ix = await start(pool, chain, { journalDir: dir, producerStatusFile: null });
      await ix.runOnce();
      await ix.loadJournal();
      // The values the rule keys on, as the lifecycle tables hold them.
      expect(await one(pool, "select outcome, resolved_outcome, depends_on_seq, held_taken_back, submitted_at, answered_at, tx_count from block_attempts where attempt_seq = 2819"))
        .toMatchObject({ outcome: "unknown", resolved_outcome: "not committed", depends_on_seq: null, held_taken_back: false, submitted_at: new Date(T(6, 1, 26)), answered_at: new Date(T(6, 1, 46, 60)), tx_count: 3 });
      expect(await one(pool, "select outcome, reason, depends_on_seq, resolved_outcome from block_attempts where attempt_seq = 2820")).toMatchObject({ outcome: "cancelled", reason: "an earlier block did not commit", depends_on_seq: 2819, resolved_outcome: null });
      expect(Number((await one(pool, "select count(*) as n from tx_lifecycle where state = 'final'")).n)).toBe(5);
      const row = await run(pool, SOFT_DEFAULTS, T(8, 0, 0));
      expect(row.status).toBe("ok");
      expect(row.detail).toBe("1 event at 06:01Z: Canton did not answer in 20 s; 2 blocks re-run, all final");
      expect(row.value).toMatchObject({
        undoneBlocksLastDay: 2, undoneAtPlannedStopLastDay: 0, undoneTakenBackLastDay: 0, undoneCantonSideLastDay: 2, undoEventsLastDay: 1,
        undoEvents: [{ at: "2026-12-09T06:01:26.000Z", blocks: 2, answerSeconds: 20, notFinal: 0 }],
      });
    });
  });

  it("is degraded when the journal says a transaction of the replayed event was lost (reth would not take it back)", async () => {
    await inDb(async (pool) => {
      const T = (h: number, m: number, s: number, ms = 0) => Date.UTC(2026, 11, 9, h, m, s, ms);
      const chain = makeChain([{ txs: 3, at: iso(T(6, 2, 30)) }]);
      const kept = chain.blocks[0]!.block.transactions.map((x) => x.hash), lostTx = "0x" + "e5".repeat(32);
      const dir = makeFolder();
      const r = new Run(RUN1);
      r.start(T(6, 0, 0));
      const cut = (attempt: number, n: number, hash: string, txs: string[], at: number) => {
        r.add(at, "cut", { attempt, number: n, strategy: "on_demand", cut_reason: "pool", pool_waiting: 1, idle_before_cut_ms: 0, in_flight_at_cut: 0 });
        r.add(at + 100, "built", { attempt, block_hash: hash, parent_hash: "0x" + "e0".repeat(32), tx_hashes: txs, gas_used: 21000, legs: 0, rebuilds: 0, left_out: [] });
        r.add(at + 6000, "proof_ended", { attempt, prover: "prover-a", outcome: "ok", seconds: 5.9 });
      };
      cut(2819, 1, "0x" + "e1".repeat(32), [...kept, lostTx], T(6, 1, 20));
      r.add(T(6, 1, 26), "submitted", { attempt: 2819, command_id: "ostia-166889-aa-2819", argument_bytes: 4321 });
      cut(2820, 2, "0x" + "e2".repeat(32), [kept[0]!], T(6, 1, 21));
      r.add(T(6, 1, 46, 50), "cancelled", { attempt: 2820, number: 2, depends_on: 2819, reason: "an earlier block did not commit" });
      r.add(T(6, 1, 46, 60), "answered", { attempt: 2819, outcome: "unknown", reason: "HTTP 503 after 20.06 s", update_id: null, completion_offset: null });
      r.add(T(6, 1, 59), "resolved", { attempt: 2819, outcome: "not committed", via: "completion" });
      r.add(T(6, 2, 0), "lost", { transactions: [{ transaction: lostTx, error: "nonce too low" }] });
      r.committed(2821, 1, chain, { txs: kept });
      putFile(dir, "2026-12-09.jsonl", r.lines);
      const ix = await start(pool, chain, { journalDir: dir, producerStatusFile: null });
      await ix.runOnce();
      await ix.loadJournal();
      expect(await life(pool, lostTx)).toMatchObject({ state: "lost" });
      const row = await run(pool, SOFT_DEFAULTS, T(8, 0, 0));
      expect(row.status).toBe("degraded");
      expect(row.detail).toContain("1 transaction of the undo at 06:01Z was lost");
      expect(row.value).toMatchObject({ undoneCantonSideLastDay: 2, undoEventsLastDay: 1, undoLostTransactionsLastDay: 1, undoEvents: [{ blocks: 2, notFinal: 0, lost: 1 }] });
    });
  });

  it("does not hide the other undos beside a Canton-side event, and counts a command still in doubt, or one that was refused, as before", async () => {
    await inDb(async (pool) => {
      await soft(pool);
      await cantonEvent(pool, 100, 50, 3_600_000);
      const only = await run(pool);
      expect(only.status).toBe("ok");
      expect(only.value).toMatchObject({ undoneBlocksLastDay: 2, undoneCantonSideLastDay: 2, undoEventsLastDay: 1, firstUndoneBlock: 50 });
      // an Advance with no answer that is not settled yet, one that was refused, a cancel that depends on a refusal, and a cancel with no dependency
      await attempt(pool, 110, { number: 60, txs: 1, cutAgoMs: 3_000_000, outcome: "unknown", submittedAgoMs: 3_000_000 });
      await attempt(pool, 111, { number: 61, txs: 1, cutAgoMs: 2_900_000, outcome: "refused" });
      await attempt(pool, 112, { number: 62, txs: 1, cutAgoMs: 2_800_000, outcome: "cancelled", dependsOn: 111 });
      await attempt(pool, 113, { number: 63, txs: 1, cutAgoMs: 2_800_000, outcome: "cancelled" });
      const mixed = await run(pool);
      expect(mixed.status).toBe("degraded");
      expect(mixed.value).toMatchObject({ undoneBlocksLastDay: 6, undoneCantonSideLastDay: 2, undoEventsLastDay: 1 });
      expect(mixed.detail).toBe("4 blocks with transactions were undone in the last day, not at a planned stop (the first is block 60); 1 event at 00:00Z: Canton did not answer in 20 s; 2 blocks re-run, all final");
    });
  });

  it("does not count a command that was settled as committed, nor a refusal that was settled as not committed, as a Canton-side event", async () => {
    await inDb(async (pool) => {
      await soft(pool);
      await attempt(pool, 100, { number: 50, txs: 1, cutAgoMs: 3_600_000, outcome: "unknown", resolved: "committed", submittedAgoMs: 3_600_000 });                // committed after all: not undone at all
      await attempt(pool, 101, { number: 51, txs: 1, cutAgoMs: 3_600_000, outcome: "refused", resolved: "not committed", submittedAgoMs: 3_600_000 });         // an answer was given
      const row = await run(pool);
      expect(row.status).toBe("degraded");
      expect(row.value).toMatchObject({ undoneBlocksLastDay: 1, undoneCantonSideLastDay: 0, undoEventsLastDay: 0 });
      expect(row.detail).toBe("1 block with transactions was undone in the last day, not at a planned stop (the first is block 51)");
    });
  });

  it("says the transactions of a Canton-side event that are not final yet", async () => {
    await inDb(async (pool) => {
      await soft(pool);
      await cantonEvent(pool, 100, 50, 3_600_000);
      const id = (await one(pool, "select attempt_id from block_attempts where attempt_seq = 100")).attempt_id;
      const waiting = Buffer.alloc(32, 7), done = Buffer.alloc(32, 8);
      await pool.query("insert into tx_lifecycle (tx_hash, state, updated_at) values ($1, 'pending', $3), ($2, 'final', $3)", [waiting, done, new Date(NOW)]);
      await pool.query("insert into attempt_transactions (attempt_id, position, tx_hash) values ($1, 0, $2), ($1, 1, $3)", [id, waiting, done]);
      const row = await run(pool);
      expect(row.status).toBe("ok");
      expect(row.detail).toBe("1 event at 00:00Z: Canton did not answer in 20 s; 2 blocks re-run, 1 transaction not final yet");
      expect(row.value).toMatchObject({ undoEvents: [{ blocks: 2, notFinal: 1 }] });
    });
  });

  it("is degraded when 3 undo events fall within one hour, and the limit is a setting", async () => {
    await inDb(async (pool) => {
      await soft(pool);
      await cantonEvent(pool, 100, 50, 10_800_000);   // 3 h before now
      await cantonEvent(pool, 110, 60, 10_000_000);   // 2 h 47 min
      expect((await run(pool)).status).toBe("ok");
      await cantonEvent(pool, 120, 70, 16_200_000);   // 4 h 30 min before now: an hour and a half from the nearest, so not three in one hour
      expect((await run(pool)).status).toBe("ok");
      await cantonEvent(pool, 130, 80, 9_000_000);    // 2 h 30 min: three in one hour (3 h, 2 h 47 min and 2 h 30 min before now)
      const burst = await run(pool);
      expect(burst.status).toBe("degraded");
      expect(burst.value).toMatchObject({ undoneBlocksLastDay: 8, undoneCantonSideLastDay: 8, undoEventsLastDay: 4 });
      expect(burst.detail).toContain("3 undo events within one hour, the first at 22:00Z (the row is degraded from 3)");
      expect((await run(pool, { ...SOFT_DEFAULTS, undoEventsPerHour: 4 })).status).toBe("ok");
    });
  });

  it("still degrades when a transaction that ran more than once ended failed, beside a Canton-side event", async () => {
    await inDb(async (pool) => {
      const { chain } = await soft(pool);
      await cantonEvent(pool, 100, 50, 3_600_000);
      const failed = chain.blocks[0]!.block.transactions[4]!;
      await pool.query("update tx_lifecycle set attempts = 2 where tx_hash = $1", [hb(failed.hash)]);
      const row = await run(pool);
      expect(row.status).toBe("degraded");
      expect(row.detail).toBe(`1 transaction that ran more than once ended failed in the last day (the first is ${failed.hash}); 1 event at 00:00Z: Canton did not answer in 20 s; 2 blocks re-run, all final`);
    });
  });

  /**
   * The live case of block 213375, at height 50: the prover machine stopped, so five attempts with transactions (3, 4, 5, 6 and 7 of the seven) failed at the proof, one with none failed too, and the attempt
   * that committed all seven came two minutes after the first. `txs` are the seven transactions, in the order the attempts take them.
   */
  const undoneFiveTimes = async (pool: Pool, txs: string[]) => {
    const put = async (seq: number, hashes: string[]) => {
      const id = (await one(pool, "select attempt_id from block_attempts where attempt_seq = $1", [seq])).attempt_id;
      await pool.query("insert into attempt_transactions (attempt_id, position, tx_hash) select $1, o - 1, h from unnest($2::bytea[]) with ordinality as t(h, o)", [id, hashes.map(hb)]);
    };
    for (const [i, n] of [3, 4, 5, 6, 7].entries()) {
      await attempt(pool, 200 + i, { number: 50, txs: n, cutAgoMs: 3_600_000 - i * 20_000, outcome: "failed" });
      await put(200 + i, txs.slice(0, n));
    }
    await attempt(pool, 205, { number: 50, txs: 0, cutAgoMs: 3_500_000, outcome: "failed" });
    await pool.query("update block_attempts set proof_outcome = 'failed' where attempt_seq between 200 and 205");
    await attempt(pool, 206, { number: 50, txs: 7, cutAgoMs: 3_480_000, outcome: "committed", finalSeen: true });
    await put(206, txs);
  };
  const sevenFinal = (chain: SyntheticChain) => [...chain.blocks[0]!.block.transactions.slice(0, 4), ...chain.blocks[1]!.block.transactions.slice(0, 3)].map((x) => x.hash);

  it("replays the live case of block 213375: five undone attempts with transactions, all seven transactions final after the re-run: the row is ok, and the undo is one entry of the history", async () => {
    await inDb(async (pool) => {
      const { chain } = await soft(pool);
      await undoneFiveTimes(pool, sevenFinal(chain));
      const row = await run(pool);
      expect(row.status).toBe("ok");
      expect(row.detail).toBeNull();
      expect(row.value).toMatchObject({ undoneBlocksLastDay: 5, undoneAtPlannedStopLastDay: 0, undoneTakenBackLastDay: 0, undoneCantonSideLastDay: 0, firstUndoneBlock: 50, rerunFailedLastDay: 0 });
      expect((row.value as { undoHistory: unknown }).undoHistory).toEqual([
        { at: new Date(NOW - 3_600_000).toISOString(), first: 50, last: 50, attempts: 5, transactions: 7, cause: "proof failed", notFinal: 0, lost: 0 },
      ]);
    });
  });

  it("keeps the undo open while one of its transactions is not final yet, or was lost, and says which in the history", async () => {
    await inDb(async (pool) => {
      const { chain } = await soft(pool);
      const txs = sevenFinal(chain);
      await undoneFiveTimes(pool, txs);
      await pool.query("update tx_lifecycle set state = 'pending' where tx_hash = $1", [hb(txs[6]!)]);
      const waiting = await run(pool);
      expect(waiting.status).toBe("degraded");
      expect(waiting.detail).toBe("1 block with transactions was undone in the last day, not at a planned stop (the first is block 50)");
      expect((waiting.value as { undoHistory: unknown[] }).undoHistory).toMatchObject([{ attempts: 5, transactions: 7, notFinal: 1, lost: 0 }]);
      await pool.query("update tx_lifecycle set state = 'lost' where tx_hash = $1", [hb(txs[6]!)]);
      const lost = await run(pool);
      expect(lost.status).toBe("degraded");
      expect(lost.detail).toBe("1 block with transactions was undone in the last day, not at a planned stop (the first is block 50)");
      expect((lost.value as { undoHistory: unknown[] }).undoHistory).toMatchObject([{ notFinal: 0, lost: 1 }]);
      // a transaction its sender replaced is not waited for
      await pool.query("update tx_lifecycle set state = 'replaced' where tx_hash = $1", [hb(txs[6]!)]);
      expect((await run(pool)).status).toBe("ok");
    });
  });

  it("names the first undone block that is still open in the detail, never one that is resolved", async () => {
    await inDb(async (pool) => {
      const { chain } = await soft(pool);
      await undoneFiveTimes(pool, sevenFinal(chain));
      // block 50 is resolved; a refused attempt at block 60 has no transaction recorded as final
      await attempt(pool, 300, { number: 60, txs: 1, cutAgoMs: 3_000_000, outcome: "refused" });
      const row = await run(pool);
      expect(row.status).toBe("degraded");
      expect(row.detail).toBe("1 block with transactions was undone in the last day, not at a planned stop (the first is block 60)");
    });
  });

  it("does not count a transaction left out of an undone block towards that block's resolution", async () => {
    await inDb(async (pool) => {
      const { chain } = await soft(pool);
      const txs = sevenFinal(chain);
      await undoneFiveTimes(pool, txs);
      await pool.query("update tx_lifecycle set state = 'pending' where tx_hash = $1", [hb(txs[6]!)]);
      // a final transaction left out of attempt 204 at position 7: it is final and is not one of the block's seven
      const id = (await one(pool, "select attempt_id from block_attempts where attempt_seq = 204")).attempt_id;
      await pool.query("insert into attempt_transactions (attempt_id, position, tx_hash, left_out_reason) values ($1, 7, $2, 'held back')", [id, hb(chain.blocks[1]!.block.transactions[3]!.hash)]);
      const row = await run(pool);
      expect(row.status).toBe("degraded");
      expect(row.detail).toBe("1 block with transactions was undone in the last day, not at a planned stop (the first is block 50)");
      expect((row.value as { undoHistory: unknown[] }).undoHistory).toMatchObject([{ attempts: 5, transactions: 7, notFinal: 1, lost: 0 }]);
    });
  });

  it("does not hide a transaction that ran more than once and ended failed behind a resolved undo", async () => {
    await inDb(async (pool) => {
      const { chain } = await soft(pool);
      const failed = chain.blocks[0]!.block.transactions[4]!;
      await undoneFiveTimes(pool, [...sevenFinal(chain).slice(0, 6), failed.hash]);
      await pool.query("update tx_lifecycle set attempts = 2 where tx_hash = $1", [hb(failed.hash)]);
      const row = await run(pool);
      expect(row.status).toBe("degraded");
      expect(row.detail).toBe(`1 transaction that ran more than once ended failed in the last day (the first is ${failed.hash})`);
      expect((row.value as { undoHistory: unknown[] }).undoHistory).toMatchObject([{ attempts: 5, transactions: 7, notFinal: 0, lost: 0 }]);
    });
  });

  it("does not hide a burst of Canton-side undo events beside a resolved undo", async () => {
    await inDb(async (pool) => {
      const { chain } = await soft(pool);
      await undoneFiveTimes(pool, sevenFinal(chain));
      await cantonEvent(pool, 100, 60, 3_300_000);
      await cantonEvent(pool, 110, 70, 3_200_000);
      expect((await run(pool)).status).toBe("ok");
      await cantonEvent(pool, 120, 80, 3_100_000);
      const row = await run(pool);
      expect(row.status).toBe("degraded");
      expect(row.detail).toContain("3 undo events within one hour");
    });
  });

  it("does not hide an open unplanned undo behind an undo at a planned stop whose transactions are all final", async () => {
    await inDb(async (pool) => {
      const { chain } = await soft(pool);
      await pool.query("update producer_runs set stop_state = 'stopped' where run_id = $1", [RUN1]);
      // block 50 was dropped at a planned stop, and its one transaction is final
      await attempt(pool, 100, { number: 50, txs: 1, cutAgoMs: 3_600_000 });
      const id = (await one(pool, "select attempt_id from block_attempts where attempt_seq = 100")).attempt_id;
      await pool.query("insert into attempt_transactions (attempt_id, position, tx_hash) values ($1, 0, $2)", [id, hb(chain.blocks[1]!.block.transactions[3]!.hash)]);
      expect((await run(pool)).status).toBe("ok");
      // block 60 was refused and has no transaction recorded as final: it is open
      await attempt(pool, 101, { number: 60, txs: 1, cutAgoMs: 3_000_000, outcome: "refused" });
      const row = await run(pool);
      expect(row.status).toBe("degraded");
      expect(row.detail).toContain("1 block with transactions was undone in the last day, not at a planned stop (the first is block 60)");
    });
  });

  it("puts a block cancelled behind a block whose proof failed, or behind a refused block, in that block's history entry, with its cause", async () => {
    await inDb(async (pool) => {
      await soft(pool);
      await attempt(pool, 100, { number: 50, txs: 1, cutAgoMs: 3_600_000, outcome: "failed" });
      await pool.query("update block_attempts set proof_outcome = 'failed' where attempt_seq = 100");
      await attempt(pool, 101, { number: 51, txs: 1, cutAgoMs: 3_590_000, outcome: "cancelled", dependsOn: 100 });
      await attempt(pool, 110, { number: 60, txs: 1, cutAgoMs: 3_000_000, outcome: "refused" });
      await attempt(pool, 111, { number: 61, txs: 1, cutAgoMs: 2_990_000, outcome: "cancelled", dependsOn: 110 });
      const row = await run(pool);
      const listed = (row.value as { undoHistory: { at: string; first: number; last: number; attempts: number; cause: string | null }[] }).undoHistory;
      expect(listed.map(({ at, ...e }) => e)).toEqual([
        { first: 50, last: 51, attempts: 2, cause: "proof failed", transactions: 0, notFinal: 0, lost: 0 },
        { first: 60, last: 61, attempts: 2, cause: "Canton refused the block", transactions: 0, notFinal: 0, lost: 0 },
      ]);
    });
  });

  it("lists every cause in the history, one entry for the attempts of one block and for the blocks cancelled behind it, and only the last day, and not a block still in flight", async () => {
    await inDb(async (pool) => {
      await soft(pool);
      await pool.query("update producer_runs set stop_state = 'stopped' where run_id = $1", [RUN1]);
      await attempt(pool, 100, { number: 50, txs: 2, cutAgoMs: 3_600_000 });                                              // no answer in a run that stopped cleanly
      await attempt(pool, 101, { number: 51, txs: 1, cutAgoMs: 3_500_000, outcome: "refused" });
      await attempt(pool, 102, { number: 52, txs: 1, cutAgoMs: 3_400_000, outcome: "not_taken" });
      await attempt(pool, 103, { number: 53, txs: 1, cutAgoMs: 3_300_000, outcome: "failed", takenBack: true });
      await attempt(pool, 104, { number: 54, txs: 1, cutAgoMs: 3_299_000, outcome: "cancelled", dependsOn: 103 });         // behind it
      await cantonEvent(pool, 110, 60, 3_000_000);
      await attempt(pool, 120, { number: 70, txs: 1, cutAgoMs: 2_900_000, outcome: "failed" });                            // no cause known
      await attempt(pool, 121, { number: 71, txs: 3, cutAgoMs: 2_800_000, outcome: "failed" });
      await attempt(pool, 122, { number: 71, txs: 3, cutAgoMs: 2_700_000, outcome: "failed" });                            // the same block again
      await pool.query("update block_attempts set proof_outcome = 'wrong_block' where attempt_seq in (121, 122)");
      await attempt(pool, 130, { number: 80, txs: 1, cutAgoMs: 5_000 });                                                  // still in flight
      await attempt(pool, 131, { number: 81, txs: 1, cutAgoMs: 2 * 86_400_000, outcome: "refused" });                      // two days ago
      const row = await run(pool);
      const listed = (row.value as { undoHistory: { at: string; first: number; last: number; attempts: number; cause: string | null }[] }).undoHistory;
      expect(listed.map(({ at, ...e }) => e)).toEqual([
        { first: 50, last: 50, attempts: 1, cause: "planned stop", transactions: 0, notFinal: 0, lost: 0 },
        { first: 51, last: 51, attempts: 1, cause: "Canton refused the block", transactions: 0, notFinal: 0, lost: 0 },
        { first: 52, last: 52, attempts: 1, cause: "Canton did not take the block", transactions: 0, notFinal: 0, lost: 0 },
        { first: 53, last: 54, attempts: 2, cause: "held deposit taken back", transactions: 0, notFinal: 0, lost: 0 },
        { first: 60, last: 61, attempts: 2, cause: "Canton did not answer", transactions: 0, notFinal: 0, lost: 0 },
        { first: 70, last: 70, attempts: 1, cause: null, transactions: 0, notFinal: 0, lost: 0 },
        { first: 71, last: 71, attempts: 2, cause: "proof failed", transactions: 0, notFinal: 0, lost: 0 },
      ]);
      expect(listed[0]!.at).toBe(new Date(NOW - 3_600_000).toISOString());
    });
  });

  it("gives each block undone for one cause its own entry, and each cause at one block its own entry", async () => {
    await inDb(async (pool) => {
      await soft(pool);
      await attempt(pool, 100, { number: 50, txs: 1, cutAgoMs: 3_600_000, outcome: "failed" });
      await pool.query("update block_attempts set proof_outcome = 'failed' where attempt_seq = 100");
      await attempt(pool, 101, { number: 50, txs: 1, cutAgoMs: 3_500_000, outcome: "refused" });   // the same block again, refused
      await attempt(pool, 110, { number: 60, txs: 1, cutAgoMs: 3_000_000, outcome: "refused" });   // another block, refused
      const listed = ((await run(pool)).value as { undoHistory: { first: number; last: number; attempts: number; cause: string | null }[] }).undoHistory;
      expect(listed.map(({ first, last, attempts, cause }) => ({ first, last, attempts, cause }))).toEqual([
        { first: 50, last: 50, attempts: 1, cause: "proof failed" },
        { first: 50, last: 50, attempts: 1, cause: "Canton refused the block" },
        { first: 60, last: 60, attempts: 1, cause: "Canton refused the block" },
      ]);
    });
  });

  it("is written once a minute by a started run, and at once when forced", async () => {
    await inDb(async (pool) => {
      await soft(pool);
      let t = NOW;
      const c = createLifecycleChecks({ pool, statusFile: null, now: () => t });
      await c.run(true);
      const first = (await health(pool, "soft_confirmation")).value;
      expect(first).toBeTruthy();
      await pool.query("delete from health_checks where check_id = 'soft_confirmation'");
      t += 30_000;
      await c.run(true);
      expect(await health(pool, "soft_confirmation")).toBeUndefined();
      t += 31_000;
      await c.run(true);
      expect(await health(pool, "soft_confirmation")).toBeTruthy();
    });
  });
});
