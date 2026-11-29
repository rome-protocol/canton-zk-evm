import { describe, expect, it } from "vitest";
import { decodeFunctionData, encodeFunctionResult } from "viem";
import { RethError } from "../reth.ts";
import { A, fakeChain, type Fns as FakeFns } from "./fake-chain.ts";
import { ABI, readCap, readChain, remoteCaller, reader } from "./reads.ts";

const token = A(1), GATE = A(2), COMPLIANCE = A(3), MODULE = A(4), FEED = A(5), POOL = A(6);
const fake = fakeChain;
type Fns = FakeFns;

const chain = (over: Record<string, Fns> = {}): Record<string, Fns> => ({
  [token]: { decimals: () => 6, totalSupply: () => 700n, compliance: () => COMPLIANCE },
  [GATE]: { netInflow: () => 700n, totalIn: () => 0n, totalOut: () => 300n, routeOut: (id: bigint) => (id === 1n ? 300n : 0n), routeIn: () => 0n },
  [COMPLIANCE]: { getModules: () => [MODULE] },
  [MODULE]: { feeds: (c: string) => (c.toLowerCase() === COMPLIANCE ? FEED : "0x" + "00".repeat(20)) },
  [FEED]: { channels: () => [GATE], latestRoundData: () => [1n, 700n, 1n, 1n, 1n] },
  ...over,
});

describe("reader", () => {
  it("answers null for a call that reverts and for an address with no code, and throws for one that cannot be made", async () => {
    const read = reader(fake(chain()));
    expect(await read(token, "decimals")).toBe(6);
    expect(await read(token, "paused")).toBeNull();
    expect(await read(A(9), "decimals")).toBeNull();
    await expect(reader(async () => { throw new RethError("cannot reach", false); })(token, "decimals")).rejects.toThrow(/cannot reach/);
  });
});

describe("a chain's cap", () => {
  it("is the module of the compliance that has a feed, with the feed's channels and answer", async () => {
    expect(await readCap(reader(fake(chain())), token)).toEqual({ module: MODULE, feed: FEED, channels: [GATE], answer: 700n });
  });
  it("has no module or feed when no module of the compliance has one", async () => {
    const calls = chain({ [MODULE]: { feeds: () => "0x" + "00".repeat(20) } });
    expect(await readCap(reader(fake(calls)), token)).toEqual({ module: null, feed: null, channels: null, answer: null });
    const other = chain({ [MODULE]: {} });
    expect(await readCap(reader(fake(other)), token)).toEqual({ module: null, feed: null, channels: null, answer: null });
  });
  it("is not read when the compliance cannot say its modules", async () => {
    expect(await readCap(reader(fake(chain({ [COMPLIANCE]: {} }))), token)).toBeNull();
  });
  it("keeps the module and feed and says nothing of the answer when the feed cannot answer", async () => {
    expect(await readCap(reader(fake(chain({ [FEED]: { channels: () => [GATE] } }))), token)).toEqual({ module: MODULE, feed: FEED, channels: [GATE], answer: null });
  });
});

describe("a chain's state", () => {
  const ostia = { name: "Ostia", ostia: true, token: token, gate: GATE, pools: [], routes: [1] };
  it("reads the supply, the gate's net inflow, the cap and the gate's counts on each route in the token's units", async () => {
    const out = await readChain(fake(chain()), ostia);
    expect(out).toEqual({
      name: "Ostia", ostia: true, decimals: 6, supply: 700n, channels: [{ address: GATE, kind: "gate", net: 700n }], error: null,
      cap: { module: MODULE, feed: FEED, channels: [GATE], answer: 700n }, routes: { 1: { out: 300n, in: 0n } },
    });
  });
  it("names the chain it could not read, and reads nothing else of it", async () => {
    const out = await readChain(async () => { throw new RethError("cannot reach reth", false); }, ostia);
    expect(out).toEqual({ name: "Ostia", ostia: true, decimals: null, supply: null, channels: [{ address: GATE, kind: "gate", net: null }], cap: null, routes: null, error: "cannot be read right now" });
  });
  it("leaves out what the contract does not answer, and the chain is read as far as it answers", async () => {
    const out = await readChain(fake(chain({ [GATE]: {} })), ostia);
    expect(out.supply).toBe(700n);
    expect(out.channels).toEqual([{ address: GATE, kind: "gate", net: null }]);
    expect(out.routes).toBeNull();
  });
  it("reads a chain's pools as channels beside its gate, each its own net inflow, and a pool that does not answer as null", async () => {
    const calls = chain({ [POOL]: { netInflow: () => -100n }, [A(7)]: {} });
    const out = await readChain(fake(calls), { name: "Sepolia", ostia: false, token, gate: GATE, pools: [POOL, A(7)], routes: [] });
    expect(out.channels).toEqual([{ address: GATE, kind: "gate", net: 700n }, { address: POOL, kind: "pool", net: -100n }, { address: A(7), kind: "pool", net: null }]);
    expect(out.routes).toEqual({});
  });
  it("reads a chain that has pools and no gate, with no routes", async () => {
    const seen: string[] = [];
    const out = await readChain(fake(chain({ [POOL]: { netInflow: () => 100n } }), seen), { name: "X Layer testnet", ostia: false, token, gate: null, pools: [POOL], routes: [] });
    expect(out.channels).toEqual([{ address: POOL, kind: "pool", net: 100n }]);
    expect(out.routes).toBeNull();
    expect(seen.some((s) => s.startsWith(`${GATE}:`))).toBe(false);
  });
});

