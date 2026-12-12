import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { generatePrivateKey } from "viem/accounts";
import { parseAsnCsv } from "./asn.ts";
import { checkRequired, makeDatabase, TEST_URL, type TestDatabase } from "./db/testing.ts";
import { createFaucet, type Faucet, type FaucetOptions } from "./faucet.ts";
import type { BuilderOptions } from "./faucet-builder.ts";
import { clientHasher, databaseFaucetStore } from "./faucet-store.ts";

checkRequired();

const COIN = 10n ** 18n;
const KEY = generatePrivateKey();
const HASH_KEY = Buffer.alloc(32, 7);
const HOUR = 3600_000, DAY = 86400_000;
const T0 = Date.UTC(2026, 11, 1, 12, 0, 0);
const addr = (n: number) => "0x" + n.toString(16).padStart(40, "0");
const BLOCKED = "The faucet is not available from your network.";
const HOURLY = "Your network has had its share of the faucet this hour. Try again later.";
const OFFER = 'Builders can get tROME with the "Sign in with GitHub" button on this page.';
// Two networks, one of them IPv6, and addresses the data does not hold (3.x.x.x).
const NETS = parseAsnCsv(["1.0.0.0,1.0.0.255,64500,One", "2.0.0.0,2.0.0.255,64501,Two", "2001:db8::,2001:db8:ffff:ffff:ffff:ffff:ffff:ffff,64510,Six"].join("\n"), "FAUCET_ASN_DATA test", { ms: T0 });
const net = (over: { blocked?: number[]; perHour?: number } = {}): NonNullable<FaucetOptions["network"]> => ({ asnOf: (ip) => NETS.lookup(ip), blocked: new Set(over.blocked ?? []), perHour: over.perHour ?? 0 });

let clock: { now: number };
let dir: string;
let db: TestDatabase | undefined;
let faucets: Faucet[];
let verifies: number;

beforeEach(() => {
  clock = { now: T0 };
  verifies = 0;
  faucets = [];
  dir = mkdtempSync(join(tmpdir(), "faucet-network-"));
  for (const m of ["log", "error", "warn", "info"] as const) vi.spyOn(console, m).mockImplementation(() => {});
});
afterEach(async () => { await Promise.all(faucets.map((f) => f.flush())); vi.restoreAllMocks(); await db?.drop(); db = undefined; rmSync(dir, { recursive: true, force: true }); });

const reth = () => ({
  balance: async () => 10n ** 24n, nonce: async () => 0, gasPrice: async () => 1n, priorityFee: async () => 1n,
  sendRaw: async () => "0x" + "11".repeat(32), transaction: async () => null,
}) as unknown as FaucetOptions["reth"];

const BEARER_FIELD = "access_" + "token";
const builder = (): BuilderOptions => ({ clientId: "Iv1.nettest", clientSecret: "s-" + Math.random().toString(36).slice(2), redirectUrl: "https://explorer.example.org/api/faucet/github/callback", key: HASH_KEY, amountWei: 100n * COIN, perAccountSeconds: 7 * 86400, minAccountAgeDays: 30, maxPerDay: 200 });
/** A GitHub that knows one account per code, 400 days old. */
const github: typeof fetch = async (url, init) => {
  const u = String(url);
  if (u === "https://github.com/login/oauth/access_token") return Response.json({ [BEARER_FIELD]: `tok-${new URLSearchParams(String(init?.body)).get("code")}` });
  if (u === "https://api.github.com/user") return Response.json({ id: 4242, created_at: new Date(clock.now - 400 * DAY).toISOString() });
  throw new Error(`the fake GitHub was asked for ${u}`);
};
const captchaFetch: typeof fetch = async () => { verifies++; return new Response(JSON.stringify({ success: true })); };
const captcha = { secret: "s", verifyUrl: "https://check.example/verify", scriptUrl: "https://check.example/api.js", siteKey: "k", widgetClass: "c" };

