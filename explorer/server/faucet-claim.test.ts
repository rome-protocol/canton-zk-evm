import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { hashMessage, hashTypedData, keccak256, parseTransaction, stringToHex, type Hex } from "viem";
import { generatePrivateKey, privateKeyToAccount, type PrivateKeyAccount } from "viem/accounts";
import { parseAsnCsv } from "./asn.ts";
import { checkRequired, makeDatabase, TEST_URL, type TestDatabase } from "./db/testing.ts";
import { ensurePartitions } from "./db/partitions.ts";
import { createFaucet, FAUCET_GAS_CAP, type Faucet, type FaucetOptions } from "./faucet.ts";
import { RethError } from "./reth.ts";
import { clientHasher, databaseFaucetStore } from "./faucet-store.ts";

checkRequired();

const COIN = 10n ** 18n;
const QUANTUM = 5n * COIN;
const KEY = generatePrivateKey();
const FAUCET = privateKeyToAccount(KEY).address.toLowerCase();
const CHAIN = 770101;
const T0 = Date.UTC(2026, 11, 12, 18, 0, 0);
const DAY = 86400_000;
/** The Quantum Safe account of the vector below, and the ones the fake lookup says the factory made. */
const MADE = "0xceeba37c4636a87f2c853a17b71135352db90748";
const MAGIC = "0x1626ba7e" + "00".repeat(28);
const CHALLENGE_WORDS = "Open the faucet page, connect your wallet and sign the message there.";
const SIGNATURE_WORDS = "That signature does not belong to this address. Sign the message with the wallet that holds the address.";
const MESSAGE = /^Claim test coin from the faucet\nAddress: (0x[0-9a-f]{40})\nKind: (regular|quantum)\nChain ID: 770101\nNonce: ([A-Za-z0-9_-]{22})\nExpires: (\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ)\nCheck: ([A-Za-z0-9_-]{43})$/;

let clock: { now: number };
let db: TestDatabase | undefined;
let faucets: Faucet[];
let raws: string[];
let calls: { to: string; data: string; at: unknown }[];
let verdict: (call: { to: string; data: string }) => unknown;
let clients = 0;
let verifies: number;

beforeEach(() => {
  clock = { now: T0 };
  faucets = [];
  raws = [];
  calls = [];
  verifies = 0;
  verdict = () => MAGIC;
  for (const m of ["log", "error", "warn", "info"] as const) vi.spyOn(console, m).mockImplementation(() => {});
});
afterEach(async () => { await Promise.all(faucets.map((f) => f.flush())); vi.restoreAllMocks(); await db?.drop(); db = undefined; });

const reth = (over: Record<string, unknown> = {}) => ({
  balance: async () => 10n ** 24n, nonce: async () => 0, gasPrice: async () => 1n, priorityFee: async () => 1n,
  sendRaw: async (raw: Hex) => { raws.push(raw); return keccak256(raw); }, transaction: async () => null,
  rpc: async (method: string, params: unknown[]) => {
    const [call, at] = params as [{ to: string; data: string }, unknown];
    if (method !== "eth_call") throw new Error(`unexpected ${method}`);
    calls.push({ ...call, at });
    const said = verdict(call);
    if (said instanceof Error) throw said;
    return said;
  },
  ...over,
}) as unknown as FaucetOptions["reth"];
const quantumLookup = (made: string[] = [MADE]): NonNullable<FaucetOptions["quantum"]>["accounts"] => ({ accountsAmong: async (a) => ({ through: 1, accounts: new Set(a.filter((x) => made.includes(x))) }) });
const captcha = { secret: "s", verifyUrl: "https://check.example/verify", scriptUrl: "https://check.example/api.js", siteKey: "k", widgetClass: "c" };
const checker = (success = true): typeof fetch => (async (_url, init) => { verifies++; return new Response(JSON.stringify({ success, cdata: new URLSearchParams(String(init?.body)).get("response")?.replace(/^tok-/, "") })); }) as typeof fetch;

