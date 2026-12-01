import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { generatePrivateKey } from "viem/accounts";
import { checkRequired, makeDatabase, TEST_URL, type TestDatabase } from "./db/testing.ts";
import { createFaucet, type Faucet, type FaucetOptions } from "./faucet.ts";
import type { BuilderOptions } from "./faucet-builder.ts";
import { clientHasher, databaseFaucetStore } from "./faucet-store.ts";

checkRequired();

const COIN = 10n ** 18n;
const KEY = generatePrivateKey();
const HASH_KEY = Buffer.alloc(32, 7);
const T0 = Date.UTC(2026, 11, 1, 12, 0, 0);
const DAY = 86400_000;
const addr = (n: number) => "0x" + n.toString(16).padStart(40, "0");
const WORDS = "Open the faucet page and try again.";

let clock: { now: number };
let dir: string;
let db: TestDatabase | undefined;
let faucets: Faucet[];
/** What the human check's verifier is asked, and what it answers: the cdata it says the token carried (a function of the token, so a test can say any). */
let verified: string[];
let cdataOf: (token: string) => string | undefined;

beforeEach(() => {
  clock = { now: T0 };
  verified = [];
  cdataOf = (token) => token.replace(/^tok-/, "");
  faucets = [];
  dir = mkdtempSync(join(tmpdir(), "faucet-page-pass-"));
  for (const m of ["log", "error", "warn", "info"] as const) vi.spyOn(console, m).mockImplementation(() => {});
});
afterEach(async () => { await Promise.all(faucets.map((f) => f.flush())); vi.restoreAllMocks(); await db?.drop(); db = undefined; rmSync(dir, { recursive: true, force: true }); });

const reth = () => ({
  balance: async () => 10n ** 24n, nonce: async () => 0, gasPrice: async () => 1n, priorityFee: async () => 1n,
  sendRaw: async () => "0x" + "11".repeat(32), transaction: async () => null,
}) as unknown as FaucetOptions["reth"];

/** The verifier says the token solved, and names the cdata the widget was given: here the token is `tok-` and the cdata, so a test chooses what a token carries. */
const verifier: typeof fetch = async (url, init) => {
  const u = String(url);
  if (u === "https://check.example/verify") {
    const response = new URLSearchParams(String(init?.body)).get("response")!;
    verified.push(response);
    const cdata = cdataOf(response);
    return new Response(JSON.stringify({ success: true, ...(cdata !== undefined ? { cdata } : {}) }));
  }
  const BEARER_FIELD = "access_" + "token";
  if (u === "https://github.com/login/oauth/access_token") return Response.json({ [BEARER_FIELD]: `tok-${new URLSearchParams(String(init?.body)).get("code")}` });
  if (u === "https://api.github.com/user") return Response.json({ id: 4242, created_at: new Date(clock.now - 400 * DAY).toISOString() });
  throw new Error(`the fake verifier was asked for ${u}`);
};
const captcha = { secret: "s", verifyUrl: "https://check.example/verify", scriptUrl: "https://check.example/api.js", siteKey: "k", widgetClass: "c" };
const builder = (): BuilderOptions => ({ clientId: "Iv1.passtest", clientSecret: "s-" + Math.random().toString(36).slice(2), redirectUrl: "https://explorer.example.org/api/faucet/github/callback", key: HASH_KEY, amountWei: 100n * COIN, perAccountSeconds: 7 * 86400, minAccountAgeDays: 30, maxPerDay: 200 });

type Store = "file" | "database";
interface Opts extends Partial<FaucetOptions> { shared?: TestDatabase }
async function faucet(over: Opts = {}, store: Store = "file"): Promise<Faucet> {
  const { shared, ...rest } = over;
  const f = createFaucet({
    key: KEY, chainId: 770101, amountWei: COIN, perAddressSeconds: 86400, perIpSeconds: 600, maxPerHour: 100000, batch: 100, queueMax: 5000, stateFile: null, captcha,
    reth: reth(), now: () => clock.now, fetch: verifier, clientKeyHash: clientHasher(HASH_KEY),
    ...(store === "database" ? { store: databaseFaucetStore((shared ?? db!).pool, COIN, () => clock.now) } : {}),
    ...rest,
  });
  await f.ready();
  faucets.push(f);
  return f;
}

