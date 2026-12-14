import { describe, expect, it, vi } from "vitest";
import { createApi } from "../api.ts";
import { loadConfig } from "../config.ts";
import { CACHE_CONTROL } from "./cache.ts";
import { REST_FIELDS as F } from "./fields.ts";
import { createQuantumRest, DAY_MS, QUANTUM_LIST_MAX } from "./quantum-rest.ts";
import { quantumRoutes } from "./quantum-routes.ts";
import { SLH, T, V1, V1_GENESIS } from "../../test/ml-dsa.ts";
import { quantumFor } from "../quantum.ts";

const b = (n: number, len = 20) => Buffer.alloc(len, n);
const hexOf = (n: number, len = 20) => "0x" + b(n, len).toString("hex");

describe("the Quantum Safe counts, from the rows the indexer keeps", () => {
  let standardRows: { key: string; value: string }[] = [{ key: "standard_accounts", value: "6" }, { key: "standard_accounts_block", value: "40" }, { key: "standard_accounts_ready", value: "1" }];
  const rows = (sql: string, values: unknown[]) => {
    if (sql.includes("select key, value from meta")) {
      expect(values).toEqual([["standard_accounts", "standard_accounts_block", "standard_accounts_ready"]]);
      return standardRows;
    }
    if (sql.includes("from meta")) return [{ value: "42" }];
    if (sql.includes("count(distinct sender)")) return [{ accounts: "3", txs: "7", total: "4" }];
    if (sql.includes("distinct on (sender)")) {
      expect(values).toEqual([QUANTUM_LIST_MAX]);
      return [{ sender: b(0xc3), scheme: "SLH-DSA-SHA2-128s", block_number: "39", hash: b(0xf6, 32) }, { sender: b(0xc2), scheme: "ML-DSA-87", block_number: "38", hash: b(0xf5, 32) }, { sender: b(0xc1), scheme: "ML-DSA-65", block_number: "35", hash: null }];
    }
    // The count of the last 24 hours is cut at the first block of that day by time, a day before `NOW`.
    if (sql.includes("from pq_ops where block_number >=")) {
      expect(values).toEqual([new Date(NOW - DAY_MS).toISOString()]);
      return [{ n: "3" }];
    }
    if (sql.includes("select distinct block_number, tx_index from pq_ops")) return [{ n: "4" }];
    if (sql.includes("stats_day")) return [{ n: "100", since: "0", first: "0", at: "1", newest_number: "5", newest_at: "1", tail: "0" }];
    if (sql.includes("from pq_accounts order")) {
      expect(values).toEqual([QUANTUM_LIST_MAX]);
      return [{ account: b(0xa2), owner: b(0xb1), block_number: "40", ts: "1796650000", hash: b(0xf2, 32) }, { account: b(0xa1), owner: b(0xb1), block_number: "30", ts: null, hash: null }];
    }
    if (sql.includes("from pq_accounts")) return [{ n: "2" }];
    if (sql.includes("from (select * from pq_ops order")) {
      expect(values).toEqual([QUANTUM_LIST_MAX]);
      return [{ user_op_hash: b(0x07, 32), sender: b(0xa2), success: true, block_number: "41", ts: "1796650008", hash: b(0xf3, 32) }, { user_op_hash: b(0x06, 32), sender: b(0xa1), success: false, block_number: "31", ts: "1796649000", hash: b(0xf1, 32) }];
    }
    if (sql.includes("from pq_ops")) return [{ n: "5", ok: "4" }];
    throw new Error(`unexpected query: ${sql}`);
  };
  const NOW = Date.UTC(2026, 11, 7, 12);
  const rest = createQuantumRest(async (sql, values) => rows(sql, values ?? []), () => NOW);

  it("gives the block they are counted to, the counts and the newest of each with their transactions", async () => {
    expect(await rest.activity()).toEqual({
      through: 42,
      accounts: { count: 2, total: 4, standard: 6, standardThrough: 40, quantumShare: 0.4, items: [
        { account: hexOf(0xa2), owner: hexOf(0xb1), block: 40, timestamp: 1796650000, txHash: hexOf(0xf2, 32) },
        { account: hexOf(0xa1), owner: hexOf(0xb1), block: 30, timestamp: null, txHash: null },
      ] },
      frames: { accounts: { count: 3, items: [
        { account: hexOf(0xc3), scheme: "SLH-DSA-SHA2-128s", block: 39, txHash: hexOf(0xf6, 32) },
        { account: hexOf(0xc2), scheme: "ML-DSA-87", block: 38, txHash: hexOf(0xf5, 32) },
        { account: hexOf(0xc1), scheme: "ML-DSA-65", block: 35, txHash: null },
      ] }, transactions: { count: 7 } },
      operations: { count: 5, succeeded: 4, last24h: 3, items: [
        { userOpHash: hexOf(7, 32), sender: hexOf(0xa2), success: true, block: 41, timestamp: 1796650008, txHash: hexOf(0xf3, 32) },
        { userOpHash: hexOf(6, 32), sender: hexOf(0xa1), success: false, block: 31, timestamp: 1796649000, txHash: hexOf(0xf1, 32) },
      ] },
      transactions: { withQuantum: 4, total: 100, share: 0.04 },
    });
  });

  it("gives no count of standard accounts, and no share, until its first pass has reached the newest block (a partial count is never given)", async () => {
    standardRows = [{ key: "standard_accounts", value: "3" }, { key: "standard_accounts_block", value: "20" }];
    const a = (await rest.activity()).accounts;
    expect(a).toMatchObject({ count: 2, standard: null, standardThrough: null, quantumShare: null });
    standardRows = [];
    expect((await rest.activity()).accounts).toMatchObject({ standard: null, quantumShare: null });
  });

  it("has a share of 0 when no account is quantum-safe yet, and none where both counts are 0", async () => {
    const make = (q: string, standard: string) => createQuantumRest(async (sql) => {
      if (sql.includes("count(distinct sender)")) return [{ accounts: "0", txs: "0", total: q }];
      if (sql.includes("select key, value from meta")) return [{ key: "standard_accounts", value: standard }, { key: "standard_accounts_block", value: "9" }, { key: "standard_accounts_ready", value: "1" }];
      if (sql.includes("from pq_accounts") && !sql.includes("order")) return [{ n: q }];
      if (sql.includes("from meta")) return [{ value: "42" }];
      return sql.includes("count(*)") ? [{ n: "0", ok: "0" }] : [];
    });
    expect((await make("0", "5").activity()).accounts).toMatchObject({ count: 0, standard: 5, quantumShare: 0 });
    // the share counts every quantum-safe account, the frame accounts too: 3 of 3 + 9
    expect((await make("3", "9").activity()).accounts).toMatchObject({ total: 3, standard: 9, quantumShare: 0.25 });
    expect((await make("0", "0").activity()).accounts).toMatchObject({ count: 0, standard: 0, quantumShare: null });
  });

  it("says which of some addresses the factory made, and the block the accounts are counted to", async () => {
    const seen: unknown[][] = [];
    const r = createQuantumRest(async (sql, values) => {
      if (sql.includes("from meta")) return [{ value: "42" }];
      seen.push(values ?? []);
      return [{ account: b(0xa2) }];
    });
    expect(await r.accountsAmong([hexOf(0xa1), hexOf(0xa2)])).toEqual({ through: 42, accounts: new Set([hexOf(0xa2)]) });
    expect(seen[0]![0]).toEqual([b(0xa1), b(0xa2)]);
    expect(await r.accountsAmong([])).toEqual({ through: null, accounts: new Set() });
  });

  it("says no block and no activity before the indexer has made its first pass", async () => {
    const empty = createQuantumRest(async (sql) => (sql.includes("count(*)") ? [{ n: "0", ok: "0" }] : []));
    expect(await empty.activity()).toEqual({ through: null, accounts: { count: 0, total: 0, items: [], standard: null, standardThrough: null, quantumShare: null }, frames: { accounts: { count: 0, items: [] }, transactions: { count: 0 } }, operations: { count: 0, succeeded: 0, last24h: 0, items: [] }, transactions: { withQuantum: 0, total: null, share: null } });
  });
});

