import { createHash } from "node:crypto";
import type { AddressInfo } from "node:net";
import { afterEach, describe, expect, it, vi } from "vitest";
import { loadConfig, ConfigError } from "./config.ts";
import { createHttpServer } from "./http.ts";
import { checkSource, createProofRoute, MAX_PROOF_BYTES } from "./proof-route.ts";
import { createLimiter } from "./limits.ts";

const SOURCE = "https://archive.example.org/leaf/{sha2}/{sha}";
const sha256 = (b: Buffer) => createHash("sha256").update(b).digest("hex");
const PROOF = Buffer.from(Array.from({ length: 4000 }, (_, i) => (i * 7) % 251));
const SHA = sha256(PROOF);
const CONFIRMER = "203.0.113.9", VISITOR = "198.51.100.4";

/** A fake of the archive: the objects it holds by their address, and every address asked for. */
function archive(objects: Record<string, Buffer | { status: number }> = { [`https://archive.example.org/leaf/${SHA.slice(0, 2)}/${SHA}`]: PROOF }) {
  const asked: { url: string; init?: RequestInit }[] = [];
  const fetcher = (async (url: string, init?: RequestInit) => {
    asked.push({ url, init });
    const o = objects[url];
    if (o === undefined) return new Response("no", { status: 404 });
    if (!Buffer.isBuffer(o)) return new Response("x", { status: o.status });
    return new Response(new Uint8Array(o), { status: 200 });
  }) as unknown as typeof fetch;
  return { asked, fetcher };
}
const route = (a = archive(), over: Partial<Parameters<typeof createProofRoute>[0]> = {}) => createProofRoute({ source: SOURCE, fetcher: a.fetcher, allow: [CONFIRMER], ...over });

afterEach(() => vi.restoreAllMocks());

