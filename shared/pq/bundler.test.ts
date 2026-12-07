import { describe, expect, it } from "vitest";
import type { FetchLike } from "./chain.ts";
import { BundlerError, makeBundler, plainBundlerMessage, revertWords, toBundlerOp } from "./bundler.ts";
import { ENTRY_POINT, FACTORY } from "./ostia.ts";
import { initCodeFor, type UserOp } from "./userop.ts";

const HASH = `0x${"ab".repeat(32)}` as const;
const TX = `0x${"cd".repeat(32)}`;
const op = (initCode: `0x${string}` = "0x"): UserOp => ({
  sender: "0x501C4f5E72CFaf9302c95C2530a695dFEd1514cD", nonce: "0x0", initCode, callData: "0x1234", callGasLimit: "0x30d40", verificationGasLimit: "0x927c0", preVerificationGas: "0x249f0",
  maxFeePerGas: "0x10", maxPriorityFeePerGas: "0x8", paymasterAndData: "0x", signature: "0xaabb",
});

function server(handler: (method: string, params: unknown[]) => { result?: unknown; error?: { code: number; message: string }; status?: number }) {
  const seen: { url: string; method: string; params: unknown[] }[] = [];
  const fetch: FetchLike = async (url, init) => {
    const body = JSON.parse(init.body) as { id: number; method: string; params: unknown[] };
    seen.push({ url, method: body.method, params: body.params });
    const r = handler(body.method, body.params);
    return { ok: (r.status ?? 200) < 400, status: r.status ?? 200, json: async () => ({ jsonrpc: "2.0", id: body.id, ...(r.error ? { error: r.error } : { result: r.result }) }) };
  };
  return { fetch, seen };
}

describe("the operation as the bundler takes it (v0.7+ fields)", () => {
  it("leaves out the factory fields when there is no init code, and no paymaster fields at all", () => {
    const j = toBundlerOp(op());
    expect(j).toEqual({ sender: op().sender, nonce: "0x0", callData: "0x1234", callGasLimit: "0x30d40", verificationGasLimit: "0x927c0", preVerificationGas: "0x249f0", maxFeePerGas: "0x10", maxPriorityFeePerGas: "0x8", signature: "0xaabb" });
  });
  it("splits the init code into factory (20 bytes) and factoryData", () => {
    const code = initCodeFor(FACTORY, "0xabcd");
    const j = toBundlerOp(op(code));
    expect(j.factory!.toLowerCase()).toBe(FACTORY);
    expect(`${j.factory}${j.factoryData!.slice(2)}`.toLowerCase()).toBe(code);
    expect("initCode" in j).toBe(false);
  });
  it("refuses a paymaster", () => {
    expect(() => toBundlerOp({ ...op(), paymasterAndData: "0x01" })).toThrow(/paymaster/);
  });
});

