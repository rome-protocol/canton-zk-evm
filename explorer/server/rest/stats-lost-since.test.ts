import { describe, expect, it } from "vitest";
import type { Pool } from "pg";
import { createStatsRest, LIST_MAX } from "./stats-rest.ts";

/** A pool that answers every query with no rows and keeps what it was asked. */
function recorder() {
  const asked: { sql: string; values: unknown[] }[] = [];
  const pool = { query: async (sql: string, values: unknown[] = []) => { asked.push({ sql, values }); return { rows: sql.includes("count(*)") ? [{ n: 0 }] : [] }; } } as unknown as Pool;
  return { pool, asked };
}
const lostQueries = (asked: { sql: string; values: unknown[] }[]) => asked.filter((q) => q.values[0] === "lost");

describe("the lost count with LOST_SINCE (no database)", () => {
  it("asks for lost transactions as it always did when no start is set, and says no start", async () => {
    const { pool, asked } = recorder();
    const got = await createStatsRest(pool).lost();
    expect(got.lostSince).toBeNull();
    for (const q of lostQueries(asked)) { expect(q.sql).not.toContain("accepted_at"); }
    const q = lostQueries(asked);
    expect(q).toHaveLength(2);
    expect(q.map((x) => x.values)).toEqual([["lost"], ["lost", LIST_MAX]]);
  });
  it("keeps out the lost ones accepted before the start, in the count and in the list, and says the start", async () => {
    const { pool, asked } = recorder();
    const start = Date.UTC(2026, 10, 17);
    const got = await createStatsRest(pool, { lostSince: start }).lost();
    expect(got.lostSince).toBe("2026-11-17T00:00:00.000Z");
    const q = lostQueries(asked);
    expect(q).toHaveLength(2);
    for (const x of q) { expect(x.sql).toMatch(/coalesce\(accepted_at, lost_at\) >= \$2/); expect(x.values[1]).toEqual(new Date(start)); }
    expect(q.map((x) => x.values)).toEqual([["lost", new Date(start)], ["lost", new Date(start), LIST_MAX]]);
  });
  it("leaves the dropped ones and the replaced count alone", async () => {
    const { pool, asked } = recorder();
    await createStatsRest(pool, { lostSince: Date.UTC(2026, 10, 17) }).lost();
    for (const q of asked.filter((x) => x.values[0] === "dropped" || x.sql.includes("'replaced'"))) expect(q.sql).not.toContain("accepted_at");
  });
});
