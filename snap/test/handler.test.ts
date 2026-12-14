// The Swap page's three methods: account, sendCalls and version, on the fake node.
import { InvalidParamsError, MethodNotFoundError, SnapError, UserRejectedRequestError } from "@metamask/snaps-sdk";
import { encodeFunctionData, getAddress, toHex, type Address, type Hex } from "viem";
import { beforeEach, describe, expect, it } from "vitest";
import pkg from "../package.json" with { type: "json" };
import { handle } from "../src/handler.ts";
import { ROUTER, TOKENS, WTROME } from "../src/config.ts";
import { ROUTER_ABI } from "../src/router.ts";
import { makeRpc } from "../src/rpc.ts";
import type { SnapState } from "../src/state.ts";
import { encodeApprove } from "../src/tokens.ts";
import { createFakeChain, POOL, type FakeChain } from "./fake-chain.ts";
import { allText, assertInterface } from "./helpers.ts";
import { holdVectorKey, vectorAddress, harness } from "./harness.ts";

const TROME = 10n ** 18n;
const CC = TOKENS.find((t) => t.symbol === "CC")!.address;

let fake: FakeChain;
let state: SnapState;
let answer: boolean;
let dialogs: string[];
const deps = () => ({
  store: { load: async () => structuredClone(state), save: async (s: SnapState) => { state = structuredClone(s); } },
  rpc: makeRpc({ request: ({ method, params }) => fake.request(method, params) }),
  async confirm(content: unknown) { assertInterface(content); dialogs.push(allText(content as never)); return answer; },
});
const call = (method: string, params?: unknown) => handle(deps() as never, method, params);
const rejects = async (p: Promise<unknown>) => p.then(() => { throw new Error("it did not throw"); }, (e: unknown) => e as SnapError);

beforeEach(() => {
  fake = createFakeChain(); answer = true; dialogs = [];
  const h = harness(); holdVectorKey(h); state = h.state;
  fake.fund(vectorAddress("mldsa65"), TROME);
});

const swapCalls = (): { to: Address; value: Hex; data: Hex; gas?: Hex }[] => [
  { to: CC, value: "0x0", data: encodeApprove(ROUTER, 10n ** 10n) },
  { to: ROUTER, value: "0x0", data: encodeFunctionData({ abi: ROUTER_ABI, functionName: "swapExactTokensForETH", args: [10n ** 10n, 1n, [CC, WTROME], vectorAddress("mldsa65"), 1_700_001_200n] }), gas: toHex(400_000n) },
];

describe("version and unknown methods", () => {
  it("version gives the package's version", async () => { expect(await call("version")).toEqual({ version: pkg.version }); expect(pkg.version).toBe("0.3.0"); });
  it("any other method is MethodNotFound", async () => {
    expect(await rejects(call("eth_sendTransaction", {}))).toBeInstanceOf(MethodNotFoundError);
    expect(await rejects(call("sign", {}))).toBeInstanceOf(MethodNotFoundError);
  });
});

describe("account", () => {
  it("gives the address and the level, ML-DSA-65 unless the state names another", async () => {
    expect(await call("account")).toEqual({ address: vectorAddress("mldsa65"), level: "mldsa65" });
    state.level = "mldsa87";
    expect(await call("account")).toEqual({ address: vectorAddress("mldsa87"), level: "mldsa87" });
  });
  it("is an error in plain words when the Snap holds no key, for it and for sendCalls", async () => {
    state = {};
    expect((await rejects(call("account"))).message).toMatch(/holds no key/);
    expect((await rejects(call("sendCalls", { calls: swapCalls() }))).message).toMatch(/holds no key/);
    expect(dialogs).toHaveLength(0);
  });
});