describe("remoteCaller", () => {
  const server = (reply: (body: any) => unknown, status = 200) => async (_url: string, init?: RequestInit) => new Response(JSON.stringify(reply(JSON.parse(String(init?.body)))), { status }); // eslint-disable-line @typescript-eslint/no-explicit-any
  it("makes eth_call at the block it read first, and eth_blockNumber and nothing else", async () => {
    const sent: any[] = []; // eslint-disable-line @typescript-eslint/no-explicit-any
    const call = remoteCaller("https://rpc.example", 1000, server((b) => { sent.push(b); return { jsonrpc: "2.0", id: b.id, result: b.method === "eth_blockNumber" ? "0x1f4" : "0x01" }; }));
    expect(await call(token, "0x18160ddd")).toBe("0x01");
    expect(sent.map((b) => b.method)).toEqual(["eth_blockNumber", "eth_call"]);
    expect(sent[1].params).toEqual([{ to: token, data: "0x18160ddd" }, "0x1f4"]);
  });
  it("reads the block once for all the calls it makes, however many are at the same time, and every call is at it though the chain has moved on", async () => {
    const sent: any[] = []; // eslint-disable-line @typescript-eslint/no-explicit-any
    let head = 500;
    const call = remoteCaller("https://rpc.example", 1000, server((b) => { sent.push(b); return { jsonrpc: "2.0", id: b.id, result: b.method === "eth_blockNumber" ? "0x" + (head++).toString(16) : "0x01" }; }));
    await Promise.all([call(token, "0x01"), call(GATE, "0x02"), call(FEED, "0x03")]);
    await call(token, "0x04");
    expect(sent.filter((b) => b.method === "eth_blockNumber")).toHaveLength(1);
    expect(sent.filter((b) => b.method === "eth_call").map((b) => b.params[1])).toEqual(["0x1f4", "0x1f4", "0x1f4", "0x1f4"]);
    // A caller made for the next card reads the block again.
    await remoteCaller("https://rpc.example", 1000, server((b) => { sent.push(b); return { jsonrpc: "2.0", id: b.id, result: b.method === "eth_blockNumber" ? "0x" + (head++).toString(16) : "0x01" }; }))(token, "0x01");
    expect(sent.at(-1).params[1]).toBe("0x1f5");
  });
  it("makes no call when the block cannot be read, whatever the chain answered, and says the chain could not be reached", async () => {
    for (const reply of [() => ({ error: { message: "nope" } }), () => ({ result: "latest" }), () => ({ result: "0x" }), () => ({ result: 5 })]) {
      const sent: any[] = []; // eslint-disable-line @typescript-eslint/no-explicit-any
      const call = remoteCaller("https://rpc.example", 1000, server((b) => { sent.push(b); return reply(); }));
      await expect(call(token, "0x01")).rejects.toMatchObject({ answered: false });
      expect(sent.map((b) => b.method)).toEqual(["eth_blockNumber"]);
    }
    await expect(remoteCaller("https://rpc.example", 1000, server(() => ({}), 503))(token, "0x01")).rejects.toMatchObject({ answered: false });
  });
  it("answers a revert as a call that reverted, and an unreachable server as one that could not be made", async () => {
    const head = (b: { method: string }) => (b.method === "eth_blockNumber" ? "0x1" : undefined);
    const reverted = remoteCaller("https://rpc.example", 1000, server((b) => ({ jsonrpc: "2.0", id: b.id, ...(head(b) ? { result: "0x1" } : { error: { message: "execution reverted" } }) })));
    await expect(reverted(token, "0x")).rejects.toMatchObject({ answered: true });
    const down = remoteCaller("https://rpc.example", 1000, async (_u, init) => (JSON.parse(String(init?.body)).method === "eth_blockNumber" ? new Response(JSON.stringify({ result: "0x1" })) : new Response("{}", { status: 503 })));
    await expect(down(token, "0x")).rejects.toMatchObject({ answered: false });
    const bad = remoteCaller("https://rpc.example", 1000, server((b) => ({ result: head(b) ? "0x1" : 5 })));
    await expect(bad(token, "0x")).rejects.toMatchObject({ answered: false });
  });
});

describe("a chain read through remoteCaller while it moves", () => {
  it("is read at one block, so a mint or burn between the calls cannot make the sums differ", async () => {
    // The chain is a block higher each time it is asked anything. A mint at block 501 moves the supply and the gate's net together, and the token's supply is 250 up to block 500 and 150 from 501.
    let asked = 0;
    const at = (block: number) => ({ supply: block >= 501 ? 150n : 250n, net: block >= 501 ? 150n : 250n });
    const fetcher = async (_url: string, init?: RequestInit) => {
      const b = JSON.parse(String(init?.body));
      const head = 500 + asked++;
      if (b.method === "eth_blockNumber") return new Response(JSON.stringify({ id: b.id, result: "0x" + head.toString(16) }));
      const block = parseInt(b.params[1], 16), call = decodeFunctionData({ abi: ABI, data: b.params[0].data });
      const state = at(block), to = b.params[0].to.toLowerCase();
      const result = to === token ? ({ decimals: () => 6, totalSupply: () => state.supply, compliance: () => COMPLIANCE } as Record<string, () => unknown>)[call.functionName]
        : to === GATE ? ({ netInflow: () => state.net, routeOut: () => 0n, routeIn: () => 0n } as Record<string, () => unknown>)[call.functionName] : undefined;
      if (!result) return new Response(JSON.stringify({ id: b.id, error: { message: "execution reverted" } }));
      return new Response(JSON.stringify({ id: b.id, result: encodeFunctionResult({ abi: ABI, functionName: call.functionName, result: result() } as never) }));
    };
    const out = await readChain(remoteCaller("https://rpc.example", 1000, fetcher), { name: "Sepolia", ostia: false, token, gate: GATE, pools: [], routes: [2] });
    expect(out.supply).toBe(250n);
    expect(out.channels).toEqual([{ address: GATE, kind: "gate", net: 250n }]);
  });
});