describe("the proof route", () => {
  it("answers the proof's bytes, immutable, after checking them against the hash it was asked for", async () => {
    const a = archive();
    const got = await route(a)("GET", SHA, VISITOR);
    expect(got.status).toBe(200);
    expect(Buffer.compare(got.body as Buffer, PROOF)).toBe(0);
    expect(got.headers).toMatchObject({
      "content-type": "application/octet-stream", "cache-control": "public, max-age=31536000, immutable", etag: `"${SHA}"`, "content-length": String(PROOF.length),
      "x-content-type-options": "nosniff", "access-control-allow-origin": "*",
    });
    // The address in the archive is the template with the hash, and the fetch follows no redirect.
    expect(a.asked).toHaveLength(1);
    expect(a.asked[0]!.url).toBe(`https://archive.example.org/leaf/${SHA.slice(0, 2)}/${SHA}`);
    expect(a.asked[0]!.init?.redirect).toBe("error");
  });

  it("answers a HEAD with the headers and no body", async () => {
    const got = await route()("HEAD", SHA, VISITOR);
    expect(got.status).toBe(200);
    expect(got.body).toBe("");
    expect(got.headers["content-length"]).toBe(String(PROOF.length));
  });

  it("reads each proof from the archive once while it is one of the last few", async () => {
    const a = archive();
    const r = route(a);
    await r("GET", SHA, VISITOR);
    await r("GET", SHA, VISITOR);
    expect(a.asked).toHaveLength(1);
  });

  it("never sends bytes that are not the proof the hash names: another object under the hash is a 502, and is logged without its bytes", async () => {
    const other = Buffer.from(PROOF);
    other[10] = (other[10] ?? 0) ^ 1;
    const a = archive({ [`https://archive.example.org/leaf/${SHA.slice(0, 2)}/${SHA}`]: other });
    const log = vi.spyOn(console, "error").mockImplementation(() => undefined);
    const got = await route(a)("GET", SHA, VISITOR);
    expect(got.status).toBe(502);
    expect(got.headers["cache-control"]).toBe("no-store");
    expect(String(got.body)).not.toMatch(/archive\.example/);
    expect(log.mock.calls[0]![0]).toMatch(`proof ${SHA}: the archive's object is not the proof its hash names`);
    // A wrong object is not kept: the next ask goes to the archive again.
    await route(a)("GET", SHA, VISITOR);
    expect(a.asked).toHaveLength(2);
  });

  it("is a 404 for a hash the archive does not hold, and a 502 for an archive that fails, whatever it says", async () => {
    const log = vi.spyOn(console, "error").mockImplementation(() => undefined);
    const missing = "ab".repeat(32);
    expect((await route()("GET", missing, VISITOR)).status).toBe(404);
    const a = archive({ [`https://archive.example.org/leaf/ab/${missing}`]: { status: 500 } });
    const got = await route(a)("GET", missing, VISITOR);
    expect(got.status).toBe(502);
    expect(String(got.body)).not.toMatch(/500/);
    expect(log).toHaveBeenCalledTimes(1);
    const refused = archive({ [`https://archive.example.org/leaf/ab/${missing}`]: { status: 403 } });
    expect((await route(refused)("GET", missing, VISITOR)).status).toBe(404);
  });

  it("refuses an object longer than a proof may be, without holding it, and an archive that cannot be reached", async () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    const big = Buffer.alloc(MAX_PROOF_BYTES + 1, 7);
    const sha = sha256(big);
    const a = archive({ [`https://archive.example.org/leaf/${sha.slice(0, 2)}/${sha}`]: big });
    expect((await route(a)("GET", sha, VISITOR)).status).toBe(502);
    const down = (async () => { throw new TypeError("offline"); }) as unknown as typeof fetch;
    expect((await createProofRoute({ source: SOURCE, fetcher: down })("GET", SHA, VISITOR)).status).toBe(502);
    // Exactly the cap is a proof that may be.
    const cap = Buffer.alloc(MAX_PROOF_BYTES, 9);
    const capSha = sha256(cap);
    expect((await route(archive({ [`https://archive.example.org/leaf/${capSha.slice(0, 2)}/${capSha}`]: cap }))("GET", capSha, VISITOR)).status).toBe(200);
  });

  it("takes only 64 lowercase hex digits into the archive's address, and only GET and HEAD", async () => {
    const a = archive();
    const r = route(a);
    for (const bad of ["", "AB".repeat(32), "ab".repeat(31), "ab".repeat(33), "../".repeat(10), `${SHA.slice(0, 63)}g`, `${SHA}/x`, "%2e%2e", "ab".repeat(32) + "\n"]) {
      expect((await r("GET", bad, VISITOR)).status, JSON.stringify(bad)).toBe(400);
    }
    expect((await r("POST", SHA, VISITOR)).status).toBe(405);
    expect((await r("PUT", SHA, VISITOR)).headers.allow).toBe("GET, HEAD");
    expect(a.asked).toHaveLength(0);
  });

  describe("the rate", () => {
    const limited = (now: { t: number }) => createLimiter([{ capacity: 3, perSecond: 1 }], () => now.t);

    it("is its own, per client: a client over it is refused with a wait, and another client is not", async () => {
      const now = { t: 0 };
      const r = route(archive(), { limit: limited(now) });
      for (let i = 0; i < 3; i++) expect((await r("GET", SHA, VISITOR)).status).toBe(200);
      const refused = await r("GET", SHA, VISITOR);
      expect(refused.status).toBe(429);
      expect(refused.headers["retry-after"]).toBe("1");
      expect(refused.headers["cache-control"]).toBe("no-store");
      expect((await r("GET", SHA, "198.51.100.5")).status).toBe(200);
      now.t += 1000;
      expect((await r("GET", SHA, VISITOR)).status).toBe(200);
    });

    it("never refuses an allowlisted address, and counts nothing against it", async () => {
      const now = { t: 0 };
      const r = route(archive(), { limit: limited(now) });
      for (let i = 0; i < 50; i++) expect((await r("GET", SHA, CONFIRMER)).status).toBe(200);
      // An IPv6 address in the list stands for its /64, as in every other limit.
      const v6 = route(archive(), { limit: limited(now), allow: ["2001:db8:1:2::7"] });
      for (let i = 0; i < 10; i++) expect((await v6("GET", SHA, "2001:db8:1:2:aaaa::1")).status).toBe(200);
      expect((await v6("GET", SHA, "2001:db8:1:3::1")).status).toBe(200);
      for (let i = 0; i < 2; i++) await v6("GET", SHA, "2001:db8:1:3::1");
      expect((await v6("GET", SHA, "2001:db8:1:3::1")).status).toBe(429);
    });

    it("is not spent by a request that is refused for its hash or its method", async () => {
      const now = { t: 0 };
      const r = route(archive(), { limit: limited(now) });
      for (let i = 0; i < 10; i++) await r("GET", "nope", VISITOR);
      for (let i = 0; i < 10; i++) await r("POST", SHA, VISITOR);
      for (let i = 0; i < 3; i++) expect((await r("GET", SHA, VISITOR)).status).toBe(200);
    });

    it("has a rate that is not the pages' REST rate", async () => {
      const { RULES } = await import("./limits.ts");
      expect(RULES.proof).toEqual([{ capacity: 20, perSecond: 1 }]);
      expect(RULES.proof).not.toEqual(RULES.rest);
    });
  });
});

