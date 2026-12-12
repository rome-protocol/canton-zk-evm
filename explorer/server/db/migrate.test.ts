import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { MigrationError, loadMigrations, migrate } from "./migrate.ts";
import { describeSchema } from "./schema-snapshot.ts";
import { TEST_URL, checkRequired, withDatabase } from "./testing.ts";

const SNAPSHOT = new URL("../../db/schema.snapshot.txt", import.meta.url);

// Every table of the design's schema, by name. A migration that drops one must change this list on purpose.
const TABLES = [
  "abi_fragments", "addresses", "attempt_transactions", "block_attempts", "block_records", "blocks", "bytecodes", "canton_funded_claims", "canton_gateway_tokens", "canton_participants",
  "canton_parties", "canton_registry", "canton_synchronizers", "canton_templates", "canton_twins", "canton_updates", "canton_venue_cursor", "canton_venue_trades", "canton_view_dirty", "canton_view_hist", "canton_view_hour", "checkpoints", "coin_balance_history", "contracts", "cursors",
  "faucet_batches", "faucet_daily_counts", "faucet_page_passes", "faucet_refusals", "faucet_refusals_since", "faucet_requests", "gateway_held", "gateway_holdings", "gateway_legs", "gateway_offers", "gateway_payouts", "gateway_receipts", "gateway_tokens", "health_checks", "internal_calls", "logs", "meta", "nft_owners", "pool_samples", "pq_accounts", "pq_frame_txs", "pq_ops",
  "producer_runs", "proofs", "proxies", "schema_migrations", "stats_day", "stats_dirty", "stats_hour", "stats_minute", "token_balances",
  "token_transfers", "tokens", "tracked_transactions", "transactions", "twin_legs", "twin_totals", "tx_hashes", "tx_lifecycle", "tx_traces", "verification_jobs",
  "verified_sources",
];

function folder(files: Record<string, string>): string {
  const dir = mkdtempSync(join(tmpdir(), "migrations-"));
  for (const [name, sql] of Object.entries(files)) writeFileSync(join(dir, name), sql);
  return dir;
}

describe("the migration files", () => {
  it("are numbered from 1 with no gap, and each has a checksum", () => {
    const all = loadMigrations();
    expect(all.length).toBeGreaterThan(5);
    expect(all.map((m) => m.version)).toEqual(all.map((_, i) => i + 1));
    expect(new Set(all.map((m) => m.checksum.toString("hex"))).size).toBe(all.length);
  });

  it("are refused when a number is skipped, repeated or a name is wrong", () => {
    expect(() => loadMigrations(folder({ "0001_a.sql": "select 1", "0003_b.sql": "select 1" }))).toThrow(/skip or repeat/);
    expect(() => loadMigrations(folder({ "0001_a.sql": "select 1", "0001_b.sql": "select 1" }))).toThrow(/skip or repeat/);
    expect(() => loadMigrations(folder({ "1_a.sql": "select 1" }))).toThrow(/NNNN_name.sql/);
  });

  it("give the same checksum for the same bytes and another for a changed byte", () => {
    const a = loadMigrations(folder({ "0001_a.sql": "select 1" }))[0]!;
    const b = loadMigrations(folder({ "0001_a.sql": "select 1" }))[0]!;
    const c = loadMigrations(folder({ "0001_a.sql": "select 2" }))[0]!;
    expect(a.checksum.equals(b.checksum)).toBe(true);
    expect(a.checksum.equals(c.checksum)).toBe(false);
  });
});

