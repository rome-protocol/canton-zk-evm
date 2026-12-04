import { describe, expect, it } from "vitest";
import { CACHE_CONTROL } from "./cache.ts";
import { REST_FIELDS as F } from "./fields.ts";
import type { RwaBacking, RwaRest, RwaView } from "./rwa-rest.ts";
import { rwaRoutes } from "./rwa-routes.ts";

const token = "0x" + "01".repeat(20);
const view: RwaView = {
  token: token, through: 5, kycProvider: { name: "Acme KYC", url: null }, name: "Acme", symbol: "ACME", decimals: 6, totalSupply: "1", owner: null, paused: false, version: "4.1.3", onchainId: null,
  identityRegistry: { address: "0x" + "02".repeat(20), owner: null, storage: null, topicsRegistry: null, issuersRegistry: null, registered: 1, agents: [{ address: "0x" + "03".repeat(20), label: null }], changes: [{ block: 1, txHash: null, wallet: "0x" + "04".repeat(20), identity: "0x" + "05".repeat(20), kind: "registered" }] },
  claimTopics: ["1"], trustedIssuers: [{ address: "0x" + "06".repeat(20), topics: ["1"] }], compliance: { address: null, modules: [] }, agents: [], frozen: [{ wallet: "0x" + "07".repeat(20), frozen: true, partial: "0" }],
  forcedTransfers: [{ block: 1, txHash: null, by: "0x" + "08".repeat(20), from: "0x" + "09".repeat(20), to: "0x" + "0a".repeat(20), amount: "1" }], recoveries: [{ block: 1, txHash: null, lost: "0x" + "0b".repeat(20), wallet: "0x" + "0c".repeat(20), identity: "0x" + "0d".repeat(20) }],
};
const card: RwaBacking = {
  token: token, through: 5, status: "ok", canton: { custody: "1", custodyDecimals: 10, openReceipts: "0", openPayouts: "0", fundedClaims: "0", net: "1", supply: "1", supplyBlock: 4, readAt: "2026-11-29T10:00:00.000Z" },
  wrapped: { address: "0x" + "0e".repeat(20), decimals: 10, totalSupply: "1", inGate: "1" }, chains: [{ name: "Ostia", ostia: true, decimals: 6, supply: "1", net: "1", cap: { module: null, feed: null, channels: null, answer: null }, error: null }],
  flights: [{ chain: "Sepolia", out: "0", back: "0" }], ccip: { inFlight: "0" }, checks: [{ id: "canton", ok: true, text: "x" }],
};
const rest = { view: async (t: string) => (t === token ? view : undefined), backing: async (t: string) => (t === token ? card : undefined) } as unknown as RwaRest;
const routes = rwaRoutes({ rwa: rest });
const get = async (path: string) => { const [p, q] = path.split("?"); return (await routes(p!.split("/").slice(1), new URLSearchParams(q))!()); };
const keys = (o: object) => Object.keys(o).sort();

describe("the ERC-3643 routes", () => {
  it("serve the view and the backing card of one token", () => {
    expect(routes.paths).toEqual(["/api/rwa/{token}", "/api/rwa/{token}/backing"]);
  });
  it("answer the view in exactly the fields of its allowlists, cached for a few seconds", async () => {
    const a = await get(`/api/rwa/${token}`);
    expect(a.status).toBe(200);
    expect(a.headers?.["cache-control"]).toBe(CACHE_CONTROL.composite);
    const b = a.body as Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
    expect(keys(b)).toEqual([...F.rwaView].sort());
    expect(keys(b.kycProvider)).toEqual([...F.rwaProvider].sort());
    expect(keys(b.identityRegistry)).toEqual([...F.rwaRegistry].sort());
    expect(keys(b.identityRegistry.agents[0])).toEqual([...F.rwaAgent].sort());
    expect(keys(b.identityRegistry.changes[0])).toEqual([...F.rwaChange].sort());
    expect(keys(b.trustedIssuers[0])).toEqual([...F.rwaIssuer].sort());
    expect(keys(b.compliance)).toEqual([...F.rwaCompliance].sort());
    expect(keys(b.frozen[0])).toEqual([...F.rwaFreeze].sort());
    expect(keys(b.forcedTransfers[0])).toEqual([...F.rwaForced].sort());
    expect(keys(b.recoveries[0])).toEqual([...F.rwaRecovery].sort());
  });
  it("answer the card in exactly the fields of its allowlists", async () => {
    const a = await get(`/api/rwa/${token}/backing`);
    expect(a.status).toBe(200);
    expect(a.headers?.["cache-control"]).toBe(CACHE_CONTROL.composite);
    const b = a.body as Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
    expect(keys(b)).toEqual([...F.rwaBacking].sort());
    expect(keys(b.canton)).toEqual([...F.rwaCanton].sort());
    expect(keys(b.wrapped)).toEqual([...F.rwaWrapped].sort());
    expect(keys(b.chains[0])).toEqual([...F.rwaChain].sort());
    expect(keys(b.chains[0].cap)).toEqual([...F.rwaCap].sort());
    expect(keys(b.flights[0])).toEqual([...F.rwaFlight].sort());
    expect(keys(b.ccip)).toEqual([...F.rwaCcip].sort());
    expect(keys(b.checks[0])).toEqual([...F.rwaCheck].sort());
  });
  it("answer 404 for a token the setting does not list, and 400 for text that is not an address", async () => {
    for (const p of ["", "/backing"]) {
      const none = await get(`/api/rwa/0x${"ff".repeat(20)}${p}`);
      expect(none.status).toBe(404);
      expect(none.body).toEqual({ error: "No ERC-3643 asset is listed at that address." });
    }
    await expect(get("/api/rwa/nope")).rejects.toThrow(/An address is 0x and 40 hex digits/);
  });
});