describe("the proof source", () => {
  it("is an https address that names the hash, with no user name, fragment or hash in the host", () => {
    expect(checkSource(SOURCE)).toBeNull();
    expect(checkSource("https://archive.example.org/{sha}")).toBeNull();
    expect(checkSource("https://archive.example.org:8443/proofs/{sha2}/{sha}.bin")).toBeNull();
    expect(checkSource("http://archive.example.org/{sha}")).toMatch(/https/);
    expect(checkSource("https://archive.example.org/leaf")).toMatch(/\{sha\}/);
    // Made at run time: a literal address with a password in it is what the repository's checks refuse to hold.
    const withUser = ["https://", "someone", ":", "x".repeat(3), "@archive.example.org/{sha}"].join("");
    expect(checkSource(withUser)).toMatch(/user name/);
    expect(checkSource("https://archive.example.org/{sha}#x")).toMatch(/fragment/);
    expect(checkSource("https://{sha}.example.org/x")).toMatch(/host name/);
    // The scheme in capitals is https to the address parser, so the host check reads it the same: the hash stays out of the host.
    expect(checkSource("HTTPS://{sha}.example.org/x")).toMatch(/host name/);
    expect(checkSource("Https://{sha2}.example.org/{sha}")).toMatch(/host name/);
    expect(checkSource("HTTPS://archive.example.org/{sha}")).toBeNull();
    expect(checkSource("archive.example.org/{sha}")).toMatch(/not an address/);
    expect(() => createProofRoute({ source: "http://x/{sha}" })).toThrow(/https/);
  });

  const env = { READER_PARTY: "reader::1220ab", PINS_FILE: "p.txt" };
  const pins = `programVK=0x${"a1".repeat(32)}\nrootC=0x${"b2".repeat(32)}\n`;
  const load = (extra: Record<string, string>) => loadConfig({ ...env, ...extra }, () => pins);

  it("is off by default, and set by PROOF_SOURCE with the confirmers' addresses in PROOF_ALLOW", () => {
    expect(load({}).proof).toBeNull();
    expect(load({ PROOF_SOURCE: SOURCE }).proof).toEqual({ source: SOURCE, allow: [] });
    expect(load({ PROOF_SOURCE: SOURCE, PROOF_ALLOW: " 203.0.113.9 , 2001:db8::7 " }).proof).toEqual({ source: SOURCE, allow: ["203.0.113.9", "2001:db8::7"] });
  });

  it("stops the server at start for a source that is not https or an allowlist that is not addresses, or one with no source", () => {
    expect(() => load({ PROOF_SOURCE: "http://archive.example.org/{sha}" })).toThrow(ConfigError);
    expect(() => load({ PROOF_SOURCE: "http://archive.example.org/{sha}" })).toThrow(/PROOF_SOURCE must be an https address/);
    expect(() => load({ PROOF_SOURCE: SOURCE, PROOF_ALLOW: "203.0.113.9,confirmer.example.org" })).toThrow(/PROOF_ALLOW must be IP addresses/);
    expect(() => load({ PROOF_ALLOW: "203.0.113.9" })).toThrow(/PROOF_ALLOW needs PROOF_SOURCE/);
  });
});

