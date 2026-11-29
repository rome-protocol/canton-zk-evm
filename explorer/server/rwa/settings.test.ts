import { describe, expect, it } from "vitest";
import { loadConfig } from "../config.ts";
import { parseRwa, RwaSettingError } from "./settings.ts";

const A = (n: number) => "0x" + n.toString(16).padStart(2, "0").repeat(20);
const asset = (over: Record<string, unknown> = {}) => ({ token: A(1), gate: A(2), ...over });
const parse = (env: Record<string, string | undefined>) => parseRwa(env);

describe("EXPLORER_RWA", () => {
  it("is off when not set, empty or 0, and the list is then not read at all", () => {
    for (const v of [undefined, "", "0"]) expect(parse({ EXPLORER_RWA: v, EXPLORER_RWA_ASSETS: "{not json" })).toEqual({ on: false, assets: [] });
  });
  it("is on with 1, and with no list names no asset", () => {
    expect(parse({ EXPLORER_RWA: "1" })).toEqual({ on: true, assets: [] });
    expect(parse({ EXPLORER_RWA: "1", EXPLORER_RWA_ASSETS: "  " })).toEqual({ on: true, assets: [] });
  });
  it("refuses any other value, naming the setting", () => {
    expect(() => parse({ EXPLORER_RWA: "yes" })).toThrow(RwaSettingError);
    expect(() => parse({ EXPLORER_RWA: "yes" })).toThrow(/EXPLORER_RWA must be 1 or 0/);
  });
});

