import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { concat, hashMessage, keccak256, parseTransaction, stringToHex, type Hex } from "viem";
import { generatePrivateKey } from "viem/accounts";
import { runtimeOf, VECTORS } from "../test/direct-account.ts";
import { directAddress, directLevel } from "./direct-account.ts";
import { createFaucet, type Faucet, type FaucetOptions } from "./faucet.ts";
import { clientHasher } from "./faucet-store.ts";
import { RethError } from "./reth.ts";

const COIN = 10n ** 18n;
const QUANTUM = 5n * COIN;
const CHAIN = 770101;
const T0 = Date.UTC(2026, 11, 13, 12, 0, 0);
const KEY = generatePrivateKey();
const SIGNATURE_WORDS = "That signature does not belong to this address. Sign the message with the wallet that holds the address.";
const CHALLENGE_WORDS = "Open the faucet page, connect your wallet and sign the message there.";
const ONE = "0x" + "00".repeat(31) + "01", ZERO = "0x" + "00".repeat(32);
const PRECOMPILE: Record<string, string> = { mldsa65: "0x0000000000000000000000000000000000000013", mldsa87: "0x0000000000000000000000000000000000000014" };
const SIZES: Record<string, { key: number; signature: number }> = { mldsa65: { key: 1952, signature: 3309 }, mldsa87: { key: 2592, signature: 4627 } };
const LEVELS = Object.keys(PRECOMPILE);
const accountOf = (level: string, nth = 0) => VECTORS.accounts.filter((a) => a.level === level)[nth]!;

let clock: { now: number };
let raws: string[];
let calls: { to: string; data: string; at: unknown }[];
/** The one call the chain's precompile answers with word 1: set by the body a test makes. */
let accepted: { to: string; data: string } | null;
let transport: Error | null;
let estimates: { from: string; to: string; value: bigint }[];
let codes: Map<string, string>;
let estimate: bigint;
let clients = 0;

beforeEach(() => {
  clock = { now: T0 };
  raws = [];
  calls = [];
  accepted = null;
  transport = null;
  estimates = [];
  codes = new Map();
  estimate = 21000n;
  for (const m of ["log", "error", "warn", "info"] as const) vi.spyOn(console, m).mockImplementation(() => {});
});
afterEach(() => { vi.restoreAllMocks(); });

const reth = (rpc?: unknown) => ({
  balance: async () => 10n ** 24n, nonce: async () => 0, gasPrice: async () => 1n, priorityFee: async () => 1n,
  sendRaw: async (raw: Hex) => { raws.push(raw); return keccak256(raw); }, transaction: async () => null,
  code: async (a: string) => codes.get(a) ?? "0x",
  estimateGas: async (from: string, to: string, value: bigint) => { estimates.push({ from, to, value }); return estimate; },
  rpc: rpc ?? (async (method: string, params: unknown[]) => {
    const [call, at] = params as [{ to: string; data: string }, unknown];
    if (method !== "eth_call") throw new Error(`unexpected ${method}`);
    calls.push({ ...call, at });
    if (transport) throw transport;
    return accepted && call.to === accepted.to && call.data === accepted.data ? ONE : ZERO;
  }),
}) as unknown as FaucetOptions["reth"];

/** The lookup of made accounts is never to be asked for a direct claim: it throws, and a claim that asked it would be turned away with 503. */
const noLookup: NonNullable<FaucetOptions["quantum"]>["accounts"] = { accountsAmong: async () => { throw new Error("the lookup must not be asked"); } };

async function faucet(over: Partial<FaucetOptions> = {}): Promise<Faucet> {
  const f = createFaucet({
    key: KEY, chainId: CHAIN, amountWei: COIN, perAddressSeconds: 86400, perIpSeconds: 600, maxPerHour: 100000, batch: 100, queueMax: 5000, stateFile: null, captcha: null,
    reth: reth(), now: () => clock.now, clientKeyHash: clientHasher(Buffer.alloc(32, 7)), swapUrl: "https://swap.example/", quantum: { amountWei: QUANTUM, accounts: noLookup }, ...over,
  });
  await f.ready();
  return f;
}