async function faucet(over: Partial<FaucetOptions> = {}): Promise<Faucet> {
  const f = createFaucet({
    key: KEY, chainId: CHAIN, amountWei: COIN, perAddressSeconds: 86400, perIpSeconds: 600, maxPerHour: 100000, batch: 100, queueMax: 5000, stateFile: null, captcha: null,
    reth: reth(), now: () => clock.now, clientKeyHash: clientHasher(Buffer.alloc(32, 7)), swapUrl: "https://swap.example/", quantum: { amountWei: QUANTUM, accounts: quantumLookup() }, ...over,
  });
  await f.ready();
  faucets.push(f);
  return f;
}
const withDatabase = async (over: Partial<FaucetOptions> = {}): Promise<Faucet> => faucet({ store: databaseFaucetStore(db!.pool, COIN, () => clock.now), ...over });

/** A person with a wallet: a key made for the test, never a fixed one. */
const person = (): PrivateKeyAccount => privateKeyToAccount(generatePrivateKey());
const nextIp = () => `10.0.${Math.floor(++clients / 250)}.${clients % 250}`;
const messageOf = (f: Faucet, to: string, kind = "regular"): string => (f.challenge(to, kind).body as { message: string }).message;
/** The body of a claim a wallet makes: the message the faucet issued for the address, and the wallet's personal_sign of it. */
const signed = async (f: Faucet, who: PrivateKeyAccount) => { const message = messageOf(f, who.address); return { message, signature: await who.signMessage({ message }) }; };
const claimAs = async (f: Faucet, who: PrivateKeyAccount, caller: { ip?: string; captcha?: unknown; pagePass?: unknown } = { ip: nextIp() }) => f.claim(await signed(f, who), caller);
const quantumBody = (f: Faucet, account = MADE) => ({ message: messageOf(f, account, "quantum"), signature: "0x" + "00".repeat(20) + "ab".repeat(3309) });
const paid = () => raws.map((r) => { const t = parseTransaction(r as Hex); return { to: t.to, value: t.value, gas: t.gas }; });
const refusal = (status: number, reason: string, error?: string) => ({ status, body: { reason, ...(error ? { error } : {}) } });

