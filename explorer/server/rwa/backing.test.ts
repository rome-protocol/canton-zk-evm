import { describe, expect, it } from "vitest";
import { backing, netOf, scale, type BackingInput, type CapRead, type Channel, type ChainRead } from "./backing.ts";

const GATE = "0x" + "02".repeat(20), RGATE = "0x" + "04".repeat(20), FEED = "0x" + "0f".repeat(20), MODULE = "0x" + "0e".repeat(20);
const POOL_S = "0x" + "05".repeat(20), POOL_X = "0x" + "06".repeat(20);
const gate = (address: string, net: bigint | null): Channel => ({ address, kind: "gate", net });
const pool = (address: string, net: bigint | null): Channel => ({ address, kind: "pool", net });
const cap = (over: Partial<CapRead> = {}): CapRead => ({ module: MODULE, feed: FEED, channels: [GATE], answer: 1000n, ...over });

/** Canton holds 1,000 (token units 6, wrapped 10): 1,000 in issue, 700 on Ostia, 250 on Sepolia, 50 on the way. All in the token's units. */
function input(over: Partial<BackingInput> = {}): BackingInput {
  const ostia: ChainRead = { name: "Ostia", ostia: true, decimals: 6, supply: 700n, channels: [gate(GATE, 700n)], cap: cap({ answer: 700n }), routes: { 1: { out: 300n, in: 0n } }, error: null };
  const sepolia: ChainRead = { name: "Sepolia", ostia: false, decimals: 6, supply: 250n, channels: [gate(RGATE, 250n)], cap: cap({ channels: [RGATE], answer: 250n }), routes: { 2: { out: 0n, in: 250n } }, error: null };
  return {
    canton: { custody: 10_000_000n, openReceipts: 0n, openPayouts: 0n, fundedClaims: 0n, supply: 10_000_000n },
    wrapped: { decimals: 10, totalSupply: 10_000_000n, inGate: 10_000_000n },
    chains: [ostia, sepolia],
    links: [{ chain: "Sepolia", gateRoute: 1, remoteRoute: 2 }],
    ...over,
  };
}
const withChain = (i: BackingInput, name: string, f: (c: ChainRead) => ChainRead): BackingInput => ({ ...i, chains: i.chains.map((c) => (c.name === name ? f(c) : c)) });
const failed = (i: BackingInput) => backing(i).checks.filter((c) => c.ok === false).map((c) => c.id);

describe("netOf", () => {
  it("is the sum of a chain's channels, signed, and null when one could not be read", () => {
    const c = (channels: Channel[]): ChainRead => ({ ...input().chains[1]!, channels });
    expect(netOf(c([gate(RGATE, 250n), pool(POOL_S, -100n)]))).toBe(150n);
    expect(netOf(c([gate(RGATE, 250n), pool(POOL_S, null)]))).toBeNull();
  });
});

describe("scale", () => {
  it("moves an amount between decimals and refuses one that does not convert exactly", () => {
    expect(scale(5n, 6, 10)).toBe(50000n);
    expect(scale(50000n, 10, 6)).toBe(5n);
    expect(scale(50001n, 10, 6)).toBeNull();
    expect(scale(7n, 10, 10)).toBe(7n);
  });
});