const nextIp = () => `10.1.${Math.floor(++clients / 250)}.${clients % 250}`;
const messageOf = (f: Faucet, to: string, kind = "direct"): string => (f.challenge(to, kind).body as { message: string }).message;
/** A signature-sized filler that depends on the message: the stub chain decides by the call it is given, not by the bytes. */
const filler = (message: string, bytes: number): Hex => {
  let hex = "";
  for (let i = 0; hex.length < bytes * 2; i++) hex += keccak256(stringToHex(`${message}#${i}`)).slice(2);
  return `0x${hex.slice(0, bytes * 2)}`;
};

interface Body { message: string; signature: Hex; level: string; publicKey: Hex }
/** The body of a direct claim for a vector account, made by the faucet's own challenge; the stub chain then accepts exactly the call a faithful faucet makes for it. */
function bodyFor(f: Faucet, a: { level: string; publicKey: Hex; address: string }, over: Partial<Body> = {}): Body {
  const message = messageOf(f, a.address.toLowerCase());
  const signature = filler(message, SIZES[a.level]!.signature);
  accepted = { to: PRECOMPILE[a.level]!, data: concat([a.publicKey, signature, hashMessage(message)]) };
  return { message, signature, level: a.level, publicKey: a.publicKey, ...over };
}
const paid = () => raws.map((r) => { const t = parseTransaction(r as Hex); return { to: t.to, value: t.value, gas: t.gas }; });
const refusal = (status: number, reason: string, error: string) => ({ status, body: { reason, error } });

describe("the challenge for a direct claim", () => {
  it("is the same seven lines, with the kind direct, and is not given while the faucet has no quantum amount", async () => {
    const f = await faucet();
    const m = messageOf(f, accountOf("mldsa65").address.toLowerCase());
    expect(m.split("\n")).toHaveLength(7);
    expect(m.split("\n")[2]).toBe("Kind: direct");
    expect((await faucet({ quantum: null })).challenge(accountOf("mldsa65").address, "direct")).toMatchObject({ status: 400 });
    expect(f.challenge(accountOf("mldsa65").address, "regular").status).toBe(200);
  });
});

