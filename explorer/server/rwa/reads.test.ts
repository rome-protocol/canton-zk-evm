import { describe, expect, it } from "vitest";
import { RethError } from "../reth.ts";
import { A, fakeChain, type Fns as FakeFns } from "./fake-chain.ts";
import { readCap, readChain, remoteCaller, reader } from "./reads.ts";

const token = A(1), GATE = A(2), COMPLIANCE = A(3), MODULE = A(4), FEED = A(5);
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
  const ostia = { name: "Ostia", ostia: true, token: token, gate: GATE, routes: [1] };
  it("reads the supply, the gate's net inflow, the cap and the gate's counts on each route in the token's units", async () => {
    const out = await readChain(fake(chain()), ostia);
    expect(out).toEqual({
      name: "Ostia", ostia: true, gate: GATE, decimals: 6, supply: 700n, net: 700n, error: null,
      cap: { module: MODULE, feed: FEED, channels: [GATE], answer: 700n }, routes: { 1: { out: 300n, in: 0n } },
    });
  });
  it("names the chain it could not read, and reads nothing else of it", async () => {
    const out = await readChain(async () => { throw new RethError("cannot reach reth", false); }, ostia);
    expect(out).toEqual({ name: "Ostia", ostia: true, gate: GATE, decimals: null, supply: null, net: null, cap: null, routes: null, error: "cannot be read right now" });
  });
  it("leaves out what the contract does not answer, and the chain is read as far as it answers", async () => {
    const out = await readChain(fake(chain({ [GATE]: {} })), ostia);
    expect(out.supply).toBe(700n);
    expect(out.net).toBeNull();
    expect(out.routes).toBeNull();
  });
});

describe("remoteCaller", () => {
  const server = (reply: (body: any) => unknown, status = 200) => async (_url: string, init?: RequestInit) => new Response(JSON.stringify(reply(JSON.parse(String(init?.body)))), { status }); // eslint-disable-line @typescript-eslint/no-explicit-any
  it("makes eth_call at the latest block and nothing else", async () => {
    const sent: any[] = []; // eslint-disable-line @typescript-eslint/no-explicit-any
    const call = remoteCaller("https://rpc.example", 1000, server((b) => { sent.push(b); return { jsonrpc: "2.0", id: b.id, result: "0x01" }; }));
    expect(await call(token, "0x18160ddd")).toBe("0x01");
    expect(sent).toHaveLength(1);
    expect(sent[0].method).toBe("eth_call");
    expect(sent[0].params).toEqual([{ to: token, data: "0x18160ddd" }, "latest"]);
  });
  it("answers a revert as a call that reverted, and an unreachable server as one that could not be made", async () => {
    const reverted = remoteCaller("https://rpc.example", 1000, server((b) => ({ jsonrpc: "2.0", id: b.id, error: { message: "execution reverted" } })));
    await expect(reverted(token, "0x")).rejects.toMatchObject({ answered: true });
    const down = remoteCaller("https://rpc.example", 1000, server(() => ({}), 503));
    await expect(down(token, "0x")).rejects.toMatchObject({ answered: false });
    const bad = remoteCaller("https://rpc.example", 1000, server(() => ({ result: 5 })));
    await expect(bad(token, "0x")).rejects.toMatchObject({ answered: false });
  });
});