describe("the backing of an issuer's token", () => {
  it("is ok when every sum holds: Canton, the gate, each chain and the total, with what is on the way counted", () => {
    const out = backing(input());
    expect(out.status).toBe("ok");
    expect(failed(input())).toEqual([]);
    expect(out.flights).toEqual([{ chain: "Sepolia", out: 50n, back: 0n }]);
    expect(out.canton).toEqual({ net: 10_000_000n });
  });

  it("nets the receipts, payouts and funded claims in transit out of the Canton lock before it sets it against the wrapped token in issue", () => {
    const i = input({ canton: { custody: 10_000_000n + 30n + 20n + 10n, openReceipts: 30n, openPayouts: 20n, fundedClaims: 10n, supply: 10_000_000n } });
    expect(backing(i).status).toBe("ok");
    expect(backing(i).canton).toEqual({ net: 10_000_000n });
    expect(failed({ ...i, canton: { ...i.canton!, fundedClaims: 0n } })).toEqual(["canton"]);
  });

  it("is red when the Canton lock, net of what is in transit, is not the wrapped token in issue", () => {
    expect(failed(input({ canton: { custody: 9_999_999n, openReceipts: 0n, openPayouts: 0n, fundedClaims: 0n, supply: 10_000_000n } }))).toEqual(["canton"]);
  });

  it("is red when the wrapped token is anywhere but the gate", () => {
    expect(failed(input({ wrapped: { decimals: 10, totalSupply: 10_000_000n, inGate: 9_999_000n } }))).toContain("gate-holds");
  });

  it("is red when the token on Ostia is not what the gate says is backed there", () => {
    expect(failed(withChain(input(), "Ostia", (c) => ({ ...c, supply: 701n })))).toContain("ostia");
    expect(failed(withChain(input(), "Ostia", (c) => ({ ...c, supply: 699n })))).toContain("ostia");
  });

  it("is red when the token on another chain is not what its gate says came in", () => {
    expect(failed(withChain(input(), "Sepolia", (c) => ({ ...c, supply: 251n })))).toContain("chain:Sepolia");
  });

  it("is red when a chain received more than was sent, or sent back more than came", () => {
    const more = withChain(input(), "Sepolia", (c) => ({ ...c, routes: { 2: { out: 0n, in: 400n } } }));
    expect(failed(more)).toContain("route:Sepolia");
    const back = withChain(input(), "Ostia", (c) => ({ ...c, routes: { 1: { out: 300n, in: 9n } } }));
    expect(failed(back)).toContain("route:Sepolia");
  });

  it("counts a message back on the way too", () => {
    let i = withChain(input(), "Sepolia", (c) => ({ ...c, supply: 200n, channels: [gate(RGATE, 200n)], routes: { 2: { out: 50n, in: 250n } }, cap: cap({ channels: [RGATE], answer: 200n }) }));
    i = withChain(i, "Ostia", (c) => ({ ...c, routes: { 1: { out: 300n, in: 0n } } }));
    expect(failed(i)).toEqual([]);
    expect(backing(i).flights).toEqual([{ chain: "Sepolia", out: 50n, back: 50n }]);
  });

  it("is red when the sum of the token on every chain and on the way is not the backing in the gate", () => {
    const i = withChain(input(), "Ostia", (c) => ({ ...c, routes: { 1: { out: 320n, in: 0n } } }));
    expect(failed(i)).toContain("total");
  });

  it("is red when the cap is not bound, names a false channel, or the feed says more than the gate does", () => {
    expect(failed(withChain(input(), "Ostia", (c) => ({ ...c, cap: cap({ module: null, feed: null, channels: null, answer: null }) })))).toEqual(["cap:Ostia"]);
    expect(failed(withChain(input(), "Ostia", (c) => ({ ...c, cap: cap({ channels: [GATE, "0x" + "99".repeat(20)], answer: 700n }) })))).toEqual(["cap:Ostia"]);
    expect(failed(withChain(input(), "Ostia", (c) => ({ ...c, cap: cap({ answer: 5000n }) })))).toEqual(["cap:Ostia"]);
  });

  it("is red when the supply is above what the feed allows", () => {
    expect(failed(withChain(input(), "Sepolia", (c) => ({ ...c, supply: 251n, channels: [gate(RGATE, 251n)] })))).toContain("cap:Sepolia");
  });

  it("is red when a chain's token has other decimals than Ostia's", () => {
    expect(failed(withChain(input(), "Sepolia", (c) => ({ ...c, decimals: 18 })))).toContain("decimals");
  });

  it("is unknown, not red, when something could not be read and no sum is wrong", () => {
    const i = withChain(input(), "Sepolia", (c) => ({ ...c, supply: null, channels: [gate(RGATE, null)], cap: null, routes: null, error: "cannot reach the chain" }));
    const out = backing(i);
    expect(out.status).toBe("unknown");
    expect(out.checks.filter((c) => c.ok === null).map((c) => c.id)).toEqual(expect.arrayContaining(["chain:Sepolia", "route:Sepolia", "total", "cap:Sepolia"]));
    expect(failed(i)).toEqual([]);
  });

  it("is unknown with no Canton read, and red as soon as one sum is wrong whatever else is unread", () => {
    expect(backing(input({ canton: null })).status).toBe("unknown");
    expect(backing(input({ canton: null, wrapped: { decimals: 10, totalSupply: 10_000_000n, inGate: 1n } })).status).toBe("red");
  });

  it("is unknown when the wrapped supply was not read at the lock's block", () => {
    const i = input();
    expect(backing({ ...i, canton: { ...i.canton!, supply: null } }).checks.find((c) => c.id === "canton")!.ok).toBeNull();
  });

  it("is unknown with no wrapped token read", () => {
    const out = backing(input({ wrapped: null }));
    expect(out.status).toBe("unknown");
    expect(out.checks.find((c) => c.id === "canton")!.ok).toBeNull();
  });
});