describe("a direct claim", () => {
  for (const level of LEVELS) {
    const a = accountOf(level);

    it(`${level}: before the account exists (no code) is paid the quantum amount at 21,000 gas, and the chain is asked once, at the level's precompile, with no lookup of made accounts`, async () => {
      const f = await faucet();
      const answer = await f.claim(bodyFor(f, a), { ip: nextIp() });
      expect(answer).toMatchObject({ status: 202, body: { to: a.address.toLowerCase(), amount: QUANTUM.toString() } });
      expect(calls).toHaveLength(1);
      expect(calls[0]).toMatchObject({ to: PRECOMPILE[level], at: "latest" });
      await f.process();
      expect(paid()).toEqual([{ to: a.address.toLowerCase(), value: QUANTUM, gas: 21000n }]);
      expect(estimates).toEqual([]);
    });

    it(`${level}: after its first send (its real runtime is there) is paid the quantum amount with reth's estimate times 6/5, which is more than the 21,000 that fails on it`, async () => {
      codes.set(a.address.toLowerCase(), runtimeOf(level, a.keyHash));
      estimate = 21000n + BigInt(VECTORS.transferGas);
      const f = await faucet();
      expect(await f.claim(bodyFor(f, a), { ip: nextIp() })).toMatchObject({ status: 202, body: { amount: QUANTUM.toString() } });
      await f.process();
      expect(estimates).toEqual([{ from: f.address, to: a.address.toLowerCase(), value: QUANTUM }]);
      const [p] = paid();
      expect(p).toMatchObject({ to: a.address.toLowerCase(), value: QUANTUM, gas: (estimate * 6n) / 5n });
      expect(p!.gas).toBeGreaterThanOrEqual(21000n + BigInt(VECTORS.transferGas));
    });

    it(`${level}: is refused, with no call to the chain, when the address is another key's, the level is not its own, or the key or the signature has the wrong size`, async () => {
      const f = await faucet();
      const other = accountOf(level, 1), wrong = LEVELS.find((l) => l !== level)!, wrongKey = accountOf(wrong);
      const size = SIZES[level]!;
      const cases: [string, Partial<Body>][] = [
        ["another key", { publicKey: other.publicKey }],
        ["the other level", { level: wrong }],
        ["the other level's key", { publicKey: wrongKey.publicKey }],
        ["a level of no template", { level: "mldsa44" }],
        ["a name every object has", { level: "constructor" }],
        ["no level", { level: undefined }],
        ["a level that is no text", { level: 65 as never }],
        ["no key", { publicKey: undefined }],
        ["a key that is no text", { publicKey: 7 as never }],
        ["a signature one byte short", { signature: ("0x" + "11".repeat(size.signature - 1)) as Hex }],
        ["a signature one byte long", { signature: ("0x" + "11".repeat(size.signature + 1)) as Hex }],
      ];
      for (const [what, over] of cases) {
        expect(await f.claim(bodyFor(f, a, over), { ip: nextIp() }), what).toEqual(refusal(403, "signature", SIGNATURE_WORDS));
      }
      expect(calls).toEqual([]);
      expect(raws).toEqual([]);
    });

    it(`${level}: is refused, with no call to the chain, when the key is no hex or has the wrong size, though the address is the one that key makes and the chain would accept the call`, async () => {
      const f = await faucet();
      const l = directLevel(level)!;
      // The key's own CREATE2 address (of the hash of its text, hex or not), so that only the key's checks can refuse it.
      const keys: [string, string][] = [
        ["a key that is no hex", "0x" + "zz".repeat(l.key)],
        ["a key one byte short", a.publicKey.slice(0, -2)],
        ["a key one byte long", a.publicKey + "00"],
      ];
      for (const [what, key] of keys) {
        const body = bodyFor(f, { level, publicKey: key as Hex, address: directAddress(l, key as Hex) });
        expect(await f.claim(body, { ip: nextIp() }), what).toEqual(refusal(403, "signature", SIGNATURE_WORDS));
      }
      expect(calls).toEqual([]);
      expect(raws).toEqual([]);
    });
  }

  it("is refused when the chain's precompile answers word 0 or anything but word 1, or answers with an error, and says 503 when the chain cannot be asked", async () => {
    const a = accountOf("mldsa65");
    for (const said of [ZERO, "0x", "0x01", "0x" + "00".repeat(31) + "02", "0x" + "01" + "00".repeat(31), null, 1]) {
      const f = await faucet({ reth: reth(async () => said) });
      expect(await f.claim(bodyFor(f, a), { ip: nextIp() }), String(said)).toEqual(refusal(403, "signature", SIGNATURE_WORDS));
    }
    const answered = await faucet({ reth: reth(async () => { throw new RethError("execution reverted", true); }) });
    expect(await answered.claim(bodyFor(answered, a), { ip: nextIp() })).toEqual(refusal(403, "signature", SIGNATURE_WORDS));
    const down = await faucet({ reth: reth(async () => { throw new RethError("connection refused"); }) });
    expect(await down.claim(bodyFor(down, a), { ip: nextIp() })).toMatchObject({ status: 503, headers: { "Retry-After": "5" } });
    const none = await faucet({ reth: { ...(reth() as object), rpc: undefined } as unknown as FaucetOptions["reth"] });
    expect(await none.claim(bodyFor(none, a), { ip: nextIp() })).toMatchObject({ status: 503 });
  });

  it("is refused when the signature is not the one the chain accepts for this message: a signature over another message, or the stub's word 0", async () => {
    const f = await faucet();
    const a = accountOf("mldsa87");
    const body = bodyFor(f, a);
    expect(await f.claim({ ...body, signature: filler("another message", SIZES.mldsa87!.signature) }, { ip: nextIp() })).toEqual(refusal(403, "signature", SIGNATURE_WORDS));
    expect(calls).toHaveLength(1);
  });

  it("uses the message up: the same claim a second time is refused as a challenge, and a message made for the kind quantum or regular is no direct claim", async () => {
    const f = await faucet();
    const a = accountOf("mldsa65");
    const body = bodyFor(f, a);
    expect(await f.claim(body, { ip: nextIp() })).toMatchObject({ status: 202 });
    expect(await f.claim(body, { ip: nextIp() })).toEqual(refusal(403, "challenge", CHALLENGE_WORDS));
    const b = accountOf("mldsa65", 1);
    calls = [];
    const made = await faucet({ quantum: { amountWei: QUANTUM, accounts: { accountsAmong: async () => ({ through: 1, accounts: new Set<string>() }) } } });
    for (const kind of ["quantum", "regular"]) {
      const message = messageOf(made, b.address.toLowerCase(), kind), signature = filler(message, SIZES.mldsa65!.signature);
      // The chain accepts exactly the direct call for this message and key, so only the kind can refuse the claim.
      accepted = { to: PRECOMPILE.mldsa65!, data: concat([b.publicKey, signature, hashMessage(message)]) };
      expect(await made.claim({ message, signature, level: "mldsa65", publicKey: b.publicKey }, { ip: nextIp() }), kind).toMatchObject({ status: 403, body: { reason: "signature" } });
      expect(calls, kind).toEqual([]);
    }
  });

  it("is turned away as a challenge when the faucet has no quantum amount, though the message is its own", async () => {
    const f = await faucet(), off = await faucet({ quantum: null });
    expect(await off.claim(bodyFor(f, accountOf("mldsa65")), { ip: nextIp() })).toEqual(refusal(403, "challenge", CHALLENGE_WORDS));
    expect(calls).toEqual([]);
  });

  it("keeps every other rule: once per address, one claim per client address, and the balance", async () => {
    const f = await faucet();
    const a = accountOf("mldsa65"), b = accountOf("mldsa87");
    expect(await f.claim(bodyFor(f, a), { ip: "10.9.9.9" })).toMatchObject({ status: 202 });
    expect(await f.claim(bodyFor(f, a), { ip: nextIp() })).toMatchObject({ status: 429, body: { reason: "address" } });
    expect(await f.claim(bodyFor(f, b), { ip: "10.9.9.9" })).toMatchObject({ status: 429, body: { reason: "ip" } });
    const once = await faucet({ oncePerAddress: true });
    expect(await once.claim(bodyFor(once, b), { ip: nextIp() })).toMatchObject({ status: 202 });
    expect(await once.claim(bodyFor(once, b), { ip: nextIp() })).toMatchObject({ status: 429, body: { reason: "once" } });
    const empty = await faucet({ reth: { ...(reth() as object), balance: async () => 1n } as unknown as FaucetOptions["reth"] });
    expect(await empty.claim(bodyFor(empty, accountOf("mldsa65", 2)), { ip: nextIp() })).toMatchObject({ status: 503, body: { reason: "empty" } });
  });

  it("sends a signed start of the builder grant back to the page as signature, as it does a quantum message: the grant is for an address an ECDSA key holds", async () => {
    const f = await faucet({ builder: { clientId: "Iv1.testclient", clientSecret: "s", redirectUrl: "https://explorer.example/api/faucet/github/callback", key: Buffer.alloc(32, 7), amountWei: 100n * COIN, perAccountSeconds: 7 * 86400, minAccountAgeDays: 30, maxPerDay: 200 } });
    const body = bodyFor(f, accountOf("mldsa65"));
    expect(await f.builderStartSigned(body.message, body.signature, "1.1.1.1")).toEqual({ location: "/faucet?builder=signature" });
    expect(calls).toEqual([]);
  });
});