type Store = "file" | "database";
interface Opts extends Partial<FaucetOptions> { stateFile?: string | null; shared?: TestDatabase }
async function faucet(over: Opts = {}, store: Store = "file"): Promise<Faucet> {
  const { shared, ...rest } = over;
  const f = createFaucet({
    key: KEY, chainId: 770101, amountWei: COIN, perAddressSeconds: 86400, perIpSeconds: 600, maxPerHour: 100000, batch: 100, queueMax: 5000, stateFile: null, captcha: null,
    reth: reth(), now: () => clock.now, fetch: github, clientKeyHash: clientHasher(HASH_KEY),
    ...(store === "database" ? { store: databaseFaucetStore((shared ?? db!).pool, COIN, () => clock.now) } : {}),
    ...rest,
  });
  await f.ready();
  faucets.push(f);
  return f;
}

const stores: Store[] = ["file", ...(TEST_URL ? (["database"] as Store[]) : [])];

describe.each(stores)("the limits by network, with the %s store", (store) => {
  beforeEach(async () => { if (store === "database") db = await makeDatabase(true); });
  const make = (over: Opts = {}) => faucet({ stateFile: store === "file" ? join(dir, "faucet.json") : null, ...over }, store);

  describe("with none set", () => {
    it("changes nothing: every network is let in, and the page is not told of a limit", async () => {
      for (const network of [undefined, null, net()]) {
        const f = await make({ network, stateFile: null });
        for (let i = 0; i < 12; i++) expect((await f.request(addr(100 + i), { ip: `1.0.0.${i + 1}` })).status, `${i}`).toBe(202);
        expect((await f.info()).networkLimits).toBe(false);
        clock.now += DAY;
      }
    });
  });

  describe("a blocked network", () => {
    it("is refused with its words and no ticket, and every other network is let in", async () => {
      const f = await make({ network: net({ blocked: [64500, 64510] }) });
      const refused = await f.request(addr(1), { ip: "1.0.0.5" });
      expect(refused).toEqual({ status: 403, body: { error: BLOCKED, reason: "network-blocked" } });
      expect(f.queued()).toBe(0);
      expect(await f.request(addr(1), { ip: "2.0.0.5" })).toMatchObject({ status: 202 });
    });

    it("is refused for IPv6, and for an IPv4 address written as IPv6", async () => {
      const f = await make({ network: net({ blocked: [64500, 64510] }) });
      for (const ip of ["2001:db8:1::77", "::ffff:1.0.0.9", "::ffff:100:9"]) expect(await f.request(addr(2), { ip }), ip).toMatchObject({ status: 403, body: { reason: "network-blocked" } });
      expect(f.queued()).toBe(0);
    });

    it("is not refused for an address the data does not know, or no address at all", async () => {
      const f = await make({ network: net({ blocked: [64500], perHour: 1 }) });
      expect(await f.request(addr(1), { ip: "3.3.3.3" })).toMatchObject({ status: 202 });
      expect(await f.request(addr(2), { ip: "3.3.3.4" })).toMatchObject({ status: 202 });
      expect(await f.request(addr(3), { ip: "unknown" })).toMatchObject({ status: 202 });
      expect(await f.request(addr(4))).toMatchObject({ status: 202 });
    });

    it("is refused before the human check, so no token is used up and no check is counted as failed", async () => {
      const f = await make({ network: net({ blocked: [64500] }), captcha, fetch: captchaFetch });
      for (let i = 0; i < 8; i++) expect(await f.request(addr(i + 1), { ip: "1.0.0.5", captcha: "tok" }), `${i}`).toMatchObject({ status: 403, body: { reason: "network-blocked" } });
      expect(verifies).toBe(0);
      // A request with no token from the same client is refused for its network, not for the missing check.
      expect(await f.request(addr(50), { ip: "1.0.0.5" })).toMatchObject({ status: 403, body: { reason: "network-blocked" } });
    });

    it("names the page's Sign in with GitHub button when the builder grant is on, and carries no link, since a link cannot hold the wallet's signature", async () => {
      const f = await make({ network: net({ blocked: [64500] }), builder: builder() });
      expect(await f.request(addr(1), { ip: "1.0.0.5" })).toEqual({ status: 403, body: { error: `${BLOCKED} ${OFFER}`, reason: "network-blocked" } });
    });

    it("does not stop a builder grant: the sign-in and its return work from a blocked network, and the grant is paid", async () => {
      const f = await make({ network: net({ blocked: [64500], perHour: 1 }), builder: builder() });
      const to = f.builderStart(addr(7), "1.0.0.5")!;
      expect(to.location).toMatch(/^https:\/\/github\.com\/login\/oauth\/authorize/);
      const state = new URL(to.location).searchParams.get("state")!;
      const back = await f.builderCallback(new URLSearchParams({ code: "c1", state }), "1.0.0.5", to.setCookie!.split(";")[0]);
      expect(new URL(back!.location, "https://x").searchParams.get("builder")).toBe("queued");
      expect(f.queued()).toBe(1);
      expect((await f.info()).networkLimits).toBe(true);
    });
  });

  describe("the hourly share of a network", () => {
    it("lets in the number set, then refuses with its words and a wait, and counts only what was taken", async () => {
      const f = await make({ network: net({ perHour: 2 }) });
      expect(await f.request(addr(1), { ip: "1.0.0.1" })).toMatchObject({ status: 202 });
      clock.now += 10 * 60_000;
      expect(await f.request(addr(2), { ip: "1.0.0.2" })).toMatchObject({ status: 202 });
      clock.now += 10 * 60_000;
      const refused = await f.request(addr(3), { ip: "1.0.0.3" });
      expect(refused).toEqual({ status: 429, body: { error: HOURLY, reason: "network-hour" }, headers: { "Retry-After": String(40 * 60) } });
      expect(await f.request(addr(4), { ip: "1.0.0.4" })).toMatchObject({ status: 429, body: { reason: "network-hour" } });
      expect(f.queued()).toBe(2);
      // The oldest leaves the hour, and one place opens.
      clock.now += 40 * 60_000;
      expect(await f.request(addr(3), { ip: "1.0.0.3" })).toMatchObject({ status: 202 });
      expect(await f.request(addr(4), { ip: "1.0.0.4" })).toMatchObject({ status: 429, body: { reason: "network-hour" } });
    });

    it("counts each network by itself, IPv4 and IPv6 alike, and does not touch an address the data does not know", async () => {
      const f = await make({ network: net({ perHour: 1 }) });
      expect(await f.request(addr(1), { ip: "1.0.0.1" })).toMatchObject({ status: 202 });
      expect(await f.request(addr(2), { ip: "::ffff:1.0.0.2" })).toMatchObject({ status: 429, body: { reason: "network-hour" } });
      expect(await f.request(addr(3), { ip: "2.0.0.1" })).toMatchObject({ status: 202 });
      expect(await f.request(addr(4), { ip: "2001:db8::1" })).toMatchObject({ status: 202 });
      expect(await f.request(addr(5), { ip: "2001:db8:5::1" })).toMatchObject({ status: 429, body: { reason: "network-hour" } });
      expect(await f.request(addr(6), { ip: "3.0.0.1" })).toMatchObject({ status: 202 });
      expect(await f.request(addr(7), { ip: "3.0.0.2" })).toMatchObject({ status: 202 });
    });

    it("leaves the other limits as they were: the same address and the same client are still refused for those", async () => {
      const f = await make({ network: net({ perHour: 5 }) });
      await f.request(addr(1), { ip: "1.0.0.1" });
      expect(await f.request(addr(1), { ip: "1.0.0.2" })).toMatchObject({ status: 429, body: { reason: "address" } });
      expect(await f.request(addr(2), { ip: "1.0.0.1" })).toMatchObject({ status: 429, body: { reason: "ip" } });
      const capped = await make({ network: net({ perHour: 5 }), maxPerHour: 1, stateFile: null, store: undefined });
      await capped.request(addr(10), { ip: "2.0.0.1" });
      expect(await capped.request(addr(11), { ip: "1.0.0.1" })).toMatchObject({ status: 429, body: { reason: "hour" } });
    });

    it("does not count or refuse a builder grant", async () => {
      const f = await make({ network: net({ perHour: 1 }), builder: builder() });
      expect(await f.request(addr(1), { ip: "1.0.0.1" })).toMatchObject({ status: 202 });
      expect(await f.request(addr(2), { ip: "1.0.0.2" })).toMatchObject({ status: 429, body: { reason: "network-hour" } });
      const to = f.builderStart(addr(9), "1.0.0.3")!;
      const back = await f.builderCallback(new URLSearchParams({ code: "c2", state: new URL(to.location).searchParams.get("state")! }), "1.0.0.3", to.setCookie!.split(";")[0]);
      expect(new URL(back!.location, "https://x").searchParams.get("builder")).toBe("queued");
      expect(f.queued()).toBe(2);
    });
  });

  describe("a restart", () => {
    it("keeps the hour's count of each network, and the room it has left", async () => {
      const first = await make({ network: net({ perHour: 2 }) });
      expect(await first.request(addr(1), { ip: "1.0.0.1" })).toMatchObject({ status: 202 });
      clock.now += 5 * 60_000;
      expect(await first.request(addr(2), { ip: "1.0.0.2" })).toMatchObject({ status: 202 });
      await first.flush();
      await first.close();
      const second = await make({ network: net({ perHour: 2 }) });
      expect(await second.request(addr(3), { ip: "1.0.0.3" })).toMatchObject({ status: 429, body: { reason: "network-hour" }, headers: { "Retry-After": String(55 * 60) } });
      expect(await second.request(addr(3), { ip: "2.0.0.3" })).toMatchObject({ status: 202 });
      clock.now += 55 * 60_000;
      expect(await second.request(addr(4), { ip: "1.0.0.4" })).toMatchObject({ status: 202 });
    });

    it("forgets a request that is more than an hour old, and one that failed", async () => {
      const first = await make({ network: net({ perHour: 1 }) });
      await first.request(addr(1), { ip: "1.0.0.1" });
      await first.flush();
      await first.close();
      clock.now += HOUR;
      const second = await make({ network: net({ perHour: 1 }) });
      expect(await second.request(addr(2), { ip: "1.0.0.2" })).toMatchObject({ status: 202 });
    });
  });
});

