import { decodeFunctionData, encodeAbiParameters, getAddress, type Hex } from "viem";
import { describe, expect, it } from "vitest";
import { makeChain, type FetchLike } from "./chain.ts";
import { ENTRY_POINT, FACTORY } from "./ostia.ts";

const word = (a: string): Hex => `0x${a.slice(2).toLowerCase().padStart(64, "0")}`;

function node(handler: (method: string, params: unknown[]) => unknown) {
  const seen: { url: string; method: string; params: unknown[] }[] = [];
  const fetch: FetchLike = async (url, init) => {
    const body = JSON.parse(init.body) as { id: number; method: string; params: unknown[] };
    seen.push({ url, method: body.method, params: body.params });
    try { const result = handler(body.method, body.params); return { ok: true, status: 200, json: async () => ({ jsonrpc: "2.0", id: body.id, result }) }; }
    catch (e) { return { ok: true, status: 200, json: async () => ({ jsonrpc: "2.0", id: body.id, error: { message: (e as Error).message } }) }; }
  };
  return { fetch, seen };
}

describe("the chain reads", () => {
  it("asks the EntryPoint for its sender creator and the factory for the address, as eth_call", async () => {
    const creator = "0x2222222222222222222222222222222222222222";
    const account = "0x3333333333333333333333333333333333333333";
    const n = node((m, p) => {
      const call = p[0] as { to: string; data: Hex };
      if (m !== "eth_call") throw new Error("unexpected");
      if (call.to === ENTRY_POINT) return word(creator);
      if (call.to === FACTORY) {
        const d = decodeFunctionData({ abi: [{ type: "function", name: "computeAddress", inputs: [{ name: "owner", type: "address" }, { name: "publicKey", type: "bytes" }], outputs: [{ type: "address" }], stateMutability: "view" }], data: call.data });
        expect(d.args![0]).toBe(getAddress(creator));
        return word(account);
      }
      throw new Error("unexpected target");
    });
    const chain = makeChain({ rpc: "http://node.test/rpc", fetch: n.fetch });
    const sc = await chain.senderCreator();
    expect(sc).toBe(getAddress(creator));
    expect(await chain.computeAddress(sc, "0xabcd")).toBe(getAddress(account));
    expect(n.seen.every((s) => s.url === "http://node.test/rpc")).toBe(true);
  });

  it("reads the nonce with key 0, the code, and an estimate (null when the node refuses it)", async () => {
    const n = node((m, p) => {
      if (m === "eth_call") {
        const d = decodeFunctionData({ abi: [{ type: "function", name: "getNonce", inputs: [{ name: "sender", type: "address" }, { name: "key", type: "uint192" }], outputs: [{ type: "uint256" }], stateMutability: "view" }], data: (p[0] as { data: Hex }).data });
        expect(d.args![1]).toBe(0n);
        return encodeAbiParameters([{ type: "uint256" }], [5n]);
      }
      if (m === "eth_getCode") return (p[0] as string).toLowerCase() === "0x00000000000000000000000000000000000000aa" ? "0x6080" : "0x";
      if (m === "eth_estimateGas") throw new Error("insufficient funds");
      throw new Error("unexpected");
    });
    const chain = makeChain({ rpc: "http://node.test/rpc", fetch: n.fetch });
    const account = getAddress("0x00000000000000000000000000000000000000aa");
    expect(await chain.nonce(account)).toBe(5n);
    expect(await chain.hasCode(account)).toBe(true);
    expect(await chain.hasCode(getAddress("0x00000000000000000000000000000000000000bb"))).toBe(false);
    expect(await chain.estimateCall(account, account, 1n, "0x")).toBeNull();
  });

  it("throws on a refused read and on an HTTP error", async () => {
    const refused = makeChain({ rpc: "http://x", fetch: node(() => { throw new Error("nope"); }).fetch });
    await expect(refused.senderCreator()).rejects.toThrow(/refused eth_call: nope/);
    const down = makeChain({ rpc: "http://x", fetch: async () => ({ ok: false, status: 502, json: async () => ({}) }) });
    await expect(down.senderCreator()).rejects.toThrow(/502/);
  });
});

describe("the deposit at the EntryPoint", () => {
  it("reads EntryPoint.balanceOf(account) with an eth_call to the EntryPoint", async () => {
    const account = getAddress("0x00000000000000000000000000000000000000aa");
    const n = node((m, p) => {
      expect(m).toBe("eth_call");
      const call = p[0] as { to: string; data: string };
      expect(call.to.toLowerCase()).toBe(ENTRY_POINT.toLowerCase());
      expect(call.data.slice(0, 10)).toBe("0x70a08231");
      expect(call.data.toLowerCase()).toContain(account.slice(2).toLowerCase());
      return "0x" + (190_900_000_000_000_000n).toString(16).padStart(64, "0");
    });
    expect(await makeChain({ rpc: "http://node.test/rpc", fetch: n.fetch }).deposit(account)).toBe(190_900_000_000_000_000n);
  });
});

describe("the gas price and the balance", () => {
  it("reads eth_gasPrice and eth_getBalance (latest) as numbers", async () => {
    const n = node((m, p) => {
      if (m === "eth_gasPrice") return "0x174876e800";
      if (m === "eth_getBalance") { expect(p[1]).toBe("latest"); return "0xde0b6b3a7640000"; }
      throw new Error("unexpected");
    });
    const chain = makeChain({ rpc: "http://node.test/rpc", fetch: n.fetch });
    expect(await chain.gasPrice()).toBe(100_000_000_000n);
    expect(await chain.balance(getAddress("0x00000000000000000000000000000000000000aa"))).toBe(10n ** 18n);
  });
});