describe.skipIf(!TEST_URL)("the migration runner, on the pinned PostgreSQL", () => {
  checkRequired();

  it("applies every migration to an empty database, and again with no change", async () => {
    await withDatabase(async (pool) => {
      const files = loadMigrations();
      const first = await migrate(pool);
      expect(first).toEqual({ applied: files.map((m) => m.version), unchanged: 0 });
      const tables = await pool.query<{ relname: string }>(
        "select relname from pg_class c join pg_namespace n on n.oid = c.relnamespace where n.nspname = 'public' and c.relkind in ('r', 'p') and not c.relispartition order by relname",
      );
      expect(tables.rows.map((r) => r.relname)).toEqual(TABLES);
      const recorded = await pool.query<{ version: number; checksum: Buffer }>("select version, checksum from schema_migrations order by version");
      expect(recorded.rows.map((r) => [r.version, r.checksum.toString("hex")])).toEqual(files.map((m) => [m.version, m.checksum.toString("hex")]));

      const before = await describeSchema(pool);
      const again = await migrate(pool);
      expect(again).toEqual({ applied: [], unchanged: files.length });
      expect(await describeSchema(pool)).toBe(before);
    });
  });

  it("matches the committed snapshot of the schema (UPDATE_SNAPSHOT=1 rewrites it)", async () => {
    await withDatabase(async (pool) => {
      await migrate(pool);
      const now = await describeSchema(pool);
      if (process.env.UPDATE_SNAPSHOT === "1") writeFileSync(SNAPSHOT, now);
      expect(now).toBe(readFileSync(SNAPSHOT, "utf8"));
    });
  });

  it("removes the standard accounts' counters in migration 0062, so that they are counted again without the frame transactions, and keeps every other row of meta", async () => {
    await withDatabase(async (pool) => {
      await migrate(pool, loadMigrations().slice(0, 61));
      await pool.query("insert into meta (key, value) values ('standard_accounts', '6'), ('standard_accounts_block', '40'), ('standard_accounts_ready', '1'), ('quantum_block', '40')");
      expect((await migrate(pool)).applied).toEqual(loadMigrations().slice(61).map((m) => m.version));
      expect((await pool.query("select key from meta order by key")).rows).toEqual([{ key: "quantum_block" }]);
    });
  });

  it("refuses a migration that was changed after it was applied, and applies nothing more", async () => {
    await withDatabase(async (pool) => {
      await migrate(pool, loadMigrations(folder({ "0001_a.sql": "create table one (id int)" })));
      const changed = folder({ "0001_a.sql": "create table one (id bigint)", "0002_b.sql": "create table two (id int)" });
      await expect(migrate(pool, loadMigrations(changed))).rejects.toThrow(/migration 1 \(a\) was changed/);
      expect((await pool.query("select to_regclass('two') as t")).rows[0].t).toBeNull();
    });
  });

  it("refuses a database that is ahead of the files", async () => {
    await withDatabase(async (pool) => {
      await migrate(pool, loadMigrations(folder({ "0001_a.sql": "select 1", "0002_b.sql": "select 1" })));
      await expect(migrate(pool, loadMigrations(folder({ "0001_a.sql": "select 1" })))).rejects.toThrow(/no file for it/);
    });
  });

  it("rolls a failing migration back whole and does not record it", async () => {
    await withDatabase(async (pool) => {
      const bad = folder({ "0001_a.sql": "create table ok (id int)", "0002_b.sql": "create table half (id int); select 1/0" });
      await expect(migrate(pool, loadMigrations(bad))).rejects.toThrow(MigrationError);
      expect((await pool.query("select to_regclass('half') as t")).rows[0].t).toBeNull();
      expect((await pool.query("select version from schema_migrations")).rows).toEqual([{ version: 1 }]);
    });
  });

  it("lets two runners start together: one applies, the other finds it done", async () => {
    await withDatabase(async (pool) => {
      const [a, b] = await Promise.all([migrate(pool), migrate(pool)]);
      const total = loadMigrations().length;
      expect([a.applied.length, b.applied.length].sort((x, y) => x - y)).toEqual([0, total]);
    });
  });
});

