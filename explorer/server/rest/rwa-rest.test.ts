import { describe, expect, it } from "vitest";
import { encodeFunctionData, parseAbi } from "viem";
import { RethError } from "../reth.ts";
import type { RwaAsset } from "../rwa/settings.ts";
import { A, fakeChain, type Fns } from "../rwa/fake-chain.ts";
import { TOPIC } from "../rwa/replay.ts";
import { createRwaRest } from "./rwa-rest.ts";

const token = A(1), GATE = A(2), COMPLIANCE = A(3), MODULE = A(4), FEED = A(5), REGISTRY = A(6), STORAGE = A(7), TOPICS = A(8), ISSUERS = A(9), WRAPPED = A(10);
const remote_token = A(21), R_GATE = A(22), R_COMPLIANCE = A(23), R_MODULE = A(24), R_FEED = A(25);
const POOL_S = A(41), POOL_X = A(42), x_token = A(43), X_COMPLIANCE = A(44), X_MODULE = A(45), X_FEED = A(46);
const KYC = A(30), IDENTITY = A(31), OWNER = A(32), AGENT = A(33);
const buf = (a: string) => Buffer.from(a.slice(2), "hex");
const word = (a: string) => Buffer.from(a.slice(2).padStart(64, "0"), "hex");
const num = (n: bigint) => Buffer.from(n.toString(16).padStart(64, "0"), "hex");

const asset: RwaAsset = {
  token: token, gate: GATE, kycProvider: { name: "Acme KYC", url: "https://kyc.example" },
  chains: [{ name: "Sepolia", rpcUrl: "https://rpc.sepolia.example", token: remote_token, gate: R_GATE, gateRoute: 1, remoteRoute: 2, pools: [] }],
};

/** Ostia as the chain holds it at block 100: a token with a registry, a gate, a wrapped token and a cap. Wrapped has 10 decimals, the token 6. */
const ostia = (over: Record<string, Fns> = {}): Record<string, Fns> => ({
  [token]: {
    name: () => "Acme Bond", symbol: () => "ACME", decimals: () => 6, totalSupply: () => 700n, owner: () => OWNER, paused: () => false, version: () => "4.1.3", onchainID: () => IDENTITY,
    identityRegistry: () => REGISTRY, compliance: () => COMPLIANCE, isAgent: (a: string) => [GATE, AGENT].includes(a.toLowerCase()),
  },
  [REGISTRY]: { owner: () => OWNER, identityStorage: () => STORAGE, issuersRegistry: () => ISSUERS, topicsRegistry: () => TOPICS, isAgent: (a: string) => a.toLowerCase() === AGENT },
  [TOPICS]: { getClaimTopics: () => [1n] },
  [ISSUERS]: { getTrustedIssuers: () => [KYC], getTrustedIssuerClaimTopics: () => [1n] },
  [COMPLIANCE]: { getModules: () => [MODULE] },
  [MODULE]: { feeds: (c: string) => (c.toLowerCase() === COMPLIANCE ? FEED : "0x" + "00".repeat(20)) },
  [FEED]: { channels: () => [GATE], latestRoundData: () => [1n, 700n, 1n, 1n, 1n] },
  [GATE]: { wrappedToken: () => WRAPPED, netInflow: () => 700n, totalIn: () => 0n, totalOut: () => 300n, routeOut: (id: bigint) => (id === 1n ? 300n : 0n), routeIn: () => 0n },
  [WRAPPED]: { decimals: () => 10, totalSupply: () => 10_000_000n, balanceOf: (a: string) => (a.toLowerCase() === GATE ? 10_000_000n : 0n) },
  ...over,
});
const sepolia = (over: Record<string, Fns> = {}): Record<string, Fns> => ({
  [remote_token]: { decimals: () => 6, totalSupply: () => 250n, compliance: () => R_COMPLIANCE },
  [R_GATE]: { netInflow: () => 250n, totalIn: () => 250n, totalOut: () => 0n, routeOut: () => 0n, routeIn: (id: bigint) => (id === 2n ? 250n : 0n) },
  [R_COMPLIANCE]: { getModules: () => [R_MODULE] },
  [R_MODULE]: { feeds: (c: string) => (c.toLowerCase() === R_COMPLIANCE ? R_FEED : "0x" + "00".repeat(20)) },
  [R_FEED]: { channels: () => [R_GATE], latestRoundData: () => [1n, 250n, 1n, 1n, 1n] },
  ...over,
});