describe("GET /api/quantum", () => {
  const deployment = quantumFor(770101)!;
  const activity = { through: 42, accounts: { count: 1, total: 2, standard: 6, standardThrough: 40, quantumShare: 0.25, items: [{ account: hexOf(0xa1), owner: hexOf(0xb1), block: 3, timestamp: 5, txHash: null }] }, frames: { accounts: { count: 2, items: [{ account: hexOf(0xc1), scheme: "ML-DSA-65" as const, block: 9, txHash: hexOf(0xf2, 32) }, { account: hexOf(0xc3), scheme: "SLH-DSA-SHA2-128s" as const, block: 10, txHash: hexOf(0xf6, 32) }] }, transactions: { count: 4 } }, operations: { count: 1, succeeded: 1, last24h: 1, items: [{ userOpHash: hexOf(7, 32), sender: hexOf(0xa1), success: true, block: 4, timestamp: 6, txHash: hexOf(0xf1, 32) }] }, transactions: { withQuantum: 1, total: 10, share: 0.1 } };
  const headAt = (timestamp: number) => ({ block: async (id: string) => (id === "latest" ? { timestamp } : null) }) as never;
  const routesAt = (reth: never, mlDsa: typeof V1 | null = V1, slhDsa: typeof SLH | null = null) => quantumRoutes({ quantum: { activity: async () => activity }, deployment, mlDsa, slhDsa, reth, makeUrl: "https://swap.example/" });
  const routes = routesAt(headAt(T));
  const get = async (r = routes) => r(["api", "quantum"], new URLSearchParams())!();
  const keys = (o: object) => Object.keys(o).sort();

  it("is the one route", () => {
    expect(routes.paths).toEqual(["/api/quantum"]);
  });

  it("answers in exactly the fields of its allowlists, cached for a few seconds, with the Swap's address where the deployment names it", async () => {
    const a = await get();
    expect(a.status).toBe(200);
    expect(a.headers?.["cache-control"]).toBe(CACHE_CONTROL.composite);
    const body = a.body as Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
    expect(keys(body)).toEqual([...F.quantum].sort());
    expect(keys(body.precompiles[0])).toEqual([...F.quantumPrecompile].sort());
    expect(keys(body.accounts)).toEqual([...F.quantumAccounts].sort());
    expect(keys(body.accounts.items[0])).toEqual([...F.quantumAccount].sort());
    expect(keys(body.frames)).toEqual([...F.quantumFrames].sort());
    expect(keys(body.frames.accounts)).toEqual([...F.quantumFrameAccounts].sort());
    expect(keys(body.frames.accounts.items[0])).toEqual([...F.quantumFrameAccount].sort());
    expect(keys(body.frames.transactions)).toEqual([...F.quantumFrameTransactions].sort());
    expect(body.frames).toEqual({ accounts: { count: 2, items: [{ account: hexOf(0xc1), scheme: "ML-DSA-65", block: 9, txHash: hexOf(0xf2, 32) }, { account: hexOf(0xc3), scheme: "SLH-DSA-SHA2-128s", block: 10, txHash: hexOf(0xf6, 32) }] }, transactions: { count: 4 } });
    expect(body.accounts).toMatchObject({ count: 1, total: 2, standard: 6, quantumShare: 0.25 });
    expect(keys(body.operations)).toEqual([...F.quantumOperations].sort());
    expect(keys(body.operations.items[0])).toEqual([...F.quantumOperation].sort());
    expect(keys(body.transactions)).toEqual([...F.quantumTransactions].sort());
    expect(body).toMatchObject({ through: 42, entryPoint: deployment.entryPoint, factory: deployment.factory, validator: deployment.validator, makeUrl: "https://swap.example/", docsUrl: deployment.docsUrl, bundlerUrl: deployment.bundlerUrl });
  });

  it("lists the ML-DSA precompiles in force at the head's time from the chain's settings: the 12-07 prices and the scheduled ones before T, the release's and 0x14 at T", async () => {
    const at = async (t: number) => (await get(routesAt(headAt(t)))).body as { precompilesLiveSince: string; precompiles: Record<string, unknown>[] };
    const before = await at(T - 1);
    expect(before.precompilesLiveSince).toBe("2026-12-07T13:42:00Z");
    expect(before.precompiles.map((p) => [p.address, p.baseGas, p.perWordGas, p.liveSince, p.priceSince, p.later])).toEqual([
      ["0x0000000000000000000000000000000000000012", 39168, 42, "2026-12-07T13:42:00Z", "2026-12-07T13:42:00Z", [{ since: "2026-12-12T09:00:00Z", baseGas: 24057, perWordGas: 6 }]],
      ["0x0000000000000000000000000000000000000013", 65720, 42, "2026-12-07T13:42:00Z", "2026-12-07T13:42:00Z", [{ since: "2026-12-12T09:00:00Z", baseGas: 37380, perWordGas: 6 }]],
    ]);
    const after = await at(T);
    expect(after.precompilesLiveSince).toBe("2026-12-07T13:42:00Z");
    expect(after.precompiles.map((p) => [String(p.address).slice(-2), p.baseGas, p.perWordGas, p.liveSince, p.priceSince, p.later])).toEqual([
      ["12", 24057, 6, "2026-12-07T13:42:00Z", "2026-12-12T09:00:00Z", []], ["13", 37380, 6, "2026-12-07T13:42:00Z", "2026-12-12T09:00:00Z", []], ["14", 56743, 6, "2026-12-12T09:00:00Z", "2026-12-12T09:00:00Z", []],
    ]);
  });

  it("lists 0x15 to 0x17 from ostiaSlhDsa.time with its base and word price and no later price: none before it, none where the chain has no ostiaSlhDsa", async () => {
    type Body = { precompilesLiveSince: string | null; precompiles: Record<string, unknown>[] };
    const at = async (t: number, slh: typeof SLH | null = SLH, ml: typeof V1 | null = V1) => (await get(routesAt(headAt(t), ml, slh))).body as Body;
    expect((await at(SLH.time - 1)).precompiles).toEqual([]);
    expect((await at(T, null)).precompiles.map((p) => String(p.address).slice(-2))).toEqual(["12", "13", "14"]);
    const only = await at(SLH.time);
    expect(only.precompiles.map((p) => [String(p.address).slice(-2), p.name, p.baseGas, p.perWordGas, p.liveSince, p.priceSince, p.later])).toEqual([
      ["15", "SLH-DSA-SHA2-128s", 1000, 6, "1970-01-01T00:01:40Z", "1970-01-01T00:01:40Z", []], ["16", "SLH-DSA-SHA2-192s", 2000, 6, "1970-01-01T00:01:40Z", "1970-01-01T00:01:40Z", []], ["17", "SLH-DSA-SHA2-256s", 3000, 6, "1970-01-01T00:01:40Z", "1970-01-01T00:01:40Z", []],
    ]);
    expect(keys(only.precompiles[0]!)).toEqual([...F.quantumPrecompile].sort());
    expect((await at(T)).precompiles.map((p) => String(p.address).slice(-2))).toEqual(["12", "13", "14", "15", "16", "17"]);
  });

  it("starts the precompiles at the earliest time of the families the genesis has: ostiaMlDsa's, ostiaSlhDsa's, or null with neither", async () => {
    const live = async (ml: typeof V1 | null, slh: typeof SLH | null) => ((await get(routesAt(headAt(T), ml, slh))).body as { precompilesLiveSince: string | null }).precompilesLiveSince;
    expect(await live(null, SLH)).toBe("1970-01-01T00:01:40Z");
    expect(await live(V1, null)).toBe("2026-12-07T13:42:00Z");
    expect(await live(V1, SLH)).toBe("1970-01-01T00:01:40Z");
    expect(await live(V1, { ...SLH, time: T })).toBe("2026-12-07T13:42:00Z");
    expect(await live(null, null)).toBeNull();
  });

  it("lists no ML-DSA precompile and no start time without settings, and says the node cannot be read when the head's time cannot be", async () => {
    const none = (await get(routesAt(headAt(T), null))).body as { precompilesLiveSince: string | null; precompiles: unknown[] };
    expect(none).toMatchObject({ precompilesLiveSince: null, precompiles: [] });
    const a = await get(routesAt({ block: async () => { throw new Error("down"); } } as never));
    expect([a.status, a.body]).toEqual([502, { error: "the node cannot be read right now" }]);
  });
});