describe.skipIf(!TEST_URL)("the migration that adds the held deposits", () => {
  checkRequired();
  const ADD = loadMigrations().find((m) => m.name.includes("held_deposits"))!;

  it("keeps the receipts, payouts and offers a database already has, and the cursor of the walk that read them", async () => {
    await withDatabase(async (pool) => {
      await migrate(pool, loadMigrations().filter((m) => m.version < ADD.version));
      await pool.query("insert into gateway_receipts (contract_hash, erc20, deposit_id, recipient, amount, created_at, created_offset) values ($1, $2, $2, $2, 5, now(), 10)", [Buffer.alloc(32, 1), Buffer.alloc(20, 2)]);
      await pool.query("insert into gateway_payouts (contract_hash, erc20, payout_id, amount, created_at, created_offset) values ($1, $2, $1, 7, now(), 20)", [Buffer.alloc(32, 3), Buffer.alloc(20, 2)]);
      await pool.query("insert into gateway_offers (contract_hash, payout_id, execute_before) values ($1, $1, now())", [Buffer.alloc(32, 4)]);
      await pool.query("insert into meta (key, value) values ('status_participant', 'p'), ('status_offset', '30')");
      expect(await migrate(pool, loadMigrations().filter((m) => m.version <= ADD.version))).toMatchObject({ applied: [ADD.version] });
      for (const t of ["gateway_receipts", "gateway_payouts", "gateway_offers"]) expect(Number((await pool.query(`select count(*) from ${t}`)).rows[0].count)).toBe(1);
      expect((await pool.query("select key, value from meta where key like 'status_%' order by key")).rows).toEqual([{ key: "status_offset", value: "30" }, { key: "status_participant", value: "p" }]);
    });
  });
});

describe.skipIf(!TEST_URL)("the migration that adds where a held deposit is going", () => {
  checkRequired();
  const ADD = loadMigrations().find((m) => m.name.includes("held_destination"))!;

  it("keeps the held deposits a database already has, with no destination until the walk reads them again, and takes a destination after", async () => {
    await withDatabase(async (pool) => {
      await migrate(pool, loadMigrations().filter((m) => m.version < ADD.version));
      await pool.query("insert into gateway_held (contract_hash, erc20, deposit_id, recipient, amount, created_at) values ($1, $2, $1, $2, 5, now())", [Buffer.alloc(32, 1), Buffer.alloc(20, 2)]);
      expect(await migrate(pool, loadMigrations().filter((m) => m.version <= ADD.version))).toMatchObject({ applied: [ADD.version] });
      expect((await pool.query("select count(*)::int as n, count(destination)::int as d from gateway_held")).rows[0]).toEqual({ n: 1, d: 0 });
      await pool.query("insert into gateway_held (contract_hash, erc20, deposit_id, recipient, destination, amount, created_at) values ($1, $2, $1, $2, $3, 6, now())", [Buffer.alloc(32, 9), Buffer.alloc(20, 2), Buffer.alloc(20, 7)]);
      expect((await pool.query("select count(*)::int as n, count(destination)::int as d from gateway_held")).rows[0]).toEqual({ n: 2, d: 1 });
    });
  });
});

describe.skipIf(!TEST_URL)("the migration that gives back the dictionary ids", () => {
  checkRequired();
  const TABLES = ["canton_synchronizers", "canton_templates", "canton_parties", "canton_participants"];
  const RESTART = loadMigrations().find((m) => m.name.includes("dictionary_id_restart"))!;
  const next = async (pool: import("pg").Pool, t: string) => Number((await pool.query(`select nextval(pg_get_serial_sequence('${t}', 'id')) as n`)).rows[0].n);

  it("restarts a sequence that burned its ids just above the highest id in use, and does nothing when run again", async () => {
    await withDatabase(async (pool) => {
      await migrate(pool);
      await pool.query("insert into canton_synchronizers (synchronizer_id, first_seen) values ('s', now())");
      await pool.query("insert into canton_parties (party, role) values ('a', 'operator'), ('b', 'confirmer')");
      // Burn ids the way the old insert did: an id taken with no row added.
      for (let i = 0; i < 500; i++) await next(pool, "canton_parties");
      await pool.query("select setval(pg_get_serial_sequence('canton_templates', 'id'), 300)");
      await pool.query(RESTART.sql);
      await pool.query(RESTART.sql);
      expect(await next(pool, "canton_parties")).toBe(3);
      expect(await next(pool, "canton_synchronizers")).toBe(2);
      // An empty table starts again at 1, whatever its sequence had reached.
      expect(await next(pool, "canton_templates")).toBe(1);
      expect(await next(pool, "canton_participants")).toBe(1);
      for (const t of TABLES) expect(Number((await pool.query(`select count(*) as n from ${t}`)).rows[0].n)).toBeLessThanOrEqual(2);
    });
  });
});