describe("EXPLORER_RWA_ASSETS", () => {
  it("reads an asset with its gate, lowercasing the addresses", () => {
    const out = parse({ EXPLORER_RWA: "1", EXPLORER_RWA_ASSETS: JSON.stringify([{ token: "0x" + "AB".repeat(20), gate: A(2) }]) });
    expect(out.assets).toEqual([{ token: "0x" + "ab".repeat(20), gate: A(2), kycProvider: null, chains: [] }]);
  });
  it("reads the KYC provider's name and link, and the other chains with their routes", () => {
    const chain = { name: "Sepolia", rpcUrl: "https://rpc.sepolia.example/", token: A(3), gate: A(4), gateRoute: 1, remoteRoute: 2 };
    const out = parse({ EXPLORER_RWA: "1", EXPLORER_RWA_ASSETS: JSON.stringify([asset({ kycProvider: { name: "Acme KYC", url: "https://kyc.example/start" }, chains: [chain] })]) });
    expect(out.assets[0]!.kycProvider).toEqual({ name: "Acme KYC", url: "https://kyc.example/start" });
    expect(out.assets[0]!.chains).toEqual([{ ...chain, rpcUrl: "https://rpc.sepolia.example", pools: [] }]);
  });
  it("reads a chain that has the issuer's CCIP pools and no gate routes, and a chain that has both", () => {
    const pool = { name: "X Layer testnet", rpcUrl: "https://rpc.xlayer.example", token: A(6), pools: [A(7).toUpperCase().replace("0X", "0x")] };
    const both = { name: "Sepolia", rpcUrl: "https://rpc.sepolia.example", token: A(3), gate: A(4), gateRoute: 1, remoteRoute: 2, pools: [A(8), A(9)] };
    const out = parse({ EXPLORER_RWA: "1", EXPLORER_RWA_ASSETS: JSON.stringify([asset({ chains: [both, pool] })]) });
    expect(out.assets[0]!.chains).toEqual([both, { ...pool, gate: null, gateRoute: null, remoteRoute: null, pools: [A(7)] }]);
  });
  it("takes a provider with a name and no link", () => {
    const out = parse({ EXPLORER_RWA: "1", EXPLORER_RWA_ASSETS: JSON.stringify([asset({ kycProvider: { name: "Rome test KYC" } })]) });
    expect(out.assets[0]!.kycProvider).toEqual({ name: "Rome test KYC", url: null });
  });
  it.each([
    ["not JSON", "{oops"],
    ["not a list", JSON.stringify({ token: A(1) })],
    ["an entry that is not an object", JSON.stringify([7])],
    ["a token that is not an address", JSON.stringify([asset({ token: "0x12" })])],
    ["a gate that is not an address", JSON.stringify([asset({ gate: "gate" })])],
    ["the same token twice", JSON.stringify([asset(), asset({ gate: A(9) })])],
    ["a provider with no name", JSON.stringify([asset({ kycProvider: { url: "https://kyc.example" } })])],
    ["a provider name over 60 characters", JSON.stringify([asset({ kycProvider: { name: "x".repeat(61) } })])],
    ["a provider link that is not https", JSON.stringify([asset({ kycProvider: { name: "K", url: "http://kyc.example" } })])],
    ["a provider link with a user name", JSON.stringify([asset({ kycProvider: { name: "K", url: "https://me@kyc.example" } })])],
    ["a chain with no name", JSON.stringify([asset({ chains: [{ rpcUrl: "https://r.example", token: A(3), gate: A(4), gateRoute: 1, remoteRoute: 1 }] })])],
    ["a chain rpc that is not http or https", JSON.stringify([asset({ chains: [{ name: "S", rpcUrl: "ftp://r.example", token: A(3), gate: A(4), gateRoute: 1, remoteRoute: 1 }] })])],
    ["a route that is not a whole number above 0", JSON.stringify([asset({ chains: [{ name: "S", rpcUrl: "https://r.example", token: A(3), gate: A(4), gateRoute: 0, remoteRoute: 1 }] })])],
    ["a chain with neither a gate nor a pool", JSON.stringify([asset({ chains: [{ name: "S", rpcUrl: "https://r.example", token: A(3) }] })])],
    ["a chain with a gate and no routes", JSON.stringify([asset({ chains: [{ name: "S", rpcUrl: "https://r.example", token: A(3), gate: A(4) }] })])],
    ["a chain with routes and no gate", JSON.stringify([asset({ chains: [{ name: "S", rpcUrl: "https://r.example", token: A(3), pools: [A(5)], gateRoute: 1, remoteRoute: 2 }] })])],
    ["a pool that is not an address", JSON.stringify([asset({ chains: [{ name: "S", rpcUrl: "https://r.example", token: A(3), pools: ["pool"] }] })])],
    ["pools that are not a list", JSON.stringify([asset({ chains: [{ name: "S", rpcUrl: "https://r.example", token: A(3), pools: A(5) }] })])],
    ["the same pool twice", JSON.stringify([asset({ chains: [{ name: "S", rpcUrl: "https://r.example", token: A(3), pools: [A(5), A(5)] }] })])],
    ["a pool that is the chain's gate", JSON.stringify([asset({ chains: [{ name: "S", rpcUrl: "https://r.example", token: A(3), gate: A(4), gateRoute: 1, remoteRoute: 2, pools: [A(4)] }] })])],
    ["more pools than a chain has room for", JSON.stringify([asset({ chains: [{ name: "S", rpcUrl: "https://r.example", token: A(3), pools: Array.from({ length: 11 }, (_, i) => A(20 + i)) }] })])],
    ["a field it does not know", JSON.stringify([asset({ owner: A(5) })])],
  ])("refuses %s, naming the setting", (_, raw) => {
    expect(() => parse({ EXPLORER_RWA: "1", EXPLORER_RWA_ASSETS: raw })).toThrow(/EXPLORER_RWA_ASSETS/);
  });
});

describe("the server's settings", () => {
  const base = { PINS_FILE: "/p", READER_PARTY: "reader::1220ab" };
  const file = () => `programVK=0x${"ab".repeat(32)}\nrootC=0x${"cd".repeat(32)}\n`;
  it("have the view off by default", () => {
    expect(loadConfig(base, file).rwa).toEqual({ on: false, assets: [] });
  });
  it("carry the list when on, and stop the server, naming the setting, on a wrong one", () => {
    expect(loadConfig({ ...base, EXPLORER_RWA: "1", EXPLORER_RWA_ASSETS: JSON.stringify([asset()]) }, file).rwa.assets).toHaveLength(1);
    expect(() => loadConfig({ ...base, EXPLORER_RWA: "1", EXPLORER_RWA_ASSETS: "[7]" }, file)).toThrow(/EXPLORER_RWA_ASSETS/);
    expect(() => loadConfig({ ...base, EXPLORER_RWA: "2" }, file)).toThrow(/EXPLORER_RWA must be 1 or 0/);
  });
});
