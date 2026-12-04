import { describe, expect, it } from "vitest";
import type { Pool } from "pg";
import { createAccountRest } from "./account-rest.ts";
import { accountRoutes } from "./account-routes.ts";
import type { Answer } from "../api.ts";

const buf = (a: string) => Buffer.from(a.slice(2), "hex");
const PLAIN = "0x" + "11".repeat(20), TREX = "0x" + "22".repeat(20), LISTED = "0x" + "33".repeat(20);
const tokenRow = (address: string, trex?: boolean) => ({
  address: buf(address), standard: "ERC-20", name: "T", symbol: "T", decimals: 6, total_supply: "1", total_supply_block: 1, holder_count: 1, transfer_count: 1, first_transfer_block: 1, metadata_status: "read", gateway_wrapped: false,
  balance_mode: "derived", creator: null, creation_block: null, verified: false, created_ts: null, ...(trex === undefined ? {} : { trex }),
});

/** A pool that answers the token reads with a row for each address; whether a row says it is a T-REX proxy is what the explorer's proxies table says. */
function pool(trexOf: Record<string, boolean>, sqls: string[] = [], params: unknown[][] = [], counts: Record<string, unknown>[] = []): Pool {
  return {
    query: async (sql: string, values: unknown[] = []) => {
      sqls.push(sql);
      params.push(values);
      if (/group by standard/.test(sql)) return { rows: counts };
      if (/from blocks order by number/.test(sql)) return { rows: [{ number: 5 }] };
      if (/from cursors/.test(sql)) return { rows: [{ position: 5 }] };
      if (/from tokens tk join contracts/.test(sql)) return { rows: Object.entries(trexOf).map(([a, t]) => tokenRow(a, /as trex/.test(sql) ? t : undefined)) };
      return { rows: [] };
    },
  } as unknown as Pool;
}
const get = async (rest: ReturnType<typeof createAccountRest>, path: string): Promise<Record<string, any>> => { // eslint-disable-line @typescript-eslint/no-explicit-any
  const routes = accountRoutes({ accounts: rest, reth: {} as never, search: async (): Promise<Answer> => ({ status: 404, body: {} }) });
  const [p, q] = path.split("?");
  const a = await routes(p!.split("/").slice(1), new URLSearchParams(q))!();
  expect(a.status).toBe(200);
  return a.body as Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
};
const on = (listed: string[] = []) => ({ on: true, listed: new Set(listed) });