type Row = Record<string, unknown>;
interface Db { logs?: Row[]; txs?: Row[]; registered?: number; canton?: Row | null; funded?: string; head?: number | null; seen?: { sql: string; values: unknown[] }[] }
const log = (address: string, block: number, topic0: string, topics: Buffer[] = [], data: Buffer = Buffer.alloc(0)): Row => ({ address: buf(address), block_number: block, log_index: block, topic0: buf(topic0), topic1: topics[0] ?? null, topic2: topics[1] ?? null, topic3: topics[2] ?? null, data, hash: Buffer.alloc(32, block) });
function query(db: Db) {
  return async (sql: string, values: unknown[] = []): Promise<Row[]> => {
    db.seen?.push({ sql, values });
    if (/from blocks order by number/.test(sql)) return db.head === null ? [] : [{ number: db.head ?? 100 }];
    if (/count\(\*\) filter/.test(sql)) return [{ n: db.registered ?? 0 }];
    if (/from logs l/.test(sql)) {
      const at = (values[0] as Buffer).toString("hex"), topics = (values[1] as Buffer[]).map((t) => t.toString("hex"));
      const rows = (db.logs ?? []).filter((r) => (r.address as Buffer).toString("hex") === at && topics.includes((r.topic0 as Buffer).toString("hex")));
      return /order by l\.block_number desc/.test(sql) ? [...rows].reverse().slice(0, 20) : rows;
    }
    if (/from transactions t/.test(sql)) return db.txs ?? [];
    if (/from gateway_tokens/.test(sql)) return db.canton === undefined ? [{ custody: "10000000", open_receipts: "0", open_payouts: "0", supply: "10000000", supply_block: "99", read_at: "2026-11-29T10:00:00Z" }] : db.canton === null ? [] : [db.canton];
    if (/from canton_funded_claims/.test(sql)) return [{ n: db.funded ?? "0" }];
    return [];
  };
}
const make = (db: Db = {}, o: { ostia?: Record<string, Fns>; remote?: Record<string, Fns>; remotes?: Record<string, Record<string, Fns>>; assets?: RwaAsset[]; blocks?: number[]; urls?: string[] } = {}) =>
  createRwaRest({
    rwa: { on: true, assets: o.assets ?? [asset] }, chainName: "Ostia", query: query(db),
    ostia: (block) => { o.blocks?.push(block); return fakeChain(o.ostia ?? ostia()); },
    remote: (url) => { o.urls?.push(url); return fakeChain(o.remotes?.[url] ?? o.remote ?? sepolia()); },
  });