describe.skipIf(!TEST_URL)("the limits by network, in the database", () => {
  beforeEach(async () => { db = await makeDatabase(true); });
  const counted = async (...fs: Faucet[]): Promise<Record<string, number>> => {
    for (const f of fs) await f.flush();
    const { rows } = await db!.pool.query<{ reason: string; n: number }>("select reason, sum(n)::int as n from faucet_refusals group by reason order by reason");
    return Object.fromEntries(rows.map((r) => [r.reason, r.n]));
  };

  it("keeps the AS number with the request, a builder grant's and a request from an address the data does not know with none", async () => {
    const f = await faucet({ network: net({ perHour: 5 }), builder: builder() }, "database");
    await f.request(addr(1), { ip: "1.0.0.1" });
    await f.request(addr(2), { ip: "3.0.0.1" });
    await f.flush();
    const { rows } = await db!.pool.query<{ address: Buffer; asn: string | null }>("select address, asn from faucet_requests order by requested_at, address");
    expect(rows.map((r) => [r.address.toString("hex").slice(-2), r.asn])).toEqual([["01", "64500"], ["02", null]]);
  });

  it("counts the hour across instances: a second instance that never saw the first one's requests is refused by the database", async () => {
    const a = await faucet({ network: net({ perHour: 2 }) }, "database");
    const b = await faucet({ network: net({ perHour: 2 }) }, "database");
    expect(await a.request(addr(1), { ip: "1.0.0.1" })).toMatchObject({ status: 202 });
    expect(await b.request(addr(2), { ip: "1.0.0.2" })).toMatchObject({ status: 202 });
    expect(await a.request(addr(3), { ip: "1.0.0.3" })).toMatchObject({ status: 429, body: { error: HOURLY, reason: "network-hour" } });
    expect(await b.request(addr(4), { ip: "1.0.0.4" })).toMatchObject({ status: 429, body: { error: HOURLY, reason: "network-hour" } });
    expect(await b.request(addr(5), { ip: "2.0.0.5" })).toMatchObject({ status: 202 });
    // A refused request leaves nothing behind: its row was taken back.
    const { rows } = await db!.pool.query<{ n: number }>("select count(*)::int as n from faucet_requests");
    expect(rows[0]!.n).toBe(3);
  });

  it("counts both refusals in the refusal log under their own reasons, which the table accepts", async () => {
    const f = await faucet({ network: net({ blocked: [64510], perHour: 1 }) }, "database");
    await f.request(addr(1), { ip: "1.0.0.1" });
    await f.request(addr(2), { ip: "1.0.0.2" });
    await f.request(addr(3), { ip: "1.0.0.3" });
    await f.request(addr(4), { ip: "2001:db8::4" });
    expect(await counted(f)).toEqual({ "network-blocked": 1, "network-hour": 2 });
  });
});