describe("the proof route in the http server", () => {
  let server: ReturnType<typeof createHttpServer> | undefined;
  afterEach(async () => { if (server) await new Promise((ok) => server!.close(ok)); server = undefined; });
  const start = async (proofs?: ReturnType<typeof createProofRoute>, ipHeader: string | null = null) => {
    const api = async () => ({ status: 429, body: { error: "the REST rate" } }); // the pages' routes are refused: the proof route must not go through them
    server = createHttpServer(api, "/nonexistent", undefined, ipHeader, undefined, undefined, null, proofs);
    await new Promise<void>((ok) => server!.listen(0, "127.0.0.1", ok));
    return (path: string, init?: RequestInit) => fetch(`http://127.0.0.1:${(server!.address() as AddressInfo).port}${path}`, init);
  };

  it("serves the bytes raw with the immutable headers, answers If-None-Match with a 304, and does not go through the api", async () => {
    const get = await start(route());
    const res = await get(`/api/proof/${SHA}`);
    expect(res.status).toBe(200);
    expect(res.headers.get("cache-control")).toBe("public, max-age=31536000, immutable");
    expect(res.headers.get("content-type")).toBe("application/octet-stream");
    expect(Buffer.compare(Buffer.from(await res.arrayBuffer()), PROOF)).toBe(0);
    const again = await get(`/api/proof/${SHA}`, { headers: { "if-none-match": `"${SHA}"` } });
    expect(again.status).toBe(304);
    expect(again.headers.get("etag")).toBe(`"${SHA}"`);
    expect((await get(`/api/proof/${SHA}`, { method: "HEAD" })).status).toBe(200);
    expect((await get(`/api/proof/${"cd".repeat(32)}`)).status).toBe(404);
    expect((await get("/api/proof/nothing")).status).toBe(400);
    expect((await get("/api/proof/")).status).toBe(429); // not this route: the api's answer
    expect((await get(`/api/proof/${SHA}/more`)).status).toBe(429);
  });

  it("is off, a plain 404, when no source is set", async () => {
    const get = await start();
    const res = await get(`/api/proof/${SHA}`);
    expect(res.status).toBe(404);
    expect(res.headers.get("cache-control")).toBe("no-store");
  });

  it("limits a client by the address in the trusted header, and lets an allowlisted address through", async () => {
    const now = { t: 0 };
    const get = await start(route(archive(), { limit: createLimiter([{ capacity: 2, perSecond: 0.001 }], () => now.t) }), "x-real-ip");
    const as = (ip: string) => ({ headers: { "x-real-ip": ip } });
    expect((await get(`/api/proof/${SHA}`, as(VISITOR))).status).toBe(200);
    expect((await get(`/api/proof/${SHA}`, as(VISITOR))).status).toBe(200);
    const refused = await get(`/api/proof/${SHA}`, as(VISITOR));
    expect(refused.status).toBe(429);
    expect(Number(refused.headers.get("retry-after"))).toBeGreaterThan(0);
    for (let i = 0; i < 5; i++) expect((await get(`/api/proof/${SHA}`, as(CONFIRMER))).status).toBe(200);
  });
});
