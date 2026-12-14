import { describe, expect, it } from "vitest";
import { quantumFor } from "../quantum.ts";
import { SLH, T, V1 } from "../../test/ml-dsa.ts";
import { CACHE_CONTROL } from "./cache.ts";
import { REST_FIELDS as F } from "./fields.ts";
import { precompileRoutes } from "./precompile-routes.ts";

const headAt = (timestamp: number) => ({ block: async (id: string) => (id === "latest" ? { timestamp } : null) }) as never;
const unreadable = { block: async () => { throw new Error("down"); } } as never;
const get = async (mlDsa: typeof V1 | null, reth: never, quantum = quantumFor(770101), slhDsa: typeof SLH | null = null) => precompileRoutes({ quantum, mlDsa, slhDsa, reth })(["api", "precompiles"], new URLSearchParams())!();
const keys = (o: object) => Object.keys(o).sort();
const rows = (a: { body: unknown }) => (a.body as { items: { address: string; gas: string; statusNote: string | null }[] }).items;

describe("GET /api/precompiles", () => {
  it("is the one route", () => {
    expect(precompileRoutes({ quantum: null, mlDsa: null, slhDsa: null, reth: headAt(T) }).paths).toEqual(["/api/precompiles"]);
  });

  it("lists the stock set and the ML-DSA rows in force at the head, in exactly the fields of its allowlists, cached for a few seconds", async () => {
    const a = await get(V1, headAt(T));
    expect(a.status).toBe(200);
    expect(a.headers?.["cache-control"]).toBe(CACHE_CONTROL.composite);
    const body = a.body as { items: Record<string, unknown>[] };
    expect(keys(body)).toEqual([...F.precompiles].sort());
    expect(body.items).toHaveLength(21);
    for (const p of body.items) expect(keys(p)).toEqual([...F.precompile].sort());
    expect(body.items.map((p) => p.address).slice(-4)).toEqual(["0x0000000000000000000000000000000000000012", "0x0000000000000000000000000000000000000013", "0x0000000000000000000000000000000000000014", "0x0000000000000000000000000000000000000100"]);
    expect(body.items[0]).toMatchObject({ name: "ecrecover", quantumSafe: false, status: "live", docsUrl: "https://docs.rome.builders/canton-zk-evm/quantum-safety" });
  });

  it("gives the release's prices and 0x14 at the head's time T, and the 12-07 prices with no 0x14 one second before", async () => {
    const at = rows(await get(V1, headAt(T)));
    expect(at.filter((p) => /1[234]$/.test(p.address) && p.address.length === 42 && p.address.slice(2, 40) === "0".repeat(38)).map((p) => [p.address.slice(-2), p.gas])).toEqual([
      ["12", "24,057 + 6 per 32-byte word of the message"], ["13", "37,380 + 6 per 32-byte word of the message"], ["14", "56,743 + 6 per 32-byte word of the message"],
    ]);
    const before = rows(await get(V1, headAt(T - 1)));
    expect(before).toHaveLength(20);
    expect(before.find((p) => p.address.endsWith("0013"))).toMatchObject({ gas: "65,720 + 42 per 32-byte word of the message", statusNote: expect.stringContaining("From 2026-12-12T09:00:00Z: 37,380 + 6 per 32-byte word of the message.") });
    expect(before.some((p) => p.address.endsWith("0014"))).toBe(false);
  });

  it("has no ML-DSA on a chain without settings, and asks the node nothing", async () => {
    const body = rows(await get(null, unreadable, null));
    expect(body).toHaveLength(18);
    expect(body.some((p) => p.address.endsWith("0012"))).toBe(false);
  });

  it("lists 0x15 to 0x17 from ostiaSlhDsa.time, with its gas, and none before it or where the chain has no ostiaSlhDsa", async () => {
    const slh = (rs: { address: string }[]) => rs.filter((p) => /^0x0{38}1[567]$/.test(p.address));
    expect(slh(rows(await get(V1, headAt(SLH.time - 1), quantumFor(770101), SLH)))).toEqual([]);
    expect(slh(rows(await get(V1, headAt(T), quantumFor(770101), null)))).toEqual([]);
    const at = rows(await get(V1, headAt(SLH.time), quantumFor(770101), SLH));
    expect(at.map((p) => p.address.slice(-2))).toEqual([...Array.from({ length: 0x11 }, (_, i) => (i + 1).toString(16).padStart(2, "0")), "15", "16", "17", "00"]);
    expect(slh(at).map((p: any) => [p.address.slice(-2), p.name, p.gas, p.statusNote])).toEqual([ // eslint-disable-line @typescript-eslint/no-explicit-any
      ["15", "SLH-DSA-SHA2-128s", "1,000 + 6 per 32-byte word of the message", "Live since 1970-01-01T00:01:40Z. This price since 1970-01-01T00:01:40Z."],
      ["16", "SLH-DSA-SHA2-192s", "2,000 + 6 per 32-byte word of the message", "Live since 1970-01-01T00:01:40Z. This price since 1970-01-01T00:01:40Z."],
      ["17", "SLH-DSA-SHA2-256s", "3,000 + 6 per 32-byte word of the message", "Live since 1970-01-01T00:01:40Z. This price since 1970-01-01T00:01:40Z."],
    ]);
    expect(rows(await get(V1, headAt(T), quantumFor(770101), SLH))).toHaveLength(24);
    // a chain with ostiaSlhDsa only: no ML-DSA row, the node is read for the head's time all the same
    expect(rows(await get(null, headAt(T), null, SLH))).toHaveLength(21);
    expect((await get(null, unreadable, null, SLH)).status).toBe(502);
  });

  it("says the node cannot be read when the head's time cannot be", async () => {
    const a = await get(V1, unreadable);
    expect(a.status).toBe(502);
    expect(a.body).toEqual({ error: "the node cannot be read right now" });
  });
});
