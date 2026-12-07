import { existsSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { ACCOUNT_CREATED, makeUrlFor, parseQuantum, quantumFor, QuantumSettingError, USER_OPERATION_EVENT } from "./quantum.ts";
import { ConfigError, loadConfig } from "./config.ts";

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
  it("names the EntryPoint, the factory and the validator, the bundler, and the two ML-DSA precompiles with their gas", () => {
    expect([d.entryPoint, d.factory, d.validator]).toEqual(["0x3727f1a34a72c573f3420713197e5df5e2cf19d2", "0xb7773d6f5bef02e3bf84c5e406f6561368c0558d", "0x650732b07cdb78ecb0fc10c9040a0dd594a6f15b"]);
    expect(d.bundlerUrl).toBe("https://ostia.testnet.romeprotocol.xyz/bundler");
    expect(d.precompiles).toEqual([
      { address: "0x0000000000000000000000000000000000000012", name: "ML-DSA-44", baseGas: 39168, perWordGas: 42 },
      { address: "0x0000000000000000000000000000000000000013", name: "ML-DSA-65", baseGas: 65720, perWordGas: 42 },
    ]);
    expect(d.precompilesLiveSince).toBe("2026-12-07T13:42:00Z");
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