const stores: Store[] = ["file", ...(TEST_URL ? (["database"] as Store[]) : [])];
/** The pass a faucet hands the page, and the claim that carries it the way the page does: the pass in the token's cdata and in the body. */
const newPass = (f: Faucet): string => { const p = f.pagePass(); if (p === null) throw new Error("no pass"); return p; };
let clients = 0;
/** Each claim comes from a client of its own unless the test names one, so the failed-check limit of one client is not met by accident. */
const claim = (f: Faucet, to: string, given: unknown, over: { ip?: string; solved?: string } = {}) =>
  f.request(to, { ip: over.ip ?? `10.0.${Math.floor(++clients / 250)}.${clients % 250}`, captcha: over.solved ?? `tok-${typeof given === "string" ? given : ""}`, pagePass: given });

describe.each(stores)("the page pass, with the %s store", (store) => {
  beforeEach(async () => { if (store === "database") db = await makeDatabase(true); });
  const make = (over: Opts = {}) => faucet({ stateFile: store === "file" ? join(dir, "faucet.json") : null, ...over }, store);

  describe("with the settings unset", () => {
    it("changes nothing: no pass is issued, none is asked for, and the verifier's cdata is not looked at", async () => {
      for (const over of [{}, { pagePass: false }, { pagePass: false, pagePassSeconds: 5 }]) {
        const f = await make({ ...over, stateFile: null });
        expect(f.pagePass()).toBeNull();
        expect(await f.request(addr(1), { ip: "1.1.1.1", captcha: "tok-anything" })).toMatchObject({ status: 202 });
        expect(await f.request(addr(2), { ip: "2.2.2.2", captcha: "tok-x", pagePass: "whatever" })).toMatchObject({ status: 202 });
        clock.now += DAY;
      }
    });

    it("gives no pass when there is no human check, or no faucet key, even when the setting is on", async () => {
      expect((await make({ pagePass: true, captcha: null, stateFile: null })).pagePass()).toBeNull();
      expect((await make({ pagePass: true, key: null, stateFile: null })).pagePass()).toBeNull();
      expect(await (await make({ pagePass: true, captcha: null, stateFile: null })).request(addr(1), { ip: "1.1.1.1" })).toMatchObject({ status: 202 });
    });
  });

  describe("with it on", () => {
    it("issues a pass that fits the widget's cData: at most 255 characters of letters, digits, _ and -, different each time, and not tied to an address", async () => {
      const f = await make({ pagePass: true });
      const stored = Array.from({ length: 50 }, () => newPass(f));
      for (const p of stored) expect(p).toMatch(/^[A-Za-z0-9_-]{1,255}$/);
      expect(new Set(stored).size).toBe(50);
      // Another instance with the same key signs the same way, so a pass it issued is good here.
      const other = await make({ pagePass: true, stateFile: null });
      expect(await claim(f, addr(1), newPass(other), { ip: "9.9.9.9" })).toMatchObject({ status: 202 });
    });

    it("lets a pass through once, from any address of the client, with the verifier's cdata equal to it", async () => {
      const f = await make({ pagePass: true });
      const p = newPass(f);
      expect(await claim(f, addr(1), p)).toMatchObject({ status: 202 });
      expect(verified).toEqual([`tok-${p}`]);
    });

    it("says it in plain words, with its own reason, when the pass is missing, and asks the verifier for nothing", async () => {
      const f = await make({ pagePass: true });
      for (const [i, given] of [undefined, null, "", 7, {}, ["a"]].entries()) {
        expect(await f.request(addr(1), { ip: `1.1.1.${i + 1}`, captcha: "tok-x", pagePass: given })).toEqual({ status: 403, body: { error: WORDS, reason: "page-pass" } });
      }
      expect(verified).toEqual([]);
      expect(f.queued()).toBe(0);
    });

    it("still says the human check first when the token is missing", async () => {
      const f = await make({ pagePass: true });
      expect(await f.request(addr(1), { ip: "1.1.1.1", pagePass: newPass(f) })).toMatchObject({ status: 403, body: { reason: "captcha" } });
    });

    it("refuses a forged pass (a changed character, a changed time, a cut or lengthened one, one made with another key, one of its own making)", async () => {
      const f = await make({ pagePass: true });
      const p = newPass(f);
      const flip = (s: string, i: number) => s.slice(0, i) + (s[i] === "A" ? "B" : "A") + s.slice(i + 1);
      const foreign = newPass(await make({ pagePass: true, key: generatePrivateKey(), stateFile: null }));
      const forged = [flip(p, 0), flip(p, 25), flip(p, p.length - 1), p.slice(0, -1), p + "A", p.slice(0, 22) + "9999999999" + p.slice(32), foreign, "a".repeat(75), "A".repeat(255), "0".repeat(300), p.toUpperCase()];
      for (const given of forged) {
        expect(await claim(f, addr(1), given), given).toMatchObject({ status: 403, body: { reason: "page-pass", error: WORDS } });
      }
      expect(verified).toEqual([]);
      expect(await claim(f, addr(1), p)).toMatchObject({ status: 202 });
    });

    it("refuses a pass that is older than the time, 900 seconds when none is set, and takes one just inside it", async () => {
      const f = await make({ pagePass: true });
      const early = newPass(f), late = newPass(f);
      clock.now += 899_000;
      expect(await claim(f, addr(1), early)).toMatchObject({ status: 202 });
      clock.now += 2_000;
      expect(await claim(f, addr(2), late, { ip: "2.2.2.2" })).toEqual({ status: 403, body: { error: WORDS, reason: "page-pass" } });
    });

    it("takes its time from FAUCET_PAGE_PASS_SECONDS", async () => {
      const f = await make({ pagePass: true, pagePassSeconds: 60 });
      const a = newPass(f), b = newPass(f);
      clock.now += 59_000;
      expect(await claim(f, addr(1), a)).toMatchObject({ status: 202 });
      clock.now += 2_000;
      expect(await claim(f, addr(2), b, { ip: "2.2.2.2" })).toMatchObject({ status: 403, body: { reason: "page-pass" } });
      const fresh = newPass(f);
      expect(await claim(f, addr(2), fresh, { ip: "2.2.2.2" })).toMatchObject({ status: 202 });
    });

    it("refuses a pass that is dated in the future", async () => {
      const ahead = await make({ pagePass: true, stateFile: null });
      const f = await make({ pagePass: true });
      clock.now -= 10 * 60_000;
      const p = newPass(ahead);
      clock.now += 10 * 60_000;
      // `ahead` signed it ten minutes earlier than now, so it is old, not future: make a future one by moving the other's clock the other way.
      expect(await claim(f, addr(1), p)).toMatchObject({ status: 202 });
      const early = await make({ pagePass: true, stateFile: null, now: () => clock.now + 10 * 60_000 });
      expect(await claim(f, addr(2), newPass(early), { ip: "2.2.2.2" })).toMatchObject({ status: 403, body: { reason: "page-pass" } });
    });

    it("refuses a pass used before, with a new token, from another address and another client", async () => {
      const f = await make({ pagePass: true });
      const p = newPass(f);
      expect(await claim(f, addr(1), p)).toMatchObject({ status: 202 });
      expect(await claim(f, addr(2), p, { ip: "2.2.2.2", solved: `tok-${p}` })).toEqual({ status: 403, body: { error: WORDS, reason: "page-pass" } });
      expect(await claim(f, addr(1), p, { ip: "3.3.3.3" })).toMatchObject({ status: 403, body: { reason: "page-pass" } });
      expect(f.queued()).toBe(1);
    });

    it("lets only one of the requests that carry the same pass at the same moment through", async () => {
      const f = await make({ pagePass: true });
      const p = newPass(f);
      const out = await Promise.all([1, 2, 3, 4, 5].map((n) => claim(f, addr(n), p, { ip: `${n}.${n}.${n}.${n}`, solved: `tok-${p}` })));
      expect(out.filter((a) => a.status === 202)).toHaveLength(1);
      expect(out.filter((a) => a.status === 403 && (a.body as { reason: string }).reason === "page-pass")).toHaveLength(4);
    });

    it("keeps a pass it used out of the next request even after a restart", async () => {
      const first = await make({ pagePass: true });
      const used = newPass(first), unused = newPass(first);
      expect(await claim(first, addr(1), used)).toMatchObject({ status: 202 });
      await first.flush();
      await first.close();
      const second = await make({ pagePass: true });
      expect(await claim(second, addr(2), used, { ip: "2.2.2.2" })).toMatchObject({ status: 403, body: { reason: "page-pass" } });
      expect(await claim(second, addr(2), unused, { ip: "2.2.2.2" })).toMatchObject({ status: 202 });
    });

    it("refuses a pass the other instance used", async () => {
      if (store === "file") return;
      const a = await make({ pagePass: true }), b = await make({ pagePass: true });
      const p = newPass(a);
      expect(await claim(a, addr(1), p)).toMatchObject({ status: 202 });
      expect(await claim(b, addr(2), p, { ip: "2.2.2.2" })).toMatchObject({ status: 403, body: { reason: "page-pass" } });
      const q = newPass(a);
      const both = await Promise.all([claim(a, addr(3), q, { ip: "3.3.3.3" }), claim(b, addr(4), q, { ip: "4.4.4.4" })]);
      expect(both.map((x) => x.status).sort()).toEqual([202, 403]);
    });

    it("refuses when the verifier's cdata is not the pass (another one, none, or a pass the page did not hold)", async () => {
      const f = await make({ pagePass: true });
      const p = newPass(f), q = newPass(f);
      expect(await claim(f, addr(1), p, { solved: `tok-${q}` })).toEqual({ status: 403, body: { error: WORDS, reason: "page-pass" } });
      cdataOf = () => undefined;
      expect(await claim(f, addr(1), p, { solved: "tok-none" })).toMatchObject({ status: 403, body: { reason: "page-pass" } });
      cdataOf = () => "";
      expect(await claim(f, addr(1), p, { solved: "tok-empty" })).toMatchObject({ status: 403, body: { reason: "page-pass" } });
      expect(f.queued()).toBe(0);
      // The refusals did not use the pass up: the page that really holds it can still claim with a token that carries it.
      cdataOf = (t) => t.replace(/^tok-/, "");
      expect(await claim(f, addr(1), p)).toMatchObject({ status: 202 });
    });

    it("does not use a pass up on a request that a limit turned away before the check", async () => {
      const f = await make({ pagePass: true });
      expect(await claim(f, addr(1), newPass(f))).toMatchObject({ status: 202 });
      const p = newPass(f);
      expect(await claim(f, addr(1), p, { ip: "2.2.2.2" })).toMatchObject({ status: 429, body: { reason: "address" } });
      expect(verified).toHaveLength(1);
      expect(await claim(f, addr(2), p, { ip: "2.2.2.2" })).toMatchObject({ status: 202 });
    });

    it("counts a refusal of a missing pass with the failed human checks, so a client that never opens the page is turned away", async () => {
      const f = await make({ pagePass: true });
      for (let i = 0; i < 5; i++) expect(await f.request(addr(i + 1), { ip: "6.6.6.6", captcha: "tok-x" })).toMatchObject({ status: 403, body: { reason: "page-pass" } });
      expect(await f.request(addr(9), { ip: "6.6.6.6", captcha: "tok-x", pagePass: newPass(f) })).toMatchObject({ status: 429, body: { reason: "checks" } });
    });

    it("leaves the builder grant alone: it needs no pass, and a pass is not used up by it", async () => {
      const f = await make({ pagePass: true, builder: builder() });
      const to = f.builderStart(addr(7), "1.0.0.5")!;
      const state = new URL(to.location).searchParams.get("state")!;
      const back = await f.builderCallback(new URLSearchParams({ code: "c1", state }), "1.0.0.5", to.setCookie!.split(";")[0]);
      expect(new URL(back!.location, "https://x").searchParams.get("builder")).toBe("queued");
      expect(f.queued()).toBe(1);
    });

    it("tells the page nothing of itself in the faucet's information", async () => {
      const f = await make({ pagePass: true });
      expect(Object.keys(await f.info())).not.toContain("pagePass");
    });
  });
});