describe("sendCalls", () => {
  it("shows the review of the calls, decoded from the frames, and on Approve sends ONE frame transaction and gives its hash without waiting for a receipt", async () => {
    fake.st.mineAfterPolls = Infinity;
    const r = (await call("sendCalls", { calls: swapCalls() })) as { hash: Hex };
    const [tx] = fake.st.sent;
    expect(fake.st.sent).toHaveLength(1);
    expect(r).toEqual({ hash: tx!.hash });
    expect(tx!.kind).toBe("frame");
    expect(tx!.frame!.frames.filter((f) => f.mode === 2).map((f) => [f.flags, f.execLimit])).toEqual([[4, 65_000n], [0, 65_000n]]); // the node's estimate x 13/10 wins over the call's own gas when it answers
    expect(dialogs).toHaveLength(1);
    expect(dialogs[0]).toMatch(/Approval/);
    expect(dialogs[0]).toMatch(/Swap\nYou pay\n1 CC/);
    expect(fake.st.calls.some((c) => c.method === "eth_getTransactionReceipt")).toBe(false);
  });

  it("uses the call's own gas when the node cannot estimate it", async () => {
    fake.st.estimate = null;
    await call("sendCalls", { calls: swapCalls() });
    expect(fake.st.sent[0]!.frame!.frames.filter((f) => f.mode === 2).map((f) => f.execLimit)).toEqual([300_000n, 400_000n]);
  });

  it("Reject signs and sends nothing, and is UserRejectedRequest (4001)", async () => {
    answer = false;
    const e = await rejects(call("sendCalls", { calls: swapCalls() }));
    expect(e).toBeInstanceOf(UserRejectedRequestError);
    expect(e.code).toBe(4001);
    expect(fake.st.sent).toHaveLength(0);
    expect(fake.st.calls.some((c) => c.method === "eth_sendRawTransaction")).toBe(false);
  });

  it("a call it cannot decode is shown as what it is, under a warning, never as a swap: the page's words are not in the request at all", async () => {
    await call("sendCalls", { calls: [{ to: getAddress("0x2222222222222222222222222222222222222222"), value: "0x0", data: swapCalls()[1]!.data, description: "Swap 1 CC for tROME" }] });
    expect(dialogs[0]).toMatch(/Unknown call/);
    expect(dialogs[0]).not.toMatch(/You pay|Swap 1 CC/);
  });

  it("bad params are InvalidParams: no list, an empty list, a bad address, a value or data or gas that is not hex", async () => {
    const good = swapCalls()[0]!;
    for (const params of [undefined, {}, { calls: [] }, { calls: "x" }, { calls: [null] }, { calls: [{ ...good, to: "0x123" }] }, { calls: [{ ...good, value: "1" }] }, { calls: [{ ...good, value: 1 }] },
      { calls: [{ ...good, data: "0x123" }] }, { calls: [{ ...good, data: "zz" }] }, { calls: [{ ...good, gas: "big" }] }, { calls: [good, { to: good.to }] }]) {
      expect(await rejects(call("sendCalls", params)), JSON.stringify(params)).toBeInstanceOf(InvalidParamsError);
    }
    expect(dialogs).toHaveLength(0);
    expect(fake.st.sent).toHaveLength(0);
  });

  it("another network is a plain error, with no dialog", async () => {
    fake.st.chainId = 56;
    expect((await rejects(call("sendCalls", { calls: swapCalls() }))).message).toMatch(/not on Ostia TestNet/);
    expect(dialogs).toHaveLength(0);
  });

  it("sends nothing when MetaMask is switched to another network while the confirmation is open", async () => {
    const d = { ...deps(), confirm: async (c: unknown) => { dialogs.push(allText(c as never)); fake.st.chainId = 56; return true; } };
    expect((await rejects(handle(d as never, "sendCalls", { calls: swapCalls() }))).message).toMatch(/not on Ostia TestNet/);
    expect(dialogs).toHaveLength(1);
    expect(fake.st.sent).toHaveLength(0);
    expect(fake.st.calls.some((c) => c.method === "eth_sendRawTransaction")).toBe(false);
  });

  it("an account that cannot pay is a plain error before any dialog", async () => {
    fake.fund(vectorAddress("mldsa65"), 0n);
    expect((await rejects(call("sendCalls", { calls: swapCalls() }))).message).toMatch(/does not hold enough tROME/);
    expect(dialogs).toHaveLength(0);
  });

  it("one send at a time: a second call while the first waits is a plain error", async () => {
    let release!: (v: boolean) => void;
    const d = { ...deps(), confirm: (c: unknown) => { dialogs.push(allText(c as never)); return new Promise<boolean>((r) => { release = r; }); } };
    const first = handle(d as never, "sendCalls", { calls: swapCalls() });
    await new Promise((r) => setTimeout(r, 30));
    expect((await rejects(handle(d as never, "sendCalls", { calls: swapCalls() }))).message).toMatch(/already running/);
    release(true);
    await first;
    expect(fake.st.sent).toHaveLength(1);
  });

  it("the node's refusal is in plain words, and nothing is retried", async () => {
    fake.st.sendError = { message: POOL.Nonce };
    expect((await rejects(call("sendCalls", { calls: swapCalls() }))).message).toMatch(/still being processed.*send again/);
    expect(fake.st.calls.filter((c) => c.method === "eth_sendRawTransaction")).toHaveLength(1);
  });
});