describe("the challenge", () => {
  it("is a message of exactly seven lines for the address and the kind, with a check that only this faucet can make", async () => {
    const f = await faucet();
    const a = f.challenge("0x" + "AB".repeat(20), "regular");
    expect(a.status).toBe(200);
    const m = MESSAGE.exec((a.body as { message: string }).message);
    expect(m).not.toBeNull();
    expect(m![1]).toBe("0x" + "ab".repeat(20));
    expect(m![4]).toBe("2026-12-12T18:05:00Z");
    expect((a.body as { message: string }).message.split("\n")).toHaveLength(7);
    expect(f.challenge(MADE, "quantum").body).toMatchObject({ message: expect.stringContaining("\nKind: quantum\n") });
    const other = await faucet({ key: generatePrivateKey() });
    const mine = await signed(f, person());
    // Another faucet's check is not this one's: the claim that carries it is refused as a challenge.
    expect(await other.claim(mine, { ip: nextIp() })).toEqual({ status: 403, body: { error: CHALLENGE_WORDS, reason: "challenge" } });
  });

  it("is different each time, and says 400 for a bad address or kind, and 503 while the faucet is off", async () => {
    const f = await faucet();
    expect(messageOf(f, MADE)).not.toBe(messageOf(f, MADE));
    for (const [to, kind] of [["0x12", "regular"], [undefined, "regular"], [7, "regular"], [MADE, "other"], [MADE, undefined], [MADE, "REGULAR"]] as const) {
      expect(f.challenge(to, kind), `${String(to)} ${String(kind)}`).toMatchObject({ status: 400 });
    }
    expect(f.challenge(MADE, "quantum").status).toBe(200);
    expect(f.challenge(MADE, "regular").status).toBe(200);
    expect((await faucet({ key: null })).challenge(MADE, "regular")).toEqual({ status: 503, body: { error: "The faucet is off." } });
  });

  it("says 400 for the kind quantum while the faucet has no quantum amount", async () => {
    const f = await faucet({ quantum: null });
    expect(f.challenge(MADE, "quantum")).toMatchObject({ status: 400 });
    expect(f.challenge(MADE, "regular").status).toBe(200);
  });

  it("is refused as a challenge when the address, the kind, the chain, the expiry or the check is changed", async () => {
    const f = await faucet();
    const who = person();
    const message = messageOf(f, who.address);
    const lines = message.split("\n");
    const change = (i: number, to: string) => lines.map((l, j) => (j === i ? to : l)).join("\n");
    const other = person().address.toLowerCase();
    const changed = [
      change(1, `Address: ${other}`), change(2, "Kind: quantum"), change(3, "Chain ID: 1"), change(3, "Chain ID: 0770101"), change(5, "Expires: 2026-12-12T19:00:00Z"),
      change(6, "Check: " + "A".repeat(43)), change(6, lines[6]!.replace(/.$/, (c) => (c === "A" ? "B" : "A"))), message + "\n", message.slice(0, -1), lines.slice(0, 6).join("\n"), message.toUpperCase(),
    ];
    for (const m of changed) {
      expect(await f.claim({ message: m, signature: await who.signMessage({ message: m }) }, { ip: nextIp() }), m).toEqual({ status: 403, body: { error: CHALLENGE_WORDS, reason: "challenge" } });
    }
    expect(f.queued()).toBe(0);
    // The message itself was never used up by those, and goes through.
    expect(await f.claim({ message, signature: await who.signMessage({ message }) }, { ip: nextIp() })).toMatchObject({ status: 202 });
  });

  it("is refused at its expiry and good one second before, and the kind quantum is refused when the faucet has none", async () => {
    const f = await faucet();
    const a = person(), b = person();
    const early = await signed(f, a), late = await signed(f, b);
    clock.now = T0 + 299_000;
    expect(await f.claim(early, { ip: nextIp() })).toMatchObject({ status: 202 });
    clock.now = T0 + 300_000;
    expect(await f.claim(late, { ip: nextIp() })).toEqual({ status: 403, body: { error: CHALLENGE_WORDS, reason: "challenge" } });
    const off = await faucet({ quantum: null });
    const m = messageOf(f, MADE, "quantum");
    expect(await off.claim({ message: m, signature: "0x" + "00".repeat(64) }, { ip: nextIp() })).toMatchObject({ status: 403, body: { reason: "challenge" } });
  });

  it("is used up by the first claim that carries it, whatever the outcome: a second use is refused as a challenge", async () => {
    const f = await faucet();
    const who = person(), other = person();
    const message = messageOf(f, who.address);
    // A bad signature first: refused, and the message is spent.
    expect(await f.claim({ message, signature: await other.signMessage({ message }) }, { ip: nextIp() })).toMatchObject({ status: 403, body: { reason: "signature" } });
    expect(await f.claim({ message, signature: await who.signMessage({ message }) }, { ip: nextIp() })).toEqual({ status: 403, body: { error: CHALLENGE_WORDS, reason: "challenge" } });
    expect(f.queued()).toBe(0);
    // A good one, used twice: the second is refused too.
    const ok = await signed(f, who);
    expect(await f.claim(ok, { ip: nextIp() })).toMatchObject({ status: 202 });
    expect(await f.claim(ok, { ip: nextIp() })).toMatchObject({ status: 403, body: { reason: "challenge" } });
    // And one a limit turned away is spent as well.
    const again = await signed(f, who);
    expect(await f.claim(again, { ip: nextIp() })).toMatchObject({ status: 429, body: { reason: "address" } });
    expect(await f.claim(again, { ip: nextIp() })).toMatchObject({ status: 403, body: { reason: "challenge" } });
  });

  it("is used up by a claim whose signature is not hex, and kept by a claim that has no signature at all", async () => {
    const f = await faucet();
    const who = person();
    const kept = messageOf(f, who.address);
    for (const signature of [undefined, null, 7]) expect(await f.claim({ message: kept, signature }, { ip: nextIp() })).toEqual({ status: 403, body: { error: CHALLENGE_WORDS, reason: "challenge" } });
    expect(await f.claim({ message: kept, signature: await who.signMessage({ message: kept }) }, { ip: nextIp() })).toMatchObject({ status: 202 });
    for (const signature of ["", "0x", "0xzz", "abcd", "0x123"]) {
      const message = messageOf(f, who.address);
      expect(await f.claim({ message, signature }, { ip: nextIp() }), String(signature)).toMatchObject({ status: 403, body: { reason: "signature" } });
      expect(await f.claim({ message, signature: await who.signMessage({ message }) }, { ip: nextIp() })).toMatchObject({ status: 403, body: { reason: "challenge" } });
    }
  });

  it("is used up once across two instances on the database, and kept across a restart", async () => {
    if (!TEST_URL) return;
    db = await makeDatabase(true);
    const a = await withDatabase(), b = await withDatabase();
    const who = person();
    const body = await signed(a, who);
    const out = await Promise.all([a.claim(body, { ip: nextIp() }), b.claim(body, { ip: nextIp() })]);
    expect(out.filter((x) => x.status === 202)).toHaveLength(1);
    expect(out.filter((x) => (x.body as { reason?: string }).reason === "challenge")).toHaveLength(1);
    const restarted = await withDatabase();
    expect(await restarted.claim(body, { ip: nextIp() })).toMatchObject({ status: 403, body: { reason: "challenge" } });
  });

  it("is used up once on one instance, and kept in the state file only until its expiry", async () => {
    const dir = mkdtempSync(join(tmpdir(), "faucet-claim-"));
    try {
      const file = join(dir, "faucet.json");
      const f = await faucet({ stateFile: file });
      const body = await signed(f, person());
      const out = await Promise.all([1, 2, 3, 4].map(() => f.claim(body, { ip: nextIp() })));
      expect(out.filter((x) => x.status === 202)).toHaveLength(1);
      expect(out.filter((x) => (x.body as { reason?: string }).reason === "challenge")).toHaveLength(3);
      await f.flush();
      const nonce = /Nonce: (\S+)/.exec(body.message)![1]!;
      expect((JSON.parse(readFileSync(file, "utf8")) as { pagePasses: [string, number][] }).pagePasses.map(([id]) => id)).toContain(nonce);
      // Past its expiry (and the minute between prunes) the next claim forgets it: a message that old is refused by its expiry anyway.
      clock.now += 300_000 + 61_000;
      expect(await claimAs(f, person())).toMatchObject({ status: 202 });
      await f.flush();
      expect((JSON.parse(readFileSync(file, "utf8")) as { pagePasses: [string, number][] }).pagePasses.map(([id]) => id)).not.toContain(nonce);
      expect(await f.claim(body, { ip: nextIp() })).toMatchObject({ status: 403, body: { reason: "challenge" } });
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("says 503 with a wait of 5 seconds when the store cannot save the use, and then takes the same message when it can", async () => {
    if (!TEST_URL) return;
    db = await makeDatabase(true);
    const real = databaseFaucetStore(db.pool, COIN, () => clock.now);
    let fail = true;
    const f = await faucet({ store: { ...real, usePass: async (p, e) => { if (fail) throw new Error("the database is down"); return real.usePass!(p, e); } } });
    const body = await signed(f, person());
    expect(await f.claim(body, { ip: nextIp() })).toMatchObject({ status: 503, headers: { "Retry-After": "5" } });
    fail = false;
    expect(await f.claim(body, { ip: nextIp() })).toMatchObject({ status: 202 });
  });

  it("is not counted in the refusal log: the new reasons have no column", async () => {
    if (!TEST_URL) return;
    db = await makeDatabase(true);
    const f = await withDatabase();
    const who = person();
    await f.claim({ message: "nonsense", signature: "0x00" }, { ip: nextIp() });
    const body = await signed(f, who);
    await f.claim({ message: body.message, signature: await person().signMessage({ message: body.message }) }, { ip: nextIp() });
    await f.flush();
    expect((await db.pool.query("select reason from faucet_refusals")).rows).toEqual([]);
  });
});

describe("a regular claim", () => {
  it("is paid the faucet's amount when the address's own wallet signed the message", async () => {
    const f = await faucet();
    const who = person();
    const a = await claimAs(f, who);
    expect(a).toMatchObject({ status: 202, body: { to: who.address.toLowerCase(), amount: COIN.toString() } });
    await f.process();
    expect(paid()).toEqual([{ to: who.address.toLowerCase(), value: COIN, gas: 21000n }]);
    expect(calls).toEqual([]);
  });

  it("refuses a signature of another key, a malformed one, and one for another address's message", async () => {
    const f = await faucet();
    const who = person(), other = person();
    const others = await other.signMessage({ message: messageOf(f, other.address) });
    const refused: ((m: string) => Promise<string>)[] = [
      (m) => other.signMessage({ message: m }),
      async () => "0x" + "00".repeat(65),
      async () => "0x" + "11".repeat(64),
      async (m) => (await who.signMessage({ message: m })).slice(0, -2),
      async (m) => { const good = await who.signMessage({ message: m }); return good.slice(0, 10) + (good[10] === "a" ? "b" : "a") + good.slice(11); },
      async () => others,
    ];
    for (const make of refused) {
      const m = messageOf(f, who.address);
      const signature = await make(m);
      expect(await f.claim({ message: m, signature }, { ip: nextIp() }), signature).toEqual({ status: 403, body: { error: SIGNATURE_WORDS, reason: "signature" } });
    }
    expect(f.queued()).toBe(0);
    // The signature of an EOA key over the message of a Quantum Safe account is no proof either.
    const q = messageOf(f, MADE, "quantum");
    verdict = () => "0xffffffff" + "00".repeat(28);
    expect(await f.claim({ message: q, signature: await who.signMessage({ message: q }) }, { ip: nextIp() })).toMatchObject({ status: 403, body: { reason: "signature" } });
  });

  it("does not take a signature over the message of another address, even from a wallet that holds both", async () => {
    const f = await faucet();
    const who = person();
    const message = messageOf(f, MADE);
    expect(await f.claim({ message, signature: await who.signMessage({ message }) }, { ip: nextIp() })).toMatchObject({ status: 403, body: { reason: "signature" } });
  });

  it("is refused with no signature and with no message: the typed address alone gets nothing", async () => {
    const f = await faucet();
    const who = person();
    for (const body of [undefined, null, "text", 7, [], {}, { address: who.address }, { message: messageOf(f, who.address) }, { signature: "0x00" }]) {
      expect(await f.claim(body, { ip: nextIp() }), JSON.stringify(body)).toEqual({ status: 403, body: { error: CHALLENGE_WORDS, reason: "challenge" } });
    }
    expect(f.queued()).toBe(0);
  });

  it("answers 503 while the faucet is off, before anything else", async () => {
    const f = await faucet({ key: null });
    expect(await f.claim({ address: MADE }, { ip: nextIp() })).toEqual({ status: 503, body: { error: "The faucet is off." } });
  });
});

describe("a quantum claim", () => {
  it("is paid the quantum amount when the account's own check answers the magic value, and the call is exactly isValidSignature(hash, signature) at the newest block", async () => {
    const f = await faucet({ reth: reth({ code: async (a: string) => (a === MADE ? "0x6080604052" : "0x"), estimateGas: async () => 21202n }) });
    const body = quantumBody(f);
    expect(await f.claim(body, { ip: nextIp() })).toMatchObject({ status: 202, body: { to: MADE, amount: QUANTUM.toString() } });
    const sig = body.signature.slice(2);
    const padded = sig + "00".repeat((32 - ((sig.length / 2) % 32)) % 32);
    const expected = "0x1626ba7e" + hashMessage(body.message).slice(2) + (0x40).toString(16).padStart(64, "0") + (sig.length / 2).toString(16).padStart(64, "0") + padded;
    expect(calls).toEqual([{ to: MADE, data: expected, at: "latest" }]);
    await f.process();
    expect(paid()).toEqual([{ to: MADE, value: QUANTUM, gas: 25442n }]);
  });

  it("is refused as a signature when the account answers anything but the magic value, or reverts", async () => {
    const f = await faucet();
    const answers: unknown[] = ["0xffffffff" + "00".repeat(28), "0xffffffff", "0x", "0x1626ba7e", "0x1626ba7e" + "00".repeat(29), null, 7, "0x1626ba7f" + "00".repeat(28), new RethError("eth_call: reth answered \"execution reverted\"", true)];
    for (const said of answers) {
      verdict = () => said;
      expect(await f.claim(quantumBody(f), { ip: nextIp() }), String(said)).toEqual({ status: 403, body: { error: SIGNATURE_WORDS, reason: "signature" } });
    }
    expect(f.queued()).toBe(0);
    expect(calls).toHaveLength(answers.length);
  });

  it("is refused as a signature, with no call to reth, when the signature is not hex, has an odd length, has no 0x, or is empty", async () => {
    const f = await faucet();
    const good = quantumBody(f).signature;
    for (const signature of ["0x" + "zz".repeat(3329), good.slice(0, -1), good.slice(2), "", "0x"]) {
      expect(await f.claim({ message: messageOf(f, MADE, "quantum"), signature }, { ip: nextIp() }), signature.slice(0, 8)).toEqual({ status: 403, body: { error: SIGNATURE_WORDS, reason: "signature" } });
    }
    expect(calls).toEqual([]);
    expect(f.queued()).toBe(0);
  });

  it("is refused as a signature, with no call to reth, for an address that is not a Quantum Safe account", async () => {
    const f = await faucet();
    const stranger = "0x" + "12".repeat(20);
    expect(await f.claim(quantumBody(f, stranger), { ip: nextIp() })).toMatchObject({ status: 403, body: { reason: "signature" } });
    expect(calls).toEqual([]);
  });

  it("is refused for a regular wallet's address that signs as a quantum account, and a regular claim for a quantum account address is no proof", async () => {
    const f = await faucet();
    const m = messageOf(f, MADE, "regular");
    // An account has no key to sign the regular message with: any ECDSA signature recovers to another address.
    expect(await f.claim({ message: m, signature: await person().signMessage({ message: m }) }, { ip: nextIp() })).toMatchObject({ status: 403, body: { reason: "signature" } });
    expect(calls).toEqual([]);
  });

  it("answers 503 with a wait of 5 seconds when reth cannot answer, or the lookup cannot, and takes a fresh message after", async () => {
    const f = await faucet();
    verdict = () => new RethError("eth_call: cannot reach reth (down)");
    expect(await f.claim(quantumBody(f), { ip: nextIp() })).toMatchObject({ status: 503, headers: { "Retry-After": "5" } });
    verdict = () => MAGIC;
    expect(await f.claim(quantumBody(f), { ip: nextIp() })).toMatchObject({ status: 202 });
    const broken = await faucet({ quantum: { amountWei: QUANTUM, accounts: { accountsAmong: async () => { throw new Error("database down"); } } } });
    expect(await broken.claim(quantumBody(broken), { ip: nextIp() })).toMatchObject({ status: 503, headers: { "Retry-After": "5" } });
    const noRpc = await faucet({ reth: reth({ rpc: undefined }) });
    expect(await noRpc.claim(quantumBody(noRpc), { ip: nextIp() })).toMatchObject({ status: 503 });
  });

  it("is not a way to ask reth more than once for one message: junk with a spent message makes no call", async () => {
    const f = await faucet();
    const body = quantumBody(f);
    verdict = () => "0xffffffff";
    await f.claim(body, { ip: nextIp() });
    for (let i = 0; i < 5; i++) expect(await f.claim(body, { ip: nextIp() })).toMatchObject({ status: 403, body: { reason: "challenge" } });
    expect(calls).toHaveLength(1);
  });

  it("is the vector the Swap signs: the hash is the EIP-191 hash of the message, and the digest is the account's ERC-7739 PersonalSign digest", () => {
    const message = ["Claim test coin from the faucet", `Address: ${MADE}`, "Kind: quantum", "Chain ID: 770101", "Nonce: AAAAAAAAAAAAAAAAAAAAAA", "Expires: 2026-12-12T18:00:00Z", `Check: ${"A".repeat(43)}`].join("\n");
    expect(message.length).toBe(225);
    const hash = hashMessage(message);
    expect(hash).toBe("0xc7a9f0e500daf35bf4dd9ec17a5815b1d0a712123e2d898eb56661339638e772");
    const prefixed = stringToHex(`\x19Ethereum Signed Message:\n${message.length}${message}`);
    expect(keccak256(prefixed)).toBe(hash);
    const digest = hashTypedData({
      domain: { name: "Nexus", version: "1.2.0", chainId: 770101, verifyingContract: MADE },
      types: { PersonalSign: [{ name: "prefixed", type: "bytes" }] }, primaryType: "PersonalSign", message: { prefixed },
    });
    expect(digest).toBe("0xb0e9046ec4699753d6c09ed04f6b23330893a04f10e008bc3353e4de32692221");
  });
});

/** Every limit an existing test drives through `request` has a twin here, through a signed claim: the same refusal, with the same reason. */
describe("every limit holds for a signed claim", () => {
  it("once per address: the same wallet's second claim is refused, with the Swap's link and no wait", async () => {
    const f = await faucet({ oncePerAddress: true });
    const who = person();
    expect(await claimAs(f, who)).toMatchObject({ status: 202 });
    expect(await claimAs(f, who)).toEqual({ status: 429, body: { error: "This address already got its tROME from the faucet. Get more on the Swap.", reason: "once", swapUrl: "https://swap.example/" } });
  });

  it("once per address, with the indexer's check on the database: a transfer from the faucet's wallet to the address refuses it", async () => {
    if (!TEST_URL) return;
    db = await makeDatabase(true);
    await ensurePartitions(db.pool, { head: 0 });
    const f = await withDatabase({ oncePerAddress: true });
    const who = person();
    await db.pool.query(
      `insert into transactions (block_number, tx_index, hash, type, from_address, to_address, nonce, value, gas_limit, effective_gas_price, gas_used, cumulative_gas_used, status, input, log_count)
       values (1, 0, $1, 2, $2, $3, 0, $4, 21000, 1, 21000, 21000, 1, ''::bytea, 0)`,
      [Buffer.alloc(32, 9), Buffer.from(FAUCET.slice(2), "hex"), Buffer.from(who.address.slice(2), "hex"), COIN.toString()],
    );
    expect(await claimAs(f, who)).toMatchObject({ status: 429, body: { reason: "once" } });
    expect(f.queued()).toBe(0);
    expect(await claimAs(f, person())).toMatchObject({ status: 202 });
  });

  it("per address in the window: refused with the wait, and let in after it", async () => {
    const f = await faucet();
    const who = person();
    expect(await claimAs(f, who)).toMatchObject({ status: 202 });
    expect(await claimAs(f, who)).toMatchObject({ status: 429, body: { reason: "address" }, headers: { "Retry-After": "86400" } });
    clock.now += DAY;
    expect(await claimAs(f, who)).toMatchObject({ status: 202 });
  });

  it("per client address: a second wallet from the same client is refused", async () => {
    const f = await faucet();
    const ip = "9.9.9.9";
    expect(await claimAs(f, person(), { ip })).toMatchObject({ status: 202 });
    expect(await claimAs(f, person(), { ip })).toMatchObject({ status: 429, body: { reason: "ip" }, headers: { "Retry-After": "600" } });
  });

  it("per IPv6 /48: the third /64 of one /48 is refused as a client limit (the setting is 2), though each /64 asked once", async () => {
    const f = await faucet({ perNetMax: 2 });
    const ip = (n: number) => `2001:db8:1:${n.toString(16)}::1`;
    expect(await claimAs(f, person(), { ip: ip(1) })).toMatchObject({ status: 202 });
    expect(await claimAs(f, person(), { ip: ip(2) })).toMatchObject({ status: 202 });
    expect(await claimAs(f, person(), { ip: ip(3) })).toMatchObject({ status: 429, body: { reason: "net" } });
  });

  it("hourly cap, for everyone together: refused, and let in the next hour", async () => {
    const f = await faucet({ maxPerHour: 2 });
    expect(await claimAs(f, person())).toMatchObject({ status: 202 });
    expect(await claimAs(f, person())).toMatchObject({ status: 202 });
    expect(await claimAs(f, person())).toMatchObject({ status: 429, body: { reason: "hour" } });
    clock.now += 3600_000;
    expect(await claimAs(f, person())).toMatchObject({ status: 202 });
  });

  describe("by network", () => {
    const NETS = parseAsnCsv(["1.0.0.0,1.0.0.255,64500,One", "2.0.0.0,2.0.0.255,64501,Two"].join("\n"), "FAUCET_ASN_DATA test", { ms: T0 });
    const network = (blocked: number[], perHour = 0): NonNullable<FaucetOptions["network"]> => ({ asnOf: (ip) => NETS.lookup(ip), blocked: new Set(blocked), perHour });

    it("a blocked network gets nothing, and a network with no block is paid", async () => {
      const f = await faucet({ network: network([64500]) });
      const who = person();
      expect(await claimAs(f, who, { ip: "1.0.0.7" })).toMatchObject({ status: 403, body: { reason: "network-blocked", error: "The faucet is not available from your network." } });
      expect(await claimAs(f, person(), { ip: "2.0.0.7" })).toMatchObject({ status: 202 });
    });

    it("a network's hourly share is held", async () => {
      const f = await faucet({ network: network([], 1) });
      expect(await claimAs(f, person(), { ip: "1.0.0.1" })).toMatchObject({ status: 202 });
      expect(await claimAs(f, person(), { ip: "1.0.0.2" })).toMatchObject({ status: 429, body: { reason: "network-hour", error: "Your network has had its share of the faucet this hour. Try again later." } });
      expect(await claimAs(f, person(), { ip: "2.0.0.2" })).toMatchObject({ status: 202 });
    });
  });

  describe("the human check", () => {
    it("a claim with no token is refused as captcha, asks the verifier for nothing, and is counted as a failed check until the client is turned away", async () => {
      const f = await faucet({ captcha, fetch: checker() });
      const ip = "7.7.7.7";
      for (let i = 0; i < 5; i++) expect(await claimAs(f, person(), { ip }), String(i)).toMatchObject({ status: 403, body: { reason: "captcha", error: "Complete the human check first." } });
      expect(await claimAs(f, person(), { ip, captcha: "tok-x" })).toMatchObject({ status: 429, body: { reason: "checks" } });
      expect(verifies).toBe(0);
    });

    it("a token the check does not pass is refused as captcha, and a token it passes is paid", async () => {
      const bad = await faucet({ captcha, fetch: checker(false) });
      expect(await claimAs(bad, person(), { ip: nextIp(), captcha: "tok-x" })).toMatchObject({ status: 403, body: { reason: "captcha", error: "The human check did not pass. Reload the page and try again." } });
      const good = await faucet({ captcha, fetch: checker() });
      expect(await claimAs(good, person(), { ip: nextIp(), captcha: "tok-x" })).toMatchObject({ status: 202 });
    });

    it("a claim with no page pass, or a used one, is refused as page-pass; one with a pass is paid once", async () => {
      const f = await faucet({ captcha, fetch: checker(), pagePass: true });
      expect(await claimAs(f, person(), { ip: nextIp(), captcha: "tok-x" })).toEqual({ status: 403, body: { error: "Open the faucet page and try again.", reason: "page-pass" } });
      const visit = f.pagePass()!;
      expect(await claimAs(f, person(), { ip: nextIp(), captcha: `tok-${visit}`, pagePass: visit })).toMatchObject({ status: 202 });
      expect(await claimAs(f, person(), { ip: nextIp(), captcha: `tok-${visit}`, pagePass: visit })).toMatchObject({ status: 403, body: { reason: "page-pass" } });
    });
  });

  it("a full line: refused with 503 and the reason queue", async () => {
    const f = await faucet({ queueMax: 1 });
    expect(await claimAs(f, person())).toMatchObject({ status: 202 });
    expect(await claimAs(f, person())).toMatchObject({ status: 503, body: { reason: "queue" } });
  });

  it("an empty faucet: refused with 503 and the reason empty", async () => {
    const f = await faucet({ reth: reth({ balance: async () => 1n }) });
    const who = person();
    expect(await claimAs(f, who)).toEqual({ status: 503, body: { error: "The faucet is empty.", reason: "empty" } });
    expect(f.queued()).toBe(0);
  });

  it("a recipient with code is paid the gas reth estimates, times 6/5, and one whose estimate is over the cap is refused", async () => {
    const who = person();
    const code = async (a: string) => (a === who.address.toLowerCase() ? "0x6080" : "0x");
    const f = await faucet({ reth: reth({ code, estimateGas: async () => 30000n }) });
    // The signer holds code (an EIP-7702 delegated account does): its payout takes the estimated gas.
    expect(await claimAs(f, who)).toMatchObject({ status: 202 });
    await f.process();
    expect(paid()).toEqual([{ to: who.address.toLowerCase(), value: COIN, gas: 36000n }]);
    const high = await faucet({ reth: reth({ code, estimateGas: async () => FAUCET_GAS_CAP + 1n }) });
    expect(await claimAs(high, who)).toEqual({ status: 503, body: { error: "The faucet cannot send to this address." } });
  });
});
