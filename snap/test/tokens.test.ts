import { decodeFunctionData, encodeAbiParameters, getAddress, type Hex } from "viem";
import { describe, expect, it } from "vitest";
import { encodeTransfer, readToken, tokenBalance } from "../src/tokens.ts";
import type { Rpc } from "../src/rpc.ts";

const WT = "0xc221fc4af51caa9d198e70e3cb3b8f3d9d2adc64";
const OWNER = "0x1111111111111111111111111111111111111111";
const str = (s: string): Hex => encodeAbiParameters([{ type: "string" }], [s]);
const word = (n: bigint): Hex => `0x${n.toString(16).padStart(64, "0")}`;

function node(answers: Record<string, Hex | Error>): Rpc {
  return { async request<T>(method: string, params: unknown[] = []) {
    if (method !== "eth_call") throw new Error(`unexpected ${method}`);
    const { data } = params[0] as { to: string; data: Hex };
    const a = answers[data.slice(0, 10)];
    if (a === undefined) throw new Error("execution reverted");
    if (a instanceof Error) throw a;
    return a as T;
  } };
}

describe("ERC-20 reads and the transfer call", () => {
  it("reads a balance", async () => {
    expect(await tokenBalance(node({ "0x70a08231": word(12_345n) }), WT, OWNER)).toBe(12_345n);
  });
  it("reads the symbol and the decimals of a token", async () => {
    expect(await readToken(node({ "0x95d89b41": str("CC"), "0x313ce567": word(10n) }), WT)).toEqual({ symbol: "CC", decimals: 10, address: getAddress(WT) });
  });
  it("reads a symbol kept as bytes32, as some old tokens do", async () => {
    const sym = `0x${Buffer.from("MKR").toString("hex").padEnd(64, "0")}` as Hex;
    expect((await readToken(node({ "0x95d89b41": sym, "0x313ce567": word(18n) }), WT))?.symbol).toBe("MKR");
  });
  it("keeps only plain characters of a symbol, which comes from the token and is not to be trusted", async () => {
    expect((await readToken(node({ "0x95d89b41": str("**tROME** [x](http://a.b)"), "0x313ce567": word(18n) }), WT))?.symbol).toBe("tROMExhttpa.");
  });
  it("is null for an address that is not an ERC-20 token", async () => {
    expect(await readToken(node({}), WT)).toBeNull();
    expect(await readToken(node({ "0x313ce567": "0x" }), WT)).toBeNull();
    expect(await readToken(node({ "0x313ce567": word(300n) }), WT)).toBeNull();
  });
  it("encodes transfer(to, amount)", () => {
    const data = encodeTransfer("0x2222222222222222222222222222222222222222", 5n);
    const d = decodeFunctionData({ abi: [{ type: "function", name: "transfer", stateMutability: "nonpayable", inputs: [{ name: "to", type: "address" }, { name: "amount", type: "uint256" }], outputs: [{ type: "bool" }] }], data });
    expect(d.args).toEqual(["0x2222222222222222222222222222222222222222", 5n]);
    expect(data.slice(0, 10)).toBe("0xa9059cbb");
  });
});
