import { describe, expect, it } from "vitest";
import { quantumFor } from "../quantum.ts";
import { CACHE_CONTROL } from "./cache.ts";
import { REST_FIELDS as F } from "./fields.ts";
import { precompileRoutes } from "./precompile-routes.ts";

const get = async (quantum: ReturnType<typeof quantumFor>) => precompileRoutes({ quantum })(["api", "precompiles"], new URLSearchParams())!();
const keys = (o: object) => Object.keys(o).sort();

describe("GET /api/precompiles", () => {
  it("is the one route", () => {
    expect(precompileRoutes({ quantum: null }).paths).toEqual(["/api/precompiles"]);
  });

  it("lists the stock set and ML-DSA where the chain has the deployment, in exactly the fields of its allowlists, cached for a few seconds", async () => {
    const a = await get(quantumFor(770101));
    expect(a.status).toBe(200);
    expect(a.headers?.["cache-control"]).toBe(CACHE_CONTROL.composite);
    const body = a.body as { items: Record<string, unknown>[] };
    expect(keys(body)).toEqual([...F.precompiles].sort());
    expect(body.items).toHaveLength(20);
    for (const p of body.items) expect(keys(p)).toEqual([...F.precompile].sort());
    expect(body.items.map((p) => p.address).slice(-3)).toEqual(["0x0000000000000000000000000000000000000012", "0x0000000000000000000000000000000000000013", "0x0000000000000000000000000000000000000100"]);
    expect(body.items[0]).toMatchObject({ name: "ecrecover", quantumSafe: false, status: "live", docsUrl: "https://docs.rome.builders/canton-zk-evm/quantum-safety" });
  });

  it("has no ML-DSA on a chain without the deployment", async () => {
    const body = (await get(null)).body as { items: { address: string }[] };
    expect(body.items).toHaveLength(18);
    expect(body.items.some((p) => /1[23]$/.test(p.address) && p.address.length === 42 && p.address.endsWith("0012"))).toBe(false);
  });
});