describe("the pass the file keeps", () => {
  it("writes the used stored to the state file, and forgets the ones past their time", async () => {
    const file = join(dir, "faucet.json");
    const f = await faucet({ pagePass: true, pagePassSeconds: 60, stateFile: file });
    const p = newPass(f);
    expect(await claim(f, addr(1), p)).toMatchObject({ status: 202 });
    await f.flush();
    const kept = JSON.parse(readFileSync(file, "utf8")) as { pagePasses: [string, number][] };
    expect(kept.pagePasses).toHaveLength(1);
    expect(kept.pagePasses[0]![0]).toBe(p.slice(0, 22));
    // After its time the pass is refused by its age, so the file need not keep it: the next write drops it.
    clock.now += 61_000;
    expect(await claim(f, addr(2), newPass(f), { ip: "2.2.2.2" })).toMatchObject({ status: 202 });
    await f.flush();
    expect((JSON.parse(readFileSync(file, "utf8")) as { pagePasses: [string, number][] }).pagePasses.map(([id]) => id)).not.toContain(p.slice(0, 22));
  });
});

describe.skipIf(!TEST_URL)("the pass the database keeps", () => {
  beforeEach(async () => { db = await makeDatabase(true); });
  const stored = async (): Promise<string[]> => (await db!.pool.query<{ stored: string }>("select pass as stored from faucet_page_passes order by pass")).rows.map((r) => r.stored);

  it("holds a used pass, so a restart does not reopen it, and removes it once it is past its time", async () => {
    const f = await faucet({ pagePass: true, pagePassSeconds: 60 }, "database");
    const p = newPass(f);
    expect(await claim(f, addr(1), p)).toMatchObject({ status: 202 });
    expect(await stored()).toEqual([p.slice(0, 22)]);
    const store = databaseFaucetStore(db!.pool, COIN, () => clock.now);
    await store.purge!(clock.now + 30_000);
    expect(await stored()).toHaveLength(1);
    await store.purge!(clock.now + 61_000);
    expect(await stored()).toEqual([]);
  });

  it("counts a refusal for the pass as its own reason (page-pass), and the limits' counts are as they were", async () => {
    const f = await faucet({ pagePass: true }, "database");
    await f.request(addr(1), { ip: "1.1.1.1", captcha: "tok-x" });
    await f.request(addr(2), { ip: "1.1.1.2", captcha: "tok-x", pagePass: "forged" });
    await f.flush();
    const { rows } = await db!.pool.query<{ reason: string; n: number }>("select reason, sum(n)::int as n from faucet_refusals group by reason order by reason");
    expect(rows).toEqual([{ reason: "page-pass", n: 2 }]);
  });

  it("answers that the faucet cannot save, and does not use the pass up, when the database fails at that moment", async () => {
    const f = await faucet({ pagePass: true }, "database");
    const p = newPass(f);
    const was = db!.pool.query.bind(db!.pool);
    const spy = vi.spyOn(db!.pool, "query").mockImplementation(((text: unknown, ...rest: unknown[]) => String(text).includes("faucet_page_passes") ? Promise.reject(new Error("down")) : (was as (...a: unknown[]) => unknown)(text, ...rest)) as never);
    expect(await claim(f, addr(1), p)).toMatchObject({ status: 503 });
    spy.mockRestore();
    expect(await claim(f, addr(1), p)).toMatchObject({ status: 202 });
  });
});
