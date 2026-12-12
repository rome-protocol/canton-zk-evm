import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { keccak256, parseTransaction, type Hex } from "viem";
import { generatePrivateKey, privateKeyToAccount } from "viem/accounts";
import { checkRequired, makeDatabase, TEST_URL, type TestDatabase } from "./db/testing.ts";
import { ensurePartitions } from "./db/partitions.ts";
import { createFaucet, type Faucet, type FaucetAnswer, type FaucetOptions } from "./faucet.ts";
import type { BuilderOptions } from "./faucet-builder.ts";
import { clientHasher, databaseFaucetStore } from "./faucet-store.ts";
import type { Leader } from "./leader.ts";
import { createQuantumRest } from "./rest/quantum-rest.ts";

checkRequired();

const COIN = 10n ** 18n;
const QUANTUM = 5n * COIN, BUILDER = 100n * COIN;
/** What a transfer to a made account takes on the chain (eth_estimateGas on the public TestNet for the real factory account). */
const NEEDS = 21202n;
const KEY = generatePrivateKey();
const FAUCET = privateKeyToAccount(KEY).address.toLowerCase();
const addr = (n: number) => "0x" + n.toString(16).padStart(40, "0");
/** Addresses 1 to 9 are Quantum Safe accounts (rows of pq_accounts); 10 and above are not. */
const MADE = [1, 2, 3, 4, 5, 6, 7, 8, 9].map(addr);
const DAY = 86400;
const T0 = Date.UTC(2026, 11, 12, 10, 0, 0);
const captcha = { secret: "s", verifyUrl: "https://check.example/verify", scriptUrl: "https://check.example/api.js", siteKey: "k", widgetClass: "c" };
const follower: Leader = { isLeader: async () => false, release: async () => undefined };

let db: TestDatabase | undefined;
let clock: { now: number };
let lookups: number;
let raws: string[];

beforeEach(async () => {
  if (TEST_URL) {
    db = await makeDatabase(true);
    await ensurePartitions(db.pool, { head: 0 });
    for (const [i, a] of MADE.entries()) {
      await db.pool.query("insert into pq_accounts (account, owner, key_hash, block_number, tx_index, log_index) values ($1, $2, $3, 1, 0, $4)", [Buffer.from(a.slice(2), "hex"), Buffer.alloc(20, 1), Buffer.alloc(32, 2), i]);
    }
  }
  clock = { now: T0 };
  lookups = 0;
  raws = [];
  for (const m of ["log", "error", "warn", "info"] as const) vi.spyOn(console, m).mockImplementation(() => {});
});
afterEach(async () => { vi.restoreAllMocks(); await db?.drop(); db = undefined; });

function reth(over: Record<string, unknown> = {}): FaucetOptions["reth"] {
  return {
    balance: async () => 10n ** 24n, nonce: async () => 0, gasPrice: async () => 1n, priorityFee: async () => 1n,
    sendRaw: async (raw: Hex) => { raws.push(raw); return keccak256(raw); }, transaction: async () => null,
    // A made account is a contract (an ERC-1967 proxy), whose receive takes 21,202 gas on the chain; every other address holds no code.
    code: async (a: string) => (MADE.includes(a) ? "0x6080604052" : "0x"), estimateGas: async () => NEEDS, ...over,
  } as unknown as FaucetOptions["reth"];
}
const verifier = (success: boolean): typeof fetch => (async () => new Response(JSON.stringify({ success }))) as typeof fetch;

/** The real lookup the page's Quantum Safe count uses, with a count of the times it is asked. */
function lookup(): NonNullable<FaucetOptions["quantum"]>["accounts"] {
  const rest = createQuantumRest(async (sql, values) => (await db!.pool.query(sql, values)).rows);
  return { accountsAmong: async (a) => { lookups++; return rest.accountsAmong(a); } };
}