describe("the Quantum Safe page in the API", () => {
  const pins = "programVK=0x" + "cd".repeat(32) + "\nrootC=0x" + "ef".repeat(32) + "\n";
  const down = async () => { throw new Error("down"); };
  const rest = createQuantumRest(async (sql) => (sql.includes("count(*)") ? [{ n: "0", ok: "0" }] : []));
  /** An explorer whose reth, Canton and database cannot be read, which is enough for the status and for a route that reads only its own rows. */
  const boot = (env: Record<string, string>, withRest: boolean, head?: { genesis: string; timestamp: number }) => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const config = loadConfig({ READER_PARTY: "reader::1220" + "ab".repeat(32), PINS_FILE: "guest.txt", ...env }, (file) => (head && file === env.GENESIS_FILE ? head.genesis : pins));
    const reth = head ? { block: async (id: string) => (id === "latest" ? { timestamp: head.timestamp } : null) } : { block: async () => undefined };
    return createApi({ config, reth: reth as never, ledger: { ledgerEnd: down } as never, chain: { head: down, latest: down, indexer: down, indexFacts: down } as never, ...(withRest ? { quantum: rest } : {}) });
  };

  it("has the page where the chain has a deployment and the page is on: the status says so, and the route answers", async () => {
    const api = boot({}, true);
    expect((await api("GET", "/api/status")).body).toMatchObject({ quantumSafe: true });
    const a = await api("GET", "/api/quantum");
    expect(a.status).toBe(200);
    expect(a.body).toMatchObject({ through: null, entryPoint: quantumFor(770101)!.entryPoint, makeUrl: quantumFor(770101)!.makeUrl, accounts: { count: 0, items: [], standard: null, standardThrough: null, quantumShare: null }, operations: { last24h: 0 }, transactions: { withQuantum: 0, total: null, share: null } });
  });

  it("lists the ML-DSA precompiles from the genesis the explorer is given, in both /api/quantum and /api/precompiles, at the head's time", async () => {
    const genesis = JSON.stringify({ config: { ostiaMlDsa: V1_GENESIS }, alloc: {} });
    const api = boot({ GENESIS_FILE: "genesis.json" }, true, { genesis, timestamp: T });
    const quantum = (await api("GET", "/api/quantum")).body as { precompiles: { address: string; baseGas: number; perWordGas: number }[] };
    const precompiles = (await api("GET", "/api/precompiles")).body as { items: { address: string; gas: string }[] };
    expect(quantum.precompiles.map((p) => [p.address.slice(-2), p.baseGas, p.perWordGas])).toEqual([["12", 24057, 6], ["13", 37380, 6], ["14", 56743, 6]]);
    expect(precompiles.items.filter((p) => /^0x0{38}1[234]$/.test(p.address)).map((p) => [p.address.slice(-2), p.gas])).toEqual([
      ["12", "24,057 + 6 per 32-byte word of the message"], ["13", "37,380 + 6 per 32-byte word of the message"], ["14", "56,743 + 6 per 32-byte word of the message"],
    ]);
    // without a genesis the explorer lists no ML-DSA precompile
    const none = (await boot({}, true)("GET", "/api/quantum")).body as { precompiles: unknown[] };
    expect(none.precompiles).toEqual([]);
  });

  it("lists the SLH-DSA precompiles from the genesis's ostiaSlhDsa, beside the ML-DSA ones, in both /api/quantum and /api/precompiles, at the head's time", async () => {
    const genesis = JSON.stringify({ config: { ostiaMlDsa: V1_GENESIS, ostiaSlhDsa: { ...SLH, time: T + 1000 } }, alloc: {} });
    const names = async (timestamp: number) => {
      const api = boot({ GENESIS_FILE: "genesis.json" }, true, { genesis, timestamp });
      const quantum = (await api("GET", "/api/quantum")).body as { precompiles: { address: string; baseGas: number }[]; precompilesLiveSince: string };
      const precompiles = (await api("GET", "/api/precompiles")).body as { items: { address: string; gas: string; what: string }[] };
      return { quantum, slh: precompiles.items.filter((p) => /^0x0{38}1[567]$/.test(p.address)) };
    };
    const before = await names(T + 999);
    expect([before.quantum.precompiles.length, before.slh]).toEqual([3, []]);
    const after = await names(T + 1000);
    expect(after.quantum.precompiles.filter((p) => /1[567]$/.test(p.address)).map((p) => [p.address.slice(-2), p.baseGas])).toEqual([["15", 1000], ["16", 2000], ["17", 3000]]);
    expect(after.quantum.precompilesLiveSince).toBe("2026-12-07T13:42:00Z");
    expect(after.slh.map((p) => [p.address.slice(-2), p.gas])).toEqual([["15", "1,000 + 6 per 32-byte word of the message"], ["16", "2,000 + 6 per 32-byte word of the message"], ["17", "3,000 + 6 per 32-byte word of the message"]]);
    for (const p of after.slh) expect(p.what).toContain("(FIPS 205)");
    // an ostiaSlhDsa of the wrong shape stops the server
    expect(() => boot({ GENESIS_FILE: "genesis.json" }, true, { genesis: JSON.stringify({ config: { ostiaSlhDsa: { ...SLH, extra: 1 } } }), timestamp: T })).toThrow(/GENESIS_FILE genesis.json: ostiaSlhDsa/);
  });

  it("uses the Swap's own address for the button where the deployment names it", async () => {
    const a = await boot({ SWAP_URL: "https://swap.example/" }, true)("GET", "/api/quantum");
    expect(a.body).toMatchObject({ makeUrl: "https://swap.example/quantum-safe" });
  });

  it("has no page with the setting at 0, on a chain with no deployment, or with no database: the status says so, and the route is a 404", async () => {
    for (const api of [boot({ EXPLORER_QUANTUM: "0" }, true), boot({ CHAIN_ID: "770102" }, true), boot({}, false)]) {
      expect((await api("GET", "/api/status")).body).toMatchObject({ quantumSafe: false });
      expect((await api("GET", "/api/quantum")).status).toBe(404);
    }
  });
});
