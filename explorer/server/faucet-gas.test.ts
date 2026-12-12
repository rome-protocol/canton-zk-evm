import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { keccak256, parseTransaction, type Hex } from "viem";
import { generatePrivateKey, privateKeyToAccount } from "viem/accounts";
import { checkRequired, makeDatabase, TEST_URL, type TestDatabase } from "./db/testing.ts";
import { createFaucet, FAUCET_GAS, FAUCET_GAS_CAP, type Faucet, type FaucetOptions } from "./faucet.ts";
import { clientHasher, databaseFaucetStore } from "./faucet-store.ts";
import { RethError } from "./reth.ts";

checkRequired();

const COIN = 10n ** 18n;
const KEY = generatePrivateKey();
const FAUCET = privateKeyToAccount(KEY).address.toLowerCase();
const addr = (n: number) => "0x" + n.toString(16).padStart(40, "0");
/** Addresses 1 to 9 hold code (an account the factory made); 10 and above hold none. */
const hasCode = (a: string) => Number(BigInt(a)) < 10;
const T0 = Date.UTC(2026, 11, 12, 10, 0, 0);

let clock: { now: number };
let raws: string[];
let estimates: { from: string; to: string; value: bigint }[];
let estimate: () => Promise<bigint>;
let balance: bigint;
let dir: string | undefined;
let db: TestDatabase | undefined;

beforeEach(async () => {
  clock = { now: T0 };
  raws = [];
  estimates = [];
  estimate = async () => 21202n;
  balance = 10n ** 24n;
  if (TEST_URL) db = await makeDatabase(true);
  for (const m of ["log", "error", "warn", "info"] as const) vi.spyOn(console, m).mockImplementation(() => {});
});
afterEach(async () => {
  vi.restoreAllMocks();
  if (dir) rmSync(dir, { recursive: true, force: true });
  dir = undefined;
  await db?.drop();
  db = undefined;
});

function reth(over: Record<string, unknown> = {}): FaucetOptions["reth"] {
  return {
    balance: async () => balance, nonce: async () => 0, gasPrice: async () => 1n, priorityFee: async () => 1n,
    sendRaw: async (raw: Hex) => { raws.push(raw); return keccak256(raw); }, transaction: async () => null,
    code: async (a: string) => (hasCode(a) ? "0x6080604052" : "0x"),
    estimateGas: async (from: string, to: string, value: bigint) => { estimates.push({ from, to, value }); return estimate(); },
    ...over,
  } as unknown as FaucetOptions["reth"];
}

function faucet(over: Partial<FaucetOptions> = {}): Promise<Faucet> {
  const f = createFaucet({
    key: KEY, chainId: 770101, amountWei: COIN, perAddressSeconds: 86400, perIpSeconds: 600, maxPerHour: 100000, batch: 100, queueMax: 5000, stateFile: null, captcha: null,
    reth: reth(), now: () => clock.now, ...over,
  });
  return f.ready().then(() => f);
}
const gases = () => raws.map((r) => parseTransaction(r as Hex).gas);
const answerOf = (a: { body: unknown }) => a.body as { ticket: string; error?: string };