describe("the ERC-3643 view", () => {
  const abi = parseAbi(["function forcedTransfer(address,address,uint256) returns (bool)"]);
  const rows = (): Db => ({
    registered: 3,
    logs: [
      log(token, 10, TOPIC.agentAdded, [word(GATE)]), log(token, 11, TOPIC.agentAdded, [word(AGENT)]), log(token, 12, TOPIC.agentAdded, [word(A(77))]), log(token, 13, TOPIC.agentRemoved, [word(A(77))]),
      log(token, 20, TOPIC.addressFrozen, [word(A(40)), num(1n), word(OWNER)]), log(token, 21, TOPIC.tokensFrozen, [word(A(41))], num(25n)),
      log(token, 30, TOPIC.recoverySuccess, [word(A(50)), word(A(51)), word(IDENTITY)]),
      log(REGISTRY, 5, TOPIC.agentAdded, [word(AGENT)]), log(REGISTRY, 6, TOPIC.identityRegistered, [word(A(60)), word(IDENTITY)]),
    ],
    txs: [{ block_number: 40, hash: Buffer.alloc(32, 40), from_address: buf(AGENT), input: Buffer.from(encodeFunctionData({ abi, functionName: "forcedTransfer", args: [A(40) as `0x${string}`, A(61) as `0x${string}`, 500n] }).slice(2), "hex") }],
  });

  it("is made of the token's own reads, its registries, and what its logs and calls say, as of the newest final block", async () => {
    const blocks: number[] = [];
    const v = (await make(rows(), { blocks }).view(token))!;
    expect(new Set(blocks)).toEqual(new Set([100]));
    expect(v).toMatchObject({
      token: token, through: 100, name: "Acme Bond", symbol: "ACME", decimals: 6, totalSupply: "700", owner: OWNER, paused: false, version: "4.1.3", onchainId: IDENTITY,
      kycProvider: { name: "Acme KYC", url: "https://kyc.example" },
      claimTopics: ["1"], trustedIssuers: [{ address: KYC, topics: ["1"] }], compliance: { address: COMPLIANCE, modules: [MODULE] },
    });
    expect(v.identityRegistry).toMatchObject({ address: REGISTRY, owner: OWNER, storage: STORAGE, topicsRegistry: TOPICS, issuersRegistry: ISSUERS, registered: 3 });
    expect(v.identityRegistry!.agents).toEqual([{ address: AGENT, label: null }]);
    expect(v.identityRegistry!.changes).toEqual([{ block: 6, txHash: "0x" + "06".repeat(32), wallet: A(60), identity: IDENTITY, kind: "registered" }]);
  });

  it("lists the token's agents with the gate named, and only the ones that still are agents", async () => {
    const v = (await make(rows()).view(token))!;
    expect(v.agents).toEqual([{ address: GATE, label: "issuer gate" }, { address: AGENT, label: null }]);
    // An agent the logs say is still added but the token no longer says is one is dropped.
    const lapsed = (await make(rows(), { ostia: ostia({ [token]: { ...ostia()[token], isAgent: (a: string) => a.toLowerCase() === GATE } }) }).view(token))!;
    expect(lapsed.agents.map((a) => a.address)).toEqual([GATE]);
  });

  it("lists the freezes, the recoveries and the forced transfers", async () => {
    const v = (await make(rows()).view(token))!;
    expect(v.frozen).toEqual([{ wallet: A(40), frozen: true, partial: "0" }, { wallet: A(41), frozen: false, partial: "25" }]);
    expect(v.recoveries).toEqual([{ block: 30, txHash: "0x" + "1e".repeat(32), lost: A(50), wallet: A(51), identity: IDENTITY }]);
    expect(v.forcedTransfers).toEqual([{ block: 40, txHash: "0x" + "28".repeat(32), by: AGENT, from: A(40), to: A(61), amount: "500" }]);
  });

  it("reads the logs and calls only up to the newest final block, and only of this token, its registry and its transactions", async () => {
    const seen: { sql: string; values: unknown[] }[] = [];
    await make({ ...rows(), seen }).view(token);
    const reads = seen.filter((s) => /from logs l|from transactions t/.test(s.sql));
    expect(reads.length).toBeGreaterThanOrEqual(3);
    for (const r of reads) expect(r.values).toContain(100);
    for (const r of seen) expect(r.sql).not.toMatch(/\b(insert|update|delete)\b/i);
  });

  it("names a read the contract does not answer as null, and says no KYC provider where the setting names none", async () => {
    const bare = { ...ostia(), [token]: { decimals: () => 6, identityRegistry: () => REGISTRY } };
    const v = (await make({}, { ostia: bare, assets: [{ ...asset, kycProvider: null }] }).view(token))!;
    expect(v).toMatchObject({ name: null, owner: null, paused: null, kycProvider: null, compliance: { address: null, modules: [] } });
    expect(v.agents).toEqual([]);
  });

  it("is nothing for a token the setting does not list, and before any block is indexed", async () => {
    expect(await make().view(A(99))).toBeUndefined();
    expect(await make({ head: null }).view(token)).toBeUndefined();
  });

  it("is case-blind about the address it is asked for", async () => {
    expect(await make().view(token.toUpperCase().replace("0X", "0x"))).toBeDefined();
  });
});

