import { existsSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { ACCOUNT_CREATED, makeUrlFor, mlDsaAt, mlDsaAtHead, parseQuantum, quantumFor, QuantumSettingError, slhDsaAt, USER_OPERATION_EVENT } from "./quantum.ts";
import { ConfigError, loadConfig } from "./config.ts";
import { SLH, T, V1, V1_GENESIS } from "../test/ml-dsa.ts";

describe("the events the page counts", () => {
  it("are the factory's AccountCreated and the EntryPoint's UserOperationEvent, by their signature hashes", () => {
    // UserOperationEvent's hash is the one every ERC-4337 EntryPoint writes.
    expect(USER_OPERATION_EVENT).toBe("0x49628fd1471006c1482da88028e9ce4dbb080b815c9b0344d39e5a8e6ec1419f");
    expect(ACCOUNT_CREATED).toMatch(/^0x[0-9a-f]{64}$/);
    expect(ACCOUNT_CREATED).not.toBe(USER_OPERATION_EVENT);
  });
});

describe("the deployment of Ostia TestNet", () => {
  const d = quantumFor(770101)!;
  it("names the EntryPoint, the factory and the validator, the bundler and the pages, and no ML-DSA price or time: those are the chain's own settings", () => {
    expect([d.entryPoint, d.factory, d.validator]).toEqual(["0x3727f1a34a72c573f3420713197e5df5e2cf19d2", "0xb7773d6f5bef02e3bf84c5e406f6561368c0558d", "0x650732b07cdb78ecb0fc10c9040a0dd594a6f15b"]);
    expect(d.bundlerUrl).toBe("https://ostia.testnet.romeprotocol.xyz/bundler");
    expect(d).not.toHaveProperty("precompiles");
    expect(d).not.toHaveProperty("precompilesLiveSince");
    expect(d.docsUrl).toBe("https://docs.rome.builders/canton-zk-evm/quantum-safety");
    expect(d.makeUrl).toBe("https://swap.ostia.testnet.romeprotocol.xyz/quantum-safe");
  });

  it("is the one the published signer reads (shared/pq/ostia.ts), so the two cannot drift", () => {
    const file = new URL("../../shared/pq/ostia.ts", import.meta.url);
    if (!existsSync(file)) return;
    const text = readFileSync(file, "utf8");
    for (const [name, value] of [["ENTRY_POINT", d.entryPoint], ["FACTORY", d.factory], ["VALIDATOR", d.validator], ["BUNDLER_URL", d.bundlerUrl]] as const) {
      expect(text, name).toMatch(new RegExp(`${name}[^=]*=\\s*"${value}"`));
    }
  });

  it("sends a Swap named by SWAP_URL to its Quantum Safe page, with or without a trailing slash or a path", () => {
    expect(makeUrlFor("https://swap.example/")).toBe("https://swap.example/quantum-safe");
    expect(makeUrlFor("https://swap.example")).toBe("https://swap.example/quantum-safe");
    expect(makeUrlFor("https://swap.example/app")).toBe("https://swap.example/app/quantum-safe");
  });

  it("is known for no other chain", () => {
    expect(quantumFor(770102)).toBeNull();
    expect(quantumFor(1)).toBeNull();
  });
});

describe("EXPLORER_QUANTUM", () => {
  it("is on where the chain has a deployment, unless it is 0", () => {
    expect(parseQuantum({}, 770101)).toBe(quantumFor(770101));
    expect(parseQuantum({ EXPLORER_QUANTUM: "" }, 770101)).toBe(quantumFor(770101));
    expect(parseQuantum({ EXPLORER_QUANTUM: "1" }, 770101)).toBe(quantumFor(770101));
    expect(parseQuantum({ EXPLORER_QUANTUM: "0" }, 770101)).toBeNull();
  });
  it("is off where the chain has none, and 1 there stops the server", () => {
    expect(parseQuantum({}, 770102)).toBeNull();
    expect(parseQuantum({ EXPLORER_QUANTUM: "0" }, 770102)).toBeNull();
    expect(() => parseQuantum({ EXPLORER_QUANTUM: "1" }, 770102)).toThrow(QuantumSettingError);
  });
  it("stops the server, naming the setting, for any other value", () => {
    expect(() => parseQuantum({ EXPLORER_QUANTUM: "yes" }, 770101)).toThrow(/EXPLORER_QUANTUM/);
  });
  it("reaches the config, where a wrong value is a ConfigError", () => {
    const load = (env: Record<string, string> = {}) => loadConfig({ PINS_FILE: "/p", READER_PARTY: "reader::1220ab", ...env }, () => `chain_id=770101\nprogramVK=0x${"ab".repeat(32)}\nrootC=0x${"cd".repeat(32)}\n`);
    expect(load().quantum).toBe(quantumFor(770101));
    expect(load({ EXPLORER_QUANTUM: "0" }).quantum).toBeNull();
    expect(load({ CHAIN_ID: "770102" }).quantum).toBeNull();
    expect(() => load({ EXPLORER_QUANTUM: "maybe" })).toThrow(ConfigError);
    expect(() => load({ CHAIN_ID: "5", EXPLORER_QUANTUM: "1" })).toThrow(/no post-quantum deployment/);
  });
});

describe("the ML-DSA precompiles from the chain's own settings", () => {
  const row = (address: string, name: string, baseGas: number, perWordGas: number, liveSince: string, priceSince: string, later: { since: string; baseGas: number; perWordGas: number }[]) => ({ address, name, baseGas, perWordGas, liveSince, priceSince, later });
  const A12 = "0x0000000000000000000000000000000000000012", A13 = "0x0000000000000000000000000000000000000013", A14 = "0x0000000000000000000000000000000000000014";

  it("prices a block by the entry of its own time: before T the 12-07 prices, with the release's prices scheduled and no 0x14", () => {
    expect(mlDsaAt(V1, T - 1)).toEqual([
      row(A12, "ML-DSA-44", 39168, 42, "2026-12-07T13:42:00Z", "2026-12-07T13:42:00Z", [{ since: "2026-12-12T09:00:00Z", baseGas: 24057, perWordGas: 6 }]),
      row(A13, "ML-DSA-65", 65720, 42, "2026-12-07T13:42:00Z", "2026-12-07T13:42:00Z", [{ since: "2026-12-12T09:00:00Z", baseGas: 37380, perWordGas: 6 }]),
    ]);
  });

  it("prices a block at T by the release's entry, with 0x14 from the same moment and nothing scheduled", () => {
    expect(mlDsaAt(V1, T)).toEqual([
      row(A12, "ML-DSA-44", 24057, 6, "2026-12-07T13:42:00Z", "2026-12-12T09:00:00Z", []),
      row(A13, "ML-DSA-65", 37380, 6, "2026-12-07T13:42:00Z", "2026-12-12T09:00:00Z", []),
      row(A14, "ML-DSA-87", 56743, 6, "2026-12-12T09:00:00Z", "2026-12-12T09:00:00Z", []),
    ]);
    expect(mlDsaAt(V1, T + 1_000_000).map((r) => r.baseGas)).toEqual([24057, 37380, 56743]);
  });

  it("has no row before the precompiles exist", () => {
    expect(mlDsaAt(V1, V1.time - 1)).toEqual([]);
    expect(mlDsaAt(V1, 0)).toEqual([]);
  });

  it("lists every later entry, in order, and starts 0x14 at time87 on its own price", () => {
    const s = { time: 100, time87: 300, entries: [
      { time: 100, base44: 1, base65: 2, base87: 9, perWord: 5 }, { time: 200, base44: 11, base65: 12, base87: 19, perWord: 6 }, { time: 400, base44: 21, base65: 22, base87: 29, perWord: 7 },
    ] };
    expect(mlDsaAt(s, 250).map((r) => [r.name, r.baseGas, r.perWordGas, r.priceSince, r.later.map((l) => [l.since, l.baseGas, l.perWordGas])])).toEqual([
      ["ML-DSA-44", 11, 6, "1970-01-01T00:03:20Z", [["1970-01-01T00:06:40Z", 21, 7]]],
      ["ML-DSA-65", 12, 6, "1970-01-01T00:03:20Z", [["1970-01-01T00:06:40Z", 22, 7]]],
    ]);
    expect(mlDsaAt(s, 300).map((r) => [r.name, r.baseGas, r.liveSince])).toEqual([["ML-DSA-44", 11, "1970-01-01T00:01:40Z"], ["ML-DSA-65", 12, "1970-01-01T00:01:40Z"], ["ML-DSA-87", 19, "1970-01-01T00:05:00Z"]]);
  });

  it("has no 0x14 on a chain whose settings carry no ML-DSA-87", () => {
    const s = { time: 100, time87: null, entries: [{ time: 100, base44: 1, base65: 2, base87: null, perWord: 5 }] };
    expect(mlDsaAt(s, 10_000).map((r) => r.name)).toEqual(["ML-DSA-44", "ML-DSA-65"]);
  });

  it("reads the time of the head from reth's newest block, and says null where reth cannot be read", async () => {
    const at = (timestamp: number) => ({ block: async (id: string) => (id === "latest" ? { timestamp } : null) }) as never;
    expect((await mlDsaAtHead(V1, null, at(T - 1)))!.map((r) => r.baseGas)).toEqual([39168, 65720]);
    expect((await mlDsaAtHead(V1, null, at(T)))!.map((r) => r.baseGas)).toEqual([24057, 37380, 56743]);
    expect(await mlDsaAtHead(V1, null, { block: async () => { throw new Error("down"); } } as never)).toBeNull();
    expect(await mlDsaAtHead(V1, null, { block: async () => null } as never)).toBeNull();
    // no settings of either family: nothing to price, and reth is not asked
    expect(await mlDsaAtHead(null, null, { block: async () => { throw new Error("asked"); } } as never)).toEqual([]);
  });
});

describe("the SLH-DSA precompiles from the chain's own settings", () => {
  const A15 = "0x0000000000000000000000000000000000000015", A16 = "0x0000000000000000000000000000000000000016", A17 = "0x0000000000000000000000000000000000000017";
  const row = (address: string, name: string, baseGas: number) => ({ address, name, baseGas, perWordGas: 6, liveSince: "1970-01-01T00:01:40Z", priceSince: "1970-01-01T00:01:40Z", later: [] });
  const at = (timestamp: number) => ({ block: async (id: string) => (id === "latest" ? { timestamp } : null) }) as never;

  it("has no row at time - 1, and from time the three sets at their own base, the one price of a word, and no later price", () => {
    expect(slhDsaAt(SLH, SLH.time - 1)).toEqual([]);
    expect(slhDsaAt(SLH, 0)).toEqual([]);
    expect(slhDsaAt(SLH, SLH.time)).toEqual([row(A15, "SLH-DSA-SHA2-128s", 1000), row(A16, "SLH-DSA-SHA2-192s", 2000), row(A17, "SLH-DSA-SHA2-256s", 3000)]);
    expect(slhDsaAt(SLH, SLH.time + 1_000_000).map((r) => r.baseGas)).toEqual([1000, 2000, 3000]);
  });

  it("is read at the head with the ML-DSA rows beside it, each family from its own time, and none of a family whose settings are null", async () => {
    const names = async (ml: typeof V1 | null, slh: typeof SLH | null, t: number) => (await mlDsaAtHead(ml, slh, at(t)))!.map((r) => r.name);
    expect(await names(V1, SLH, SLH.time - 1)).toEqual([]);
    expect(await names(V1, SLH, SLH.time)).toEqual(["SLH-DSA-SHA2-128s", "SLH-DSA-SHA2-192s", "SLH-DSA-SHA2-256s"]);
    expect(await names(V1, SLH, T)).toEqual(["ML-DSA-44", "ML-DSA-65", "ML-DSA-87", "SLH-DSA-SHA2-128s", "SLH-DSA-SHA2-192s", "SLH-DSA-SHA2-256s"]);
    expect(await names(V1, null, T)).toEqual(["ML-DSA-44", "ML-DSA-65", "ML-DSA-87"]);
    expect(await names(null, SLH, T)).toEqual(["SLH-DSA-SHA2-128s", "SLH-DSA-SHA2-192s", "SLH-DSA-SHA2-256s"]);
    expect(await mlDsaAtHead(null, SLH, { block: async () => null } as never)).toBeNull();
  });
});

describe("GENESIS_FILE, the chain's own ML-DSA settings", () => {
  const PINS = `chain_id=770101\nprogramVK=0x${"ab".repeat(32)}\nrootC=0x${"cd".repeat(32)}\n`;
  const load = (genesis: string | null, env: Record<string, string> = {}) =>
    loadConfig({ PINS_FILE: "/p", READER_PARTY: "reader::1220ab", ...(genesis === null ? {} : { GENESIS_FILE: "/g" }), ...env }, (p) => { if (p === "/g" && genesis !== null) return genesis; if (p === "/p") return PINS; throw new Error("no such file"); });

  it("is read once from the config's ostiaMlDsa: its keys are the first entry and its prices the later ones", () => {
    expect(load(JSON.stringify({ config: { ostiaMlDsa: V1_GENESIS }, alloc: {} })).mlDsa).toEqual(V1);
    expect(load(JSON.stringify({ config: { ostiaMlDsa: { time: 5, base44: 1, base65: 2, perWord: 3 } } })).mlDsa).toEqual({ time: 5, time87: null, entries: [{ time: 5, base44: 1, base65: 2, base87: null, perWord: 3 }] });
  });

  it("gives no ML-DSA setting where the file is not named or the genesis has none", () => {
    expect(load(null).mlDsa).toBeNull();
    expect(load(JSON.stringify({ config: {} })).mlDsa).toBeNull();
    expect(load(JSON.stringify({ alloc: {} })).mlDsa).toBeNull();
  });

  it("stops the server, naming GENESIS_FILE, for a file it cannot read or a value that is not a whole number", () => {
    expect(() => load("not json")).toThrow(/GENESIS_FILE \/g cannot be read/);
    expect(() => load(JSON.stringify({ config: { ostiaMlDsa: { ...V1_GENESIS, base65: "65720" } } }))).toThrow(/GENESIS_FILE.*base65/);
    expect(() => load(JSON.stringify({ config: { ostiaMlDsa: { ...V1_GENESIS, prices: [{ time: T, base44: 1, base65: 2, perWord: 3 }] } } }))).toThrow(/base87/);
    expect(() => loadConfig({ PINS_FILE: "/p", READER_PARTY: "reader::1220ab", GENESIS_FILE: "/missing" }, (p) => { if (p === "/p") return PINS; throw new Error("no such file"); })).toThrow(ConfigError);
  });
});