describe("the call to the chain's precompile", () => {
  const real = JSON.parse(readFileSync(resolve(import.meta.dirname, "../../guest/mldsa/vectors/mldsa.json"), "utf8")) as { vectors: { addr: string; input: string; output: string }[] };

  for (const level of LEVELS) {
    it(`${level}: has the address and the length of a valid 32-byte-message vector of the precompile's own rules (key, signature, message)`, async () => {
      const f = await faucet();
      const a = accountOf(level);
      await f.claim(bodyFor(f, a), { ip: nextIp() });
      const addr = PRECOMPILE[level]!.slice(-2);
      const valid = real.vectors.filter((v) => v.addr === `0x${addr}` && v.output.endsWith("01") && v.input.length / 2 === SIZES[level]!.key + SIZES[level]!.signature + 32);
      expect(valid.length).toBeGreaterThan(0);
      expect(calls).toHaveLength(1);
      expect(calls[0]!.to).toBe(PRECOMPILE[level]);
      expect((calls[0]!.data.length - 2) / 2).toBe(valid[0]!.input.length / 2);
    });
  }
});

describe("what the faucet says of itself", () => {
  it("says direct claims are on exactly as quantum claims are: on, off with no key, and absent without a quantum amount", async () => {
    const on = await (await faucet()).info();
    expect(on.quantum).toMatchObject({ on: true });
    expect(on.direct).toBe(true);
    const off = await (await faucet({ key: null })).info();
    expect(off.quantum).toMatchObject({ on: false });
    expect(off.direct).toBe(false);
    const none = await (await faucet({ quantum: null })).info();
    expect("direct" in none).toBe(false);
    expect("quantum" in none).toBe(false);
  });
});