async function faucet(over: Partial<FaucetOptions> = {}): Promise<Faucet> {
  const f = createFaucet({
    key: KEY, chainId: 770101, amountWei: COIN, perAddressSeconds: DAY, perIpSeconds: 600, maxPerHour: 100000, batch: 100, queueMax: 5000, stateFile: null, captcha: null,
    reth: reth(), now: () => clock.now, store: databaseFaucetStore(db!.pool, COIN, () => clock.now), clientKeyHash: clientHasher(Buffer.alloc(32, 7)),
    swapUrl: "https://swap.example/", quantum: { amountWei: QUANTUM, accounts: lookup() }, ...over,
  });
  await f.ready();
  return f;
}

const paid = (): { to: string | null | undefined; value: bigint | undefined }[] => raws.map((r) => { const t = parseTransaction(r as Hex); return { to: t.to, value: t.value }; });
const tickets = async (): Promise<Map<string, { amount?: string | null; account?: string | null }>> => {
  const state = await databaseFaucetStore(db!.pool, COIN, () => clock.now).load({ now: clock.now, addressMs: DAY * 1000, ipMs: 600_000, max: 100 });
  return new Map(state.tickets.map((t) => [t.to, t]));
};
const idOf = (a: FaucetAnswer) => (a.body as { ticket: string }).ticket;
let n = 0;
/** A transaction the indexer wrote: the faucet's wallet sent `value` to `to`. */
async function transferTo(to: string): Promise<void> {
  n++;
  await db!.pool.query(
    `insert into transactions (block_number, tx_index, hash, type, from_address, to_address, nonce, value, gas_limit, effective_gas_price, gas_used, cumulative_gas_used, status, input, log_count)
     values ($1, 0, $2, 2, $3, $4, 0, $5, 21000, 1, 21000, 21000, 1, ''::bytea, 0)`,
    [n, Buffer.from(n.toString(16).padStart(64, "0"), "hex"), Buffer.from(FAUCET.slice(2), "hex"), Buffer.from(to.slice(2), "hex"), COIN.toString()],
  );
}