describe("the gas of a payout", () => {
  it("to a recipient with code is reth's estimate for that transfer, times 6/5, and the estimate is asked for the faucet's own transfer of the amount", async () => {
    const f = await faucet();
    const a = await f.request(addr(1), { ip: "1.1.1.1" });
    expect(a.status).toBe(202);
    expect(estimates).toEqual([{ from: FAUCET, to: addr(1), value: COIN }]);
    await f.process();
    expect(gases()).toEqual([(21202n * 6n) / 5n]);
    expect(gases()[0]).toBe(25442n);
  });

  it("to a recipient with no code stays at exactly 21,000, and reth is not asked to estimate", async () => {
    const f = await faucet();
    await f.request(addr(10), { ip: "1.1.1.1" });
    await f.process();
    expect(gases()).toEqual([FAUCET_GAS]);
    expect(FAUCET_GAS).toBe(21000n);
    expect(estimates).toEqual([]);
  });

  it("is each one's own in a batch of both kinds", async () => {
    const f = await faucet();
    await f.request(addr(10), { ip: "1.1.1.1" });
    await f.request(addr(1), { ip: "1.1.1.2" });
    await f.request(addr(11), { ip: "1.1.1.3" });
    await f.process();
    expect(gases()).toEqual([21000n, 25442n, 21000n]);
  });

  it("never goes under 21,000, whatever the estimate says", async () => {
    estimate = async () => 100n;
    const f = await faucet();
    await f.request(addr(1), { ip: "1.1.1.1" });
    await f.process();
    expect(gases()).toEqual([21000n]);
  });

  it("is refused, as an empty faucet is (503, no ticket, nothing sent), when the estimate is above the cap", async () => {
    estimate = async () => FAUCET_GAS_CAP + 1n;
    const f = await faucet();
    const a = await f.request(addr(1), { ip: "1.1.1.1" });
    expect(a.status).toBe(503);
    expect(f.queued()).toBe(0);
    await f.process();
    expect(raws).toEqual([]);
    // At the cap it is paid, at the cap times 6/5.
    estimate = async () => FAUCET_GAS_CAP;
    const b = await f.request(addr(1), { ip: "1.1.1.1" });
    expect(b.status).toBe(202);
    await f.process();
    expect(gases()).toEqual([(FAUCET_GAS_CAP * 6n) / 5n]);
  });

  it("is refused (503, no ticket) when reth answers that the transfer fails, and the address may ask again", async () => {
    const f = await faucet();
    estimate = async () => { throw new RethError('eth_estimateGas: reth answered "execution reverted"', true); };
    const reverted = await f.request(addr(1), { ip: "1.1.1.2" });
    expect(reverted.status).toBe(503);
    expect(f.queued()).toBe(0);
    estimate = async () => 21202n;
    expect((await f.request(addr(1), { ip: "1.1.1.3" })).status).toBe(202);
  });

  it("is read when the batch is made, when reth could not be asked at the request: the request is kept, nothing is sent until reth says, and the gas is kept on the ticket", async () => {
    let up = false;
    const f = await faucet({ reth: reth({ code: async (a: string) => { if (!up) throw new RethError("eth_getCode: cannot reach reth (down)"); return hasCode(a) ? "0x6080" : "0x"; } }) });
    const a = await f.request(addr(1), { ip: "1.1.1.1" }), b = await f.request(addr(10), { ip: "1.1.1.2" });
    expect([a.status, b.status]).toEqual([202, 202]);
    await f.process();
    expect(raws).toEqual([]);
    expect(f.queued()).toBe(2);
    up = true;
    await f.process();
    expect(gases()).toEqual([25442n, 21000n]);
  });

  it("fails a request kept for that, as it cannot be paid, when reth then says so, and its address gets its turn back", async () => {
    let up = false;
    const f = await faucet({ reth: reth({ code: async (a: string) => { if (!up) throw new RethError("down"); return "0x6080" + a.slice(2, 4); } }) });
    const a = await f.request(addr(1), { ip: "1.1.1.1" });
    up = true;
    estimate = async () => FAUCET_GAS_CAP + 1n;
    await f.process();
    expect(raws).toEqual([]);
    expect(f.ticket(answerOf(a).ticket)).toMatchObject({ status: "failed", reason: "The faucet cannot send to this address." });
    expect(f.queued()).toBe(0);
    estimate = async () => 21202n;
    expect((await f.request(addr(1), { ip: "1.1.1.9" })).status).toBe(202);
  });

});

describe("a faucet that holds too little", () => {
  /** reth refuses an estimate from a sender that cannot pay the value: -32003 "EVM error: OutOfFunds". */
  const refuses = () => async (_from: string, _to: string, value: bigint) => {
    if (value > balance) throw new RethError('eth_estimateGas: reth answered "EVM error: OutOfFunds"', true);
    return 21202n;
  };
  it("gives the empty answer (503, reason empty, no ticket) to an address with code, as it does to one without", async () => {
    balance = COIN / 2n;
    const f = await faucet({ reth: reth({ estimateGas: refuses() }) });
    expect(await f.request(addr(10), { ip: "1.1.1.1" })).toMatchObject({ status: 503, body: { error: "The faucet is empty.", reason: "empty" } });
    expect(await f.request(addr(1), { ip: "1.1.1.2" })).toMatchObject({ status: 503, body: { error: "The faucet is empty.", reason: "empty" } });
    expect(f.queued()).toBe(0);
    expect(raws).toEqual([]);
    // Filled, the same address is paid.
    balance = 10n ** 24n;
    clock.now += 6000;
    expect((await f.request(addr(1), { ip: "1.1.1.3" })).status).toBe(202);
  });

  it("the worker fails a request kept with no gas with the ran-out reason, not 'cannot send', and its address gets its turn back", async () => {
    let up = false;
    const f = await faucet({ reth: reth({ code: async (a: string) => { if (!up) throw new RethError("down"); return hasCode(a) ? "0x6080" : "0x"; }, estimateGas: refuses() }) });
    const a = await f.request(addr(1), { ip: "1.1.1.1" });
    expect(a.status).toBe(202);
    up = true;
    balance = COIN / 2n;
    await f.process();
    expect(raws).toEqual([]);
    expect(f.ticket(answerOf(a).ticket)).toMatchObject({ status: "failed", reason: "The faucet ran out of coins before this request was sent." });
    balance = 10n ** 24n;
    clock.now += 6000;
    expect((await f.request(addr(1), { ip: "1.1.1.9" })).status).toBe(202);
  });

  it("a revert of the transfer with a full faucet is still 'cannot send'", async () => {
    const f = await faucet({ reth: reth({ estimateGas: async () => { throw new RethError('eth_estimateGas: reth answered "execution reverted"', true); } }) });
    expect(await f.request(addr(1), { ip: "1.1.1.1" })).toMatchObject({ status: 503, body: { error: "The faucet cannot send to this address." } });
  });
});