describe("the bundler client", () => {
  it("sends eth_sendUserOperation with the entry point and gives the operation hash", async () => {
    const s = server(() => ({ result: HASH }));
    const b = makeBundler({ url: "http://b.test/bundler", fetch: s.fetch });
    expect(await b.send(op(), ENTRY_POINT)).toBe(HASH);
    expect(s.seen).toEqual([{ url: "http://b.test/bundler", method: "eth_sendUserOperation", params: [toBundlerOp(op()), ENTRY_POINT] }]);
  });

  it("reads a receipt: null while it is not in a block, then the transaction hash and success", async () => {
    let n = 0;
    const s = server(() => ({ result: n++ === 0 ? null : { success: true, reason: "", actualGasCost: "0x10", receipt: { transactionHash: TX } } }));
    const b = makeBundler({ url: "http://b", fetch: s.fetch });
    expect(await b.receipt(HASH)).toBeNull();
    expect(await b.receipt(HASH)).toEqual({ userOpHash: HASH, success: true, reason: "", transactionHash: TX, actualGasCost: 16n });
  });

  it("waits for the receipt with a bound: polls at the given pace, then says so in plain words", async () => {
    const s = server(() => ({ result: null }));
    const slept: number[] = [];
    const b = makeBundler({ url: "http://b", fetch: s.fetch, sleep: async (ms) => { slept.push(ms); }, now: (() => { let t = 0; return () => (t += 1000); })() });
    await expect(b.wait(HASH, { timeoutMs: 5000, pollMs: 700 })).rejects.toThrow(/not seen in a block/);
    expect(slept.length).toBeGreaterThan(1);
    expect(slept.every((m) => m === 700)).toBe(true);
    expect(s.seen.length).toBe(slept.length + 1);
  });

  it("wait looks for the receipt of each hash it is given", async () => {
    const asked: string[] = [];
    const other = `0x${"11".repeat(32)}` as const;
    const s = server((_m, p) => { asked.push(String(p[0])); return { result: p[0] === other ? { success: true, reason: "", actualGasCost: "0x1", receipt: { transactionHash: TX } } : null }; });
    const b = makeBundler({ url: "http://b", fetch: s.fetch, sleep: async () => {} });
    expect((await b.wait([HASH, other], { timeoutMs: 60_000, pollMs: 1 })).userOpHash).toBe(other);
    expect(asked).toEqual([HASH, other]);
  });

  it("wait gives the receipt as soon as it is there", async () => {
    let n = 0;
    const s = server(() => ({ result: ++n < 3 ? null : { success: true, reason: "", actualGasCost: "0x1", receipt: { transactionHash: TX } } }));
    const b = makeBundler({ url: "http://b", fetch: s.fetch, sleep: async () => {} });
    expect((await b.wait(HASH, { timeoutMs: 60_000, pollMs: 1 })).transactionHash).toBe(TX);
    expect(n).toBe(3);
  });

  it("maps an error answer to a BundlerError with its code and plain words", async () => {
    const s = server(() => ({ error: { code: -32504, message: "sender throttled" } }));
    const b = makeBundler({ url: "http://b", fetch: s.fetch });
    const e = await b.send(op(), ENTRY_POINT).catch((x: unknown) => x);
    expect(e).toBeInstanceOf(BundlerError);
    expect((e as BundlerError).code).toBe(-32504);
    expect((e as BundlerError).message).toMatch(/limiting/);
  });

  it("says a bundler that is down, or answers 429, in plain words", async () => {
    const down = makeBundler({ url: "http://b", fetch: async () => { throw new TypeError("fetch failed"); } });
    await expect(down.send(op(), ENTRY_POINT)).rejects.toThrow(/could not be reached/);
    const busy = makeBundler({ url: "http://b", fetch: server(() => ({ status: 429 })).fetch });
    await expect(busy.send(op(), ENTRY_POINT)).rejects.toThrow(/limiting/);
    const bad = makeBundler({ url: "http://b", fetch: server(() => ({ status: 502 })).fetch });
    await expect(bad.send(op(), ENTRY_POINT)).rejects.toThrow(/answered 502/);
  });
});

describe("plain words for the bundler's errors", () => {
  it.each([
    [-32504, "x", /limiting/],
    [-32500, "AA21 didn't pay prefund", /Not enough tROME/],
    [-32602, "insufficient funds for gas * price + value", /Not enough tROME/],
    [-32500, "AA25 invalid account nonce", /still being processed/],
    [-32507, "AA24 signature error", /signature was not accepted/],
    [-32500, "AA13 initCode failed or OOG", /could not be created/],
    [-32602, "replacement underpriced", /fee moved/],
    [-32000, "something odd happened\nsecond line", /^something odd happened$/],
  ])("code %i %s", (code, message, want) => {
    expect(plainBundlerMessage(code, message)).toMatch(want);
  });
  it("keeps the bundler's own sentences within the 160 characters the page shows whole", () => {
    for (const [c, m] of [[-32504, ""], [-32500, "AA21"], [-32500, "AA25"], [-32507, ""], [-32500, "AA13"], [-32602, "underpriced"]] as const) expect(plainBundlerMessage(c, m).length).toBeLessThanOrEqual(160);
  });
  it("never lets a long message through whole", () => {
    expect(plainBundlerMessage(-1, "x".repeat(500)).length).toBeLessThanOrEqual(160);
  });
});

describe("the revert reason of a failed operation", () => {
  const errorString = (s: string) => `0x08c379a0${"00".repeat(31)}20${s.length.toString(16).padStart(64, "0")}${Buffer.from(s).toString("hex").padEnd(64, "0")}`;
  it("reads Error(string)", () => { expect(revertWords(errorString("UniswapV2Router: EXPIRED"))).toBe("UniswapV2Router: EXPIRED"); });
  it("says so when there is no reason", () => { expect(revertWords("")).toMatch(/reverted/); expect(revertWords("0x")).toMatch(/reverted/); });
  it("keeps readable text and says a custom error by its selector", () => {
    expect(revertWords("AA23 reverted: nope")).toBe("AA23 reverted: nope");
    expect(revertWords("0xdeadbeef00")).toMatch(/0xdeadbeef/);
  });
});