describe.skipIf(!TEST_URL)("the migration that marks the blocks dropped for a held deposit that was taken back", () => {
  checkRequired();
  const ADD = loadMigrations().find((m) => m.name.includes("attempt_taken_back"))!;
  const RUN = "00000000-0000-4000-8000-000000000001";
  const HELD = "the held deposit's transfer 00305b97 is not active, or not visible to the builder";
  const hash = (n: number) => Buffer.alloc(32, n);

  it("marks the failed block whose rebuild left a held deposit out, and the block cancelled by it, and no other", async () => {
    await withDatabase(async (pool) => {
      await migrate(pool, loadMigrations().filter((m) => m.version < ADD.version));
      await pool.query("insert into producer_runs (run_id, started_at, strategy, settings, source_commit) values ($1, now(), 'on_demand', '{}', '')", [RUN]);
      const at = (s: number) => new Date(Date.UTC(2026, 11, 4, 0, 26, s));
      const attempt = (seq: number, number: number, o: { outcome: string; proof?: string | null; submitted?: boolean; cut: number; answered?: number | null }) =>
        pool.query(
          `insert into block_attempts (run_id, attempt_seq, number, block_hash, strategy, cut_reason, cut_at, tx_count, proof_outcome, submitted_at, outcome, answered_at)
           values ($1, $2, $3, $4, 'on_demand', 'pool', $5, 2, $6, $7, $8, $9)`,
          [RUN, seq, number, hash(seq), at(o.cut), o.proof === undefined ? "ok" : o.proof, o.submitted ? at(o.cut + 8) : null, o.outcome, o.answered === undefined || o.answered === null ? null : at(o.answered)]);
      const tx = (seq: number, h: number, leftOut: string | null, position: number) =>
        pool.query("insert into attempt_transactions (attempt_id, position, tx_hash, left_out_reason) select attempt_id, $2, $3, $4 from block_attempts where attempt_seq = $1", [seq, position, hash(h), leftOut]);
      // 1: dropped before the Advance; its rebuild, 3, leaves transaction 0xaa out for a held deposit. 2: cancelled by it.
      await attempt(1, 100, { outcome: "failed", cut: 0, answered: 10 });
      await attempt(2, 101, { outcome: "cancelled", cut: 5 });
      await attempt(3, 100, { outcome: "committed", cut: 12, submitted: true, answered: 20 });
      await tx(1, 0xaa, null, 0); await tx(1, 0xbb, null, 1); await tx(3, 0xaa, HELD, 0); await tx(3, 0xbb, null, 1);
      // 4: a failed block whose rebuild leaves its transaction out for another reason; 5: failed after the proof failed; 6: refused by Canton, with a held rebuild
      await attempt(4, 200, { outcome: "failed", cut: 30, answered: 40 });
      await attempt(5, 201, { outcome: "failed", proof: "failed", cut: 31, answered: 41 });
      await attempt(6, 202, { outcome: "refused", cut: 32, submitted: true, answered: 42 });
      await attempt(7, 200, { outcome: "committed", cut: 45, submitted: true, answered: 50 });
      await attempt(8, 201, { outcome: "committed", cut: 45, submitted: true, answered: 50 });
      await attempt(9, 202, { outcome: "committed", cut: 45, submitted: true, answered: 50 });
      await tx(4, 0xcc, null, 0); await tx(7, 0xcc, "its deposit leg has no Canton side: no deposit request", 0);
      await tx(5, 0xdd, null, 0); await tx(8, 0xdd, HELD, 0);
      await tx(6, 0xee, null, 0); await tx(9, 0xee, HELD, 0);
      expect(await migrate(pool, loadMigrations().filter((m) => m.version <= ADD.version))).toMatchObject({ applied: [ADD.version] });
      const rows = (await pool.query("select attempt_seq, held_taken_back, depends_on_seq from block_attempts order by attempt_seq")).rows;
      expect(rows.map((x) => [x.attempt_seq, x.held_taken_back, x.depends_on_seq])).toEqual([
        [1, true, null], [2, false, 1], [3, false, null], [4, false, null], [5, false, null], [6, false, null], [7, false, null], [8, false, null], [9, false, null],
      ]);
    });
  });
});