describe("the balance check uses the payout's own gas", () => {
  const gp = 10n ** 9n;
  it("a request that the faucet pays at 21,000 but not at its own gas is refused as empty", async () => {
    // Enough for the amount and two times the price of 21,000 gas, not for 25,442.
    balance = COIN + 21000n * gp * 2n + 1n;
    const f = await faucet({ reth: reth({ gasPrice: async () => gp, balance: async () => balance }) });
    const plain = await f.request(addr(10), { ip: "1.1.1.1" });
    expect(plain.status).toBe(202);
    await f.process();
    expect(raws).toHaveLength(1);
    const g = await faucet({ reth: reth({ gasPrice: async () => gp, balance: async () => balance }) });
    const code = await g.request(addr(1), { ip: "1.1.1.2" });
    expect(code).toMatchObject({ status: 503, body: { reason: "empty" } });
    expect(g.queued()).toBe(0);
  });

  it("accepts the code recipient when the balance covers its own gas", async () => {
    balance = COIN + 25442n * gp * 2n;
    const f = await faucet({ reth: reth({ gasPrice: async () => gp, balance: async () => balance }) });
    expect((await f.request(addr(1), { ip: "1.1.1.1" })).status).toBe(202);
  });

  it("counts what is owed to the requests ahead at each one's own gas", async () => {
    // One code recipient ahead takes COIN + 25442 * 2 * gp; a plain one after it needs COIN + 21000 * 2 * gp more.
    balance = 2n * COIN + (25442n + 21000n) * gp * 2n - 1n;
    const f = await faucet({ reth: reth({ gasPrice: async () => gp, balance: async () => balance }) });
    expect((await f.request(addr(1), { ip: "1.1.1.1" })).status).toBe(202);
    expect(await f.request(addr(10), { ip: "1.1.1.2" })).toMatchObject({ status: 503, body: { reason: "empty" } });
    balance += 1n;
    clock.now += 6000; // the balance read is kept a few seconds
    expect((await f.request(addr(10), { ip: "1.1.1.3" })).status).toBe(202);
  });

  it("the batch pays as many from the front as the balance covers at each one's own gas, and fails the rest", async () => {
    const f = await faucet({ reth: reth({ gasPrice: async () => gp, balance: async () => balance }) });
    const a = await f.request(addr(1), { ip: "1.1.1.1" }), b = await f.request(addr(2), { ip: "1.1.1.2" });
    expect([a.status, b.status]).toEqual([202, 202]);
    // Covers the first at 25,442 gas, and the second only at 21,000: it is short.
    balance = 2n * COIN + (25442n + 21000n) * gp * 2n;
    await f.process();
    expect(raws).toHaveLength(1);
    expect(f.ticket(answerOf(b).ticket)).toMatchObject({ status: "failed" });
    expect(f.ticket(answerOf(a).ticket)).toMatchObject({ status: "sent" });
  });
});

describe("the payout's gas on the ticket", () => {
  it("is kept by a file, and a restart pays the gas that was recorded, not a new estimate", async () => {
    dir = mkdtempSync(join(tmpdir(), "faucet-gas-"));
    const stateFile = join(dir, "faucet.json");
    const f = await faucet({ stateFile });
    const a = await f.request(addr(1), { ip: "1.1.1.1" }), b = await f.request(addr(10), { ip: "1.1.1.2" });
    await f.flush();
    await f.close();
    estimate = async () => 99_999n;
    const g = await faucet({ stateFile });
    expect(g.queued()).toBe(2);
    await g.process();
    expect(gases()).toEqual([25442n, 21000n]);
    expect(estimates).toHaveLength(1);
    expect(g.ticket(answerOf(a).ticket)).toMatchObject({ status: "sent" });
    expect(g.ticket(answerOf(b).ticket)).toMatchObject({ status: "sent" });
  });

  it.skipIf(!TEST_URL)("is kept by the database (a column), and a restart pays the gas that was recorded", async () => {
    const mk = () => faucet({ store: databaseFaucetStore(db!.pool, COIN, () => clock.now), clientKeyHash: clientHasher(Buffer.alloc(32, 7)) });
    const f = await mk();
    await f.request(addr(1), { ip: "1.1.1.1" });
    clock.now += 1000;
    await f.request(addr(10), { ip: "1.1.1.2" });
    await f.flush();
    const { rows } = await db!.pool.query<{ address: Buffer; gas: number | null }>("select address, gas from faucet_requests order by address");
    expect(rows.map((r) => r.gas)).toEqual([25442, null]);
    await f.close();
    estimate = async () => 99_999n;
    const g = await mk();
    await g.process();
    expect(gases()).toEqual([25442n, 21000n]);
  });
});