describe("the backing card", () => {
  it("is ok when the Canton lock, the gate, the token on each chain and what is on the way agree, and reads the other chain at its own address", async () => {
    const urls: string[] = [];
    const b = (await make({}, { urls }).backing(token))!;
    expect(urls).toEqual(["https://rpc.sepolia.example"]);
    expect(b.status).toBe("ok");
    expect(b.checks.every((c) => c.ok === true)).toBe(true);
    expect(b.canton).toEqual({ custody: "10000000", custodyDecimals: 10, openReceipts: "0", openPayouts: "0", fundedClaims: "0", net: "10000000", supply: "10000000", supplyBlock: 99, readAt: "2026-11-29T10:00:00.000Z" });
    expect(b.wrapped).toEqual({ address: WRAPPED, decimals: 10, totalSupply: "10000000", inGate: "10000000" });
    expect(b.chains.map((c) => [c.name, c.supply, c.net])).toEqual([["Ostia", "700", "700"], ["Sepolia", "250", "250"]]);
    expect(b.chains[0]!.cap).toEqual({ module: MODULE, feed: FEED, channels: [GATE], answer: "700" });
    expect(b.flights).toEqual([{ chain: "Sepolia", out: "50", back: "0" }]);
    expect(b.through).toBe(100);
  });

  it("nets the receipts, payouts and funded claims in transit", async () => {
    const canton = { custody: "10000060", open_receipts: "30", open_payouts: "20", supply: "10000000", supply_block: "99", read_at: "2026-11-29T10:00:00Z" };
    const b = (await make({ canton, funded: "10" }).backing(token))!;
    expect(b.status).toBe("ok");
    expect(b.canton).toMatchObject({ openReceipts: "30", openPayouts: "20", fundedClaims: "10", net: "10000000" });
    expect((await make({ canton, funded: "0" }).backing(token))!.status).toBe("red");
  });

  it("is red when the issuer unbinds the cap", async () => {
    const unbound = ostia({ [MODULE]: { feeds: () => "0x" + "00".repeat(20) } });
    const b = (await make({}, { ostia: unbound }).backing(token))!;
    expect(b.status).toBe("red");
    expect(b.checks.filter((c) => c.ok === false).map((c) => c.id)).toEqual(["cap:Ostia"]);
  });

  it("is unknown, and names the chain, when another chain cannot be read", async () => {
    const make2 = createRwaRest({
      rwa: { on: true, assets: [asset] }, chainName: "Ostia", query: query({}), ostia: () => fakeChain(ostia()),
      remote: () => async () => { throw new RethError("cannot reach the chain", false); },
    });
    const b = (await make2.backing(token))!;
    expect(b.status).toBe("unknown");
    expect(b.chains[1]).toMatchObject({ name: "Sepolia", supply: null, error: "cannot be read right now" });
  });

  it("is unknown with no Canton read yet", async () => {
    const b = (await make({ canton: null }).backing(token))!;
    expect(b.canton).toBeNull();
    expect(b.status).toBe("unknown");
  });

  it("is nothing for a token the setting does not list", async () => {
    expect(await make().backing(A(99))).toBeUndefined();
  });

  it("reads the Canton lock of the wrapped token the gate names, never another", async () => {
    const seen: { sql: string; values: unknown[] }[] = [];
    await make({ seen }).backing(token);
    const canton = seen.filter((s) => /from gateway_tokens|from canton_funded_claims/.test(s.sql));
    expect(canton).toHaveLength(2);
    for (const c of canton) expect(c.values).toEqual([buf(WRAPPED)]);
  });
});