describe("the ERC-3643 mark on a token", () => {
  it("is on a T-REX token the explorer indexed and on a token the setting lists, and on no other; its standard stays ERC-20", async () => {
    const rest = createAccountRest(pool({ [PLAIN]: false, [TREX]: true, [LISTED]: false }), {}, undefined, {}, on([LISTED]));
    const list = await get(rest, "/api/tokens");
    const byAddress = Object.fromEntries(list.items.map((t: any) => [t.address, t])); // eslint-disable-line @typescript-eslint/no-explicit-any
    expect([PLAIN, TREX, LISTED].map((a) => byAddress[a].erc3643)).toEqual([false, true, true]);
    // The view (`/api/rwa/{token}`) is there only for a token the setting lists; a T-REX token it does not list has the mark and no view.
    expect([PLAIN, TREX, LISTED].map((a) => byAddress[a].rwaView)).toEqual([false, false, true]);
    for (const t of list.items) expect(t.standard).toBe("ERC-20");
  });
  it("is in the answer for one token too", async () => {
    const rest = createAccountRest(pool({ [TREX]: true }), {}, undefined, {}, on());
    expect((await get(rest, `/api/tokens/${TREX}`)).erc3643).toBe(true);
    expect((await get(rest, `/api/tokens/${TREX}`)).rwaView).toBe(false);
  });
  it("is off with the switch off: false for every token, and the proxies table is not asked", async () => {
    const sqls: string[] = [];
    const rest = createAccountRest(pool({ [TREX]: true, [LISTED]: true }, sqls), {}, undefined, {}, { on: false, listed: new Set([LISTED]) });
    const list = await get(rest, "/api/tokens");
    expect(list.items.map((t: any) => t.erc3643)).toEqual([false, false]); // eslint-disable-line @typescript-eslint/no-explicit-any
    expect(list.items.map((t: any) => t.rwaView)).toEqual([false, false]); // eslint-disable-line @typescript-eslint/no-explicit-any
    expect(sqls.join("\n")).not.toMatch(/proxies/);
  });
  it("is off by default", async () => {
    const rest = createAccountRest(pool({ [TREX]: true }));
    expect((await get(rest, "/api/tokens")).items[0].erc3643).toBe(false);
  });

  describe("the ERC-3643 filter and count of the token list", () => {
    const COUNTS = [{ standard: "ERC-20", n: "5", g: "1", r: "2" }, { standard: "ERC-721", n: "3", g: "0", r: "0" }];
    const run = async (rest: ReturnType<typeof createAccountRest>, path: string) => {
      const routes = accountRoutes({ accounts: rest, reth: {} as never, search: async (): Promise<Answer> => ({ status: 404, body: {} }) });
      const [p, q] = path.split("?");
      return routes(p!.split("/").slice(1), new URLSearchParams(q))!();
    };
    it("counts the ERC-3643 tokens apart from the standards, and a filter of them is the T-REX proxies and the setting's list, asked in SQL", async () => {
      const sqls: string[] = [], params: unknown[][] = [];
      const rest = createAccountRest(pool({ [TREX]: true }, sqls, params, COUNTS), {}, undefined, {}, on([LISTED]));
      const list = await get(rest, "/api/tokens?erc3643=true");
      expect(list.erc3643Count).toBe(2);
      expect(list.counts).toEqual({ "ERC-20": 5, "ERC-721": 3, "ERC-1155": 0 });
      expect(list.gatewayCount).toBe(1);
      expect(list.total).toBe(2);
      expect(list.items.map((t: any) => t.address)).toEqual([TREX]); // eslint-disable-line @typescript-eslint/no-explicit-any
      const q = sqls.findIndex((s) => /from tokens tk join contracts/.test(s));
      expect(sqls[q]).toMatch(/and \(exists \(select 1 from proxies p where p\.proxy = tk\.address and p\.kind = 'trex'\) or tk\.address = any\(\$\d+::bytea\[\]\)\)/);
      expect(params[q]!.some((v) => Array.isArray(v) && v.length === 1 && Buffer.isBuffer(v[0]) && v[0].equals(buf(LISTED)))).toBe(true);
      // The count is one grouped read with the same test; a list with no filter has the same counts and the whole total.
      expect(sqls.find((s) => /group by standard/.test(s))).toMatch(/count\(\*\) filter \(where \(exists \(select 1 from proxies p where p\.proxy = tokens\.address and p\.kind = 'trex'\)/);
      const all = await get(rest, "/api/tokens");
      expect(all.erc3643Count).toBe(2);
      expect(all.total).toBe(8);
      const std = await get(rest, "/api/tokens?erc3643=true&standard=ERC-20");
      expect(std.total).toBe(2);
      expect((await get(rest, "/api/tokens?erc3643=true&standard=ERC-721")).total).toBe(0);
    });
    it("is none with the switch off: count 0, an empty filter, and the proxies table is not asked", async () => {
      const sqls: string[] = [];
      const rest = createAccountRest(pool({ [TREX]: true }, sqls, [], COUNTS.map((c) => ({ ...c, r: "0" }))), {}, undefined, {}, { on: false, listed: new Set([LISTED]) });
      const list = await get(rest, "/api/tokens?erc3643=true");
      expect(list.erc3643Count).toBe(0);
      expect(list.total).toBe(0);
      expect(sqls.join("\n")).not.toMatch(/proxies/);
      expect(sqls.find((s) => /from tokens tk join contracts/.test(s))).toMatch(/and false/);
    });
    it("takes only true, and not together with gateway", async () => {
      const rest = createAccountRest(pool({}));
      for (const v of ["false", "1", "TRUE", ""]) await expect(run(rest, `/api/tokens?erc3643=${v}`), v).rejects.toThrow(/erc3643 is true/);
      await expect(run(rest, "/api/tokens?erc3643=true&gateway=true")).rejects.toThrow(/cannot be asked together/);
    });
  });
});