/**
 * The same 1,000 with X Layer testnet added over CCIP: Sepolia has the gate R and the issuer's pool, X Layer testnet has a pool and no gate. 100 went from Sepolia to X Layer testnet, so Sepolia holds 150, X Layer
 * testnet 100, and the pools' nets are -100 and +100.
 */
function ccip(over: { sent?: bigint; arrived?: bigint } = {}): BackingInput {
  const sent = over.sent ?? 100n, arrived = over.arrived ?? 100n, i = input();
  const sepolia: ChainRead = { ...i.chains[1]!, supply: 250n - sent, channels: [gate(RGATE, 250n), pool(POOL_S, -sent)], cap: cap({ channels: [RGATE, POOL_S], answer: 250n - sent }) };
  const xlayer: ChainRead = { name: "X Layer testnet", ostia: false, decimals: 6, supply: arrived, channels: [pool(POOL_X, arrived)], cap: cap({ channels: [POOL_X], answer: arrived }), routes: null, error: null };
  return { ...i, chains: [i.chains[0]!, sepolia, xlayer] };
}

describe("a chain that the token reaches over CCIP", () => {
  it("is ok after a send: Sepolia's supply drops, its gate's net does not, and the pools' nets make up the difference", () => {
    const out = backing(ccip());
    expect(failed(ccip())).toEqual([]);
    expect(out.status).toBe("ok");
    expect(out.ccip).toEqual({ inFlight: 0n });
    expect(out.flights).toEqual([{ chain: "Sepolia", out: 50n, back: 0n }]);
  });

  it("counts what is on the way over CCIP as minus the sum of the pools' nets, and is ok while it is", () => {
    const out = backing(ccip({ arrived: 0n }));
    expect(failed(ccip({ arrived: 0n }))).toEqual([]);
    expect(out.status).toBe("ok");
    expect(out.ccip).toEqual({ inFlight: 100n });
  });

  it("is red when the pools minted more than they burnt", () => {
    expect(failed(ccip({ sent: 0n, arrived: 100n }))).toContain("ccip");
  });

  it("is red when the token on a chain is not what all its channels say", () => {
    const i = ccip();
    expect(failed(withChain(i, "Sepolia", (c) => ({ ...c, supply: 250n })))).toContain("chain:Sepolia");
    expect(failed(withChain(i, "X Layer testnet", (c) => ({ ...c, supply: 101n })))).toContain("chain:X Layer testnet");
  });

  it("is red when the supply on the chains and what is on the way is not the backing in the gate", () => {
    expect(failed({ ...ccip(), wrapped: { decimals: 10, totalSupply: 10_010_000n, inGate: 10_010_000n } })).toContain("total");
  });

  it("has the cap count every channel the chain has, and refuses one it does not", () => {
    const i = ccip();
    expect(failed(withChain(i, "Sepolia", (c) => ({ ...c, cap: cap({ channels: [POOL_S, RGATE], answer: 150n }) })))).toEqual([]);
    expect(failed(withChain(i, "Sepolia", (c) => ({ ...c, cap: cap({ channels: [RGATE, POOL_S, "0x" + "99".repeat(20)], answer: 150n }) })))).toEqual(["cap:Sepolia"]);
    expect(failed(withChain(i, "Sepolia", (c) => ({ ...c, cap: cap({ channels: [RGATE], answer: 250n }) })))).toEqual(["cap:Sepolia"]);
    expect(failed(withChain(i, "X Layer testnet", (c) => ({ ...c, cap: cap({ channels: [GATE], answer: 100n }) })))).toEqual(["cap:X Layer testnet"]);
  });

  it("is unknown, not red, when a pool's net could not be read", () => {
    const i = withChain(ccip(), "X Layer testnet", (c) => ({ ...c, channels: [pool(POOL_X, null)] }));
    const out = backing(i);
    expect(failed(i)).toEqual([]);
    expect(out.status).toBe("unknown");
    expect(out.ccip).toEqual({ inFlight: null });
    expect(out.checks.filter((c) => c.ok === null).map((c) => c.id)).toEqual(expect.arrayContaining(["chain:X Layer testnet", "ccip", "total"]));
  });

  it("has no CCIP in flight to say when no chain has a pool", () => {
    expect(backing(input()).ccip).toBeNull();
    expect(backing(input()).checks.map((c) => c.id)).not.toContain("ccip");
  });
});