describe("the backing card of a token that is also on X Layer testnet over CCIP", () => {
  const SEPOLIA = "https://rpc.sepolia.example", XLAYER = "https://rpc.xlayer.example";
  const both: RwaAsset = {
    ...asset,
    chains: [
      { name: "Sepolia", rpcUrl: SEPOLIA, token: remote_token, gate: R_GATE, gateRoute: 1, remoteRoute: 2, pools: [POOL_S] },
      { name: "X Layer testnet", rpcUrl: XLAYER, token: x_token, gate: null, gateRoute: null, remoteRoute: null, pools: [POOL_X] },
    ],
  };
  /** 100 went from Sepolia to X Layer testnet: Sepolia holds 150 (its gate's net is still 250, its pool's -100) and X Layer testnet 100. */
  const remotes = (sent: bigint, arrived: bigint): Record<string, Record<string, Fns>> => ({
    [SEPOLIA]: sepolia({
      [remote_token]: { decimals: () => 6, totalSupply: () => 250n - sent, compliance: () => R_COMPLIANCE },
      [POOL_S]: { netInflow: () => -sent },
      [R_FEED]: { channels: () => [R_GATE, POOL_S], latestRoundData: () => [1n, 250n - sent, 1n, 1n, 1n] },
    }),
    [XLAYER]: {
      [x_token]: { decimals: () => 6, totalSupply: () => arrived, compliance: () => X_COMPLIANCE },
      [POOL_X]: { netInflow: () => arrived },
      [X_COMPLIANCE]: { getModules: () => [X_MODULE] },
      [X_MODULE]: { feeds: (c: string) => (c.toLowerCase() === X_COMPLIANCE ? X_FEED : "0x" + "00".repeat(20)) },
      [X_FEED]: { channels: () => [POOL_X], latestRoundData: () => [1n, arrived, 1n, 1n, 1n] },
    },
  });

  it("is ok after a send, reads each chain at its own address, and does not ask a chain with no gate for gate counts", async () => {
    const urls: string[] = [];
    const b = (await make({}, { assets: [both], remotes: remotes(100n, 100n), urls }).backing(token))!;
    expect(new Set(urls)).toEqual(new Set([SEPOLIA, XLAYER]));
    expect(b.checks.filter((c) => c.ok !== true).map((c) => c.id)).toEqual([]);
    expect(b.status).toBe("ok");
    expect(b.chains.map((c) => [c.name, c.supply, c.net])).toEqual([["Ostia", "700", "700"], ["Sepolia", "150", "150"], ["X Layer testnet", "100", "100"]]);
    expect(b.flights).toEqual([{ chain: "Sepolia", out: "50", back: "0" }]);
    expect(b.ccip).toEqual({ inFlight: "0" });
  });

  it("counts what is on the way over CCIP, and is ok while it is", async () => {
    const b = (await make({}, { assets: [both], remotes: remotes(100n, 0n) }).backing(token))!;
    expect(b.status).toBe("ok");
    expect(b.ccip).toEqual({ inFlight: "100" });
  });

  it("is red when the pools minted more than they burnt", async () => {
    const b = (await make({}, { assets: [both], remotes: remotes(0n, 100n) }).backing(token))!;
    expect(b.status).toBe("red");
    expect(b.checks.find((c) => c.id === "ccip")!.ok).toBe(false);
  });

  it("has no CCIP to say where no chain lists a pool", async () => {
    expect((await make().backing(token))!.ccip).toBeNull();
  });
});

describe("the funded claims the card nets", () => {
  it("are the ones not yet redeemed: a claim that a deposit of its id, recipient, amount and token redeemed is left out", async () => {
    const seen: { sql: string; values: unknown[] }[] = [];
    await make({ seen }).backing(token);
    const sql = seen.find((s) => /from canton_funded_claims/.test(s.sql))!.sql.replace(/\s+/g, " ");
    expect(sql).toMatch(/not exists \(select 1 from gateway_legs d where d\.kind = 1 and \(d\.leg_id, d\.account, d\.amount, d\.token\) = \(f\.claim_id, f\.recipient, f\.amount, g\.evm_token\)\)/);
  });
});