describe.skipIf(!TEST_URL)("the faucet's quantum amount", () => {
  it("pays a made Quantum Safe account the quantum amount: the answer, the ticket and the signed transfer say so", async () => {
    const f = await faucet();
    const a = await f.request(addr(1), { ip: "1.1.1.1" });
    expect(a).toMatchObject({ status: 202, body: { to: addr(1), amount: QUANTUM.toString() } });
    expect(f.ticket(idOf(a))).toMatchObject({ amount: QUANTUM.toString(), status: "queued" });
    await f.process();
    expect(paid()).toEqual([{ to: addr(1), value: QUANTUM }]);
    expect(f.ticket(idOf(a))).toMatchObject({ amount: QUANTUM.toString(), status: "sent" });
    expect(lookups).toBe(1);
  });

  it("signs the payout to a made account with enough gas for its receive: at 21,000 the chain's transfer runs out of gas and the account gets nothing", async () => {
    const f = await faucet();
    await f.request(addr(1), { ip: "1.1.1.1" });
    await f.process();
    const gas = parseTransaction(raws[0] as Hex).gas!;
    expect(gas).toBeGreaterThanOrEqual(NEEDS);
    expect(gas).toBe((NEEDS * 6n) / 5n);
  });

  it("pays an address with no account, and a plain address, the plain amount, and their tickets carry no amount of their own, in the run that pays a made account the quantum amount", async () => {
    const f = await faucet();
    const a = await f.request(addr(10), { ip: "1.1.1.1" }), b = await f.request(addr(11), { ip: "1.1.1.2" }), c = await f.request(addr(1), { ip: "1.1.1.3" });
    expect(a).toMatchObject({ status: 202, body: { amount: COIN.toString() } });
    expect(b).toMatchObject({ status: 202, body: { amount: COIN.toString() } });
    expect(c).toMatchObject({ status: 202, body: { amount: QUANTUM.toString() } });
    await f.process();
    expect(paid()).toEqual([{ to: addr(10), value: COIN }, { to: addr(11), value: COIN }, { to: addr(1), value: QUANTUM }]);
    await f.flush();
    expect([...(await tickets()).values()].map((t) => t.amount)).toEqual([undefined, undefined, QUANTUM.toString()]);
  });

  it("keeps the amount of a quantum ticket in its row, and of nothing else", async () => {
    const f = await faucet();
    await f.request(addr(1), { ip: "1.1.1.1" });
    await f.request(addr(10), { ip: "1.1.1.2" });
    await f.flush();
    const t = await tickets();
    expect(t.get(addr(1))?.amount).toBe(QUANTUM.toString());
    expect(t.get(addr(10))?.amount).toBeUndefined();
  });

  describe("every other rule of a plain request applies to it as it does to a plain one", () => {
    it("once per address: also after a transfer the indexer wrote, and a second request later", async () => {
      const f = await faucet({ oncePerAddress: true });
      const q1 = await f.request(addr(1), { ip: "1.1.1.1" }), p1 = await f.request(addr(10), { ip: "1.1.1.2" });
      expect(q1).toMatchObject({ status: 202, body: { amount: QUANTUM.toString() } });
      expect(p1).toMatchObject({ status: 202, body: { amount: COIN.toString() } });
      lookups = 0;
      const q2 = await f.request(addr(1), { ip: "2.2.2.1" }), p2 = await f.request(addr(10), { ip: "2.2.2.2" });
      expect(q2).toEqual(p2);
      expect(q2).toMatchObject({ status: 429, body: { reason: "once", swapUrl: "https://swap.example/" } });
      expect(lookups).toBe(0);
      // The indexed transfer is seen where the request is written, after the amount is known: one look.
      await transferTo(addr(2));
      await transferTo(addr(11));
      const q3 = await f.request(addr(2), { ip: "3.3.3.1" });
      expect(lookups).toBe(1);
      const p3 = await f.request(addr(11), { ip: "3.3.3.2" });
      expect(q3).toEqual(p3);
      expect(q3).toMatchObject({ status: 429, body: { reason: "once" } });
      expect(f.queued()).toBe(2);
    });

    it("the window of an address, when once-per-address is off", async () => {
      const f = await faucet();
      const q0 = await f.request(addr(1), { ip: "1.1.1.1" });
      expect(q0).toMatchObject({ status: 202, body: { amount: QUANTUM.toString() } });
      await f.request(addr(10), { ip: "1.1.1.2" });
      lookups = 0;
      const q = await f.request(addr(1), { ip: "2.2.2.1" }), p = await f.request(addr(10), { ip: "2.2.2.2" });
      expect(q).toEqual(p);
      expect(q).toMatchObject({ status: 429, body: { reason: "address" } });
      expect(lookups).toBe(0);
    });

    it("per client address, whichever of the two asked first", async () => {
      const f = await faucet();
      expect(await f.request(addr(1), { ip: "1.1.1.1" })).toMatchObject({ status: 202, body: { amount: QUANTUM.toString() } });
      const afterQuantum = await f.request(addr(10), { ip: "1.1.1.1" });
      expect((await f.request(addr(11), { ip: "2.2.2.2" })).status).toBe(202);
      lookups = 0;
      const afterPlain = await f.request(addr(2), { ip: "2.2.2.2" });
      expect(afterQuantum).toMatchObject({ status: 429, body: { reason: "ip" } });
      expect(afterPlain).toEqual(afterQuantum);
      expect(lookups).toBe(0);
    });

    it("the hourly cap: a quantum request uses it up, and one over it is refused without a look", async () => {
      const f = await faucet({ maxPerHour: 1 });
      expect(await f.request(addr(1), { ip: "1.1.1.1" })).toMatchObject({ status: 202, body: { amount: QUANTUM.toString() } });
      const afterQuantum = await f.request(addr(10), { ip: "2.2.2.2" });
      expect(afterQuantum).toMatchObject({ status: 429, body: { reason: "hour" } });
      clock.now += 3600_000;
      expect((await f.request(addr(11), { ip: "3.3.3.3" })).status).toBe(202);
      lookups = 0;
      const afterPlain = await f.request(addr(2), { ip: "4.4.4.4" });
      expect(afterPlain).toMatchObject({ status: 429, body: { reason: "hour" } });
      expect(afterPlain).toEqual({ ...afterQuantum, headers: afterPlain.headers });
      expect(lookups).toBe(0);
    });

    it("the human check: a missing or failed token is refused without a look, and a passed one is paid the quantum amount", async () => {
      const bad = await faucet({ captcha, fetch: verifier(false) });
      const q = await bad.request(addr(1), { ip: "1.1.1.1" }), p = await bad.request(addr(10), { ip: "1.1.1.2" });
      expect(q).toEqual(p);
      expect(q).toMatchObject({ status: 403, body: { reason: "captcha" } });
      const q2 = await bad.request(addr(1), { ip: "1.1.1.3", captcha: "tok" }), p2 = await bad.request(addr(10), { ip: "1.1.1.4", captcha: "tok" });
      expect(q2).toEqual(p2);
      expect(q2).toMatchObject({ status: 403, body: { reason: "captcha" } });
      expect(lookups).toBe(0);
      const good = await faucet({ captcha, fetch: verifier(true) });
      expect(await good.request(addr(2), { ip: "2.2.2.1", captcha: "tok" })).toMatchObject({ status: 202, body: { amount: QUANTUM.toString() } });
      expect(lookups).toBe(1);
    });
  });

  it("pays the quantum amount when the leader takes another instance's request from the database, and shows it through find()", async () => {
    // The leader and an instance that will only be asked for a ticket are both running before the request is made, so neither read it at its start.
    const lead = await faucet();
    const other = await faucet({ leader: follower });
    const first = await faucet({ leader: follower });
    const a = await first.request(addr(1), { ip: "1.1.1.1" });
    const id = idOf(a);
    await first.flush();
    expect(lead.ticket(id)).toBeNull();
    await lead.process();
    expect(paid()).toEqual([{ to: addr(1), value: QUANTUM }]);
    expect(lead.ticket(id)).toMatchObject({ amount: QUANTUM.toString() });
    expect(other.ticket(id)).toBeNull();
    expect(await other.find(id)).toMatchObject({ amount: QUANTUM.toString() });
  });

  it("pays a request queued before a stop at its own amount when the faucet starts again", async () => {
    const first = await faucet();
    const a = await first.request(addr(2), { ip: "1.1.1.1" });
    await first.close();
    const second = await faucet();
    expect(second.ticket(idOf(a))).toMatchObject({ amount: QUANTUM.toString(), status: "queued" });
    await second.process();
    expect(paid()).toEqual([{ to: addr(2), value: QUANTUM }]);
  });

  it("pays a builder grant to a made Quantum Safe account the builder amount, as a builder ticket, and makes no lookup", async () => {
    const bearer = "access_" + "token";
    const github: typeof fetch = async (url) => {
      const u = String(url);
      if (u === "https://github.com/login/oauth/access_token") return Response.json({ [bearer]: "tok" });
      if (u === "https://api.github.com/user") return Response.json({ id: 77, created_at: new Date(clock.now - 90 * DAY * 1000).toISOString() });
      throw new Error(`the fake GitHub was asked for ${u}`);
    };
    const options: BuilderOptions = {
      clientId: "Iv1.testclient", clientSecret: "s3cret-" + Math.random().toString(36).slice(2), redirectUrl: "https://explorer.example.org/api/faucet/github/callback",
      key: Buffer.alloc(32, 7), amountWei: BUILDER, perAccountSeconds: 7 * DAY, minAccountAgeDays: 30, maxPerDay: 200,
    };
    const f = await faucet({ builder: options, fetch: github });
    const start = f.builderStart(addr(3), "1.1.1.1")!;
    const state = new URL(start.location).searchParams.get("state")!;
    await f.builderCallback(new URLSearchParams({ code: "c", state }), "1.1.1.1", start.setCookie!.split(";")[0]);
    expect(f.queued()).toBe(1);
    await f.process();
    expect(paid()).toEqual([{ to: addr(3), value: BUILDER }]);
    await f.flush();
    expect((await tickets()).get(addr(3))).toMatchObject({ amount: BUILDER.toString(), account: expect.any(String) });
    expect(lookups).toBe(0);
  });

  it("shows the quantum amount in its settings when it is set, and no key when it is not", async () => {
    expect(await (await faucet()).info()).toMatchObject({ on: true, amount: COIN.toString(), quantum: { on: true, amount: QUANTUM.toString() } });
    const off = await (await faucet({ quantum: null })).info();
    expect("quantum" in off).toBe(false);
    expect((await (await faucet({ key: null })).info()).quantum).toEqual({ on: false, amount: QUANTUM.toString() });
  });

  it("with the setting unset, an account is paid the plain amount, with no look and no amount on its ticket", async () => {
    const f = await faucet({ quantum: undefined });
    const a = await f.request(addr(1), { ip: "1.1.1.1" });
    expect(a).toMatchObject({ status: 202, body: { amount: COIN.toString() } });
    await f.process();
    expect(paid()).toEqual([{ to: addr(1), value: COIN }]);
    expect(lookups).toBe(0);
    expect((await tickets()).get(addr(1))?.amount).toBeUndefined();
  });

  it("checks the balance at the ticket's own amount, and pays each ticket of a batch at its own", async () => {
    const poor = await faucet({ reth: reth({ balance: async () => 2n * COIN }) });
    expect(await poor.request(addr(1), { ip: "1.1.1.1" })).toMatchObject({ status: 503, body: { reason: "empty", error: "The faucet is empty." } });
    expect(poor.queued()).toBe(0);
    expect((await poor.request(addr(10), { ip: "1.1.1.2" })).status).toBe(202);
    expect(poor.queued()).toBe(1);
    const f = await faucet();
    await f.request(addr(2), { ip: "2.2.2.1" });
    await f.request(addr(12), { ip: "2.2.2.2" });
    await f.request(addr(3), { ip: "2.2.2.3" });
    await f.process();
    expect(paid().filter((p) => p.to !== addr(10))).toEqual([{ to: addr(2), value: QUANTUM }, { to: addr(12), value: COIN }, { to: addr(3), value: QUANTUM }]);
  });

  it("turns a request away, with nothing taken, when the lookup fails, and takes the same address when it asks again", async () => {
    let fails = true;
    const real = lookup();
    const f = await faucet({ quantum: { amountWei: QUANTUM, accounts: { accountsAmong: async (a) => { if (fails) throw new Error("boom"); return real.accountsAmong(a); } } } });
    const refused = await f.request(addr(1), { ip: "1.1.1.1" });
    expect(refused).toMatchObject({ status: 503, headers: { "Retry-After": "5" } });
    expect((refused.body as { error: string }).error).toBe("The faucet cannot read its database right now, so this request was turned away, not lost: nothing was taken from you. Try again in a moment.");
    expect(console.error).toHaveBeenCalledWith("faucet: cannot read the database: boom");
    expect(f.queued()).toBe(0);
    expect(await tickets()).toEqual(new Map());
    fails = false;
    expect(await f.request(addr(1), { ip: "1.1.1.1" })).toMatchObject({ status: 202, body: { amount: QUANTUM.toString() } });
    expect(f.queued()).toBe(1);
  });
});
