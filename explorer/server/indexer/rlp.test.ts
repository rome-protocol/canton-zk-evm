import { describe, expect, it } from "vitest";
import { keccak256, serializeTransaction } from "viem";
import { readFileSync } from "node:fs";
import { IndexerStop } from "./errors.ts";
import { transactionBytes, transactionHashes } from "./rlp.ts";

const SIG = { r: ("0x" + "11".repeat(32)) as `0x${string}`, s: ("0x" + "22".repeat(32)) as `0x${string}` };
const to = ("0x" + "ab".repeat(20)) as `0x${string}`;
const legacy = serializeTransaction({ type: "legacy", chainId: 770101, nonce: 1, gasPrice: 7n, gas: 21000n, to, value: 5n }, { ...SIG, v: 1540239n });
const typed = serializeTransaction({ type: "eip1559", chainId: 770101, nonce: 2, maxFeePerGas: 9n, maxPriorityFeePerGas: 1n, gas: 21000n, to, value: 6n, data: "0x" + "ff".repeat(100) as `0x${string}` }, { ...SIG, yParity: 1 });
const list = (...items: string[]) => {
  // The RLP list of the given items: a legacy one goes in as it is, a typed one as a byte string.
  const enc = (h: string, isLegacy: boolean) => {
    const b = Buffer.from(h.slice(2), "hex");
    if (isLegacy) return b;
    const head = b.length < 56 ? Buffer.from([0x80 + b.length]) : b.length < 256 ? Buffer.from([0xb8, b.length]) : Buffer.from([0xb9, b.length >> 8, b.length & 255]);
    return Buffer.concat([head, b]);
  };
  const body = Buffer.concat(items.map((h) => enc(h, h === legacy)));
  const n = body.length;
  const head = n < 56 ? Buffer.from([0xc0 + n]) : n < 256 ? Buffer.from([0xf8, n]) : Buffer.from([0xf9, n >> 8, n & 255]);
  return Buffer.concat([head, body]).toString("hex");
};

describe("the transactions in a block record", () => {
  const hex = (b: Uint8Array) => "0x" + Buffer.from(b).toString("hex");
  it("are the bytes that are hashed, in order: a legacy one whole, a typed one by its content", () => {
    expect(transactionBytes(Buffer.from(list(legacy, typed, legacy), "hex")).map(hex)).toEqual([legacy, typed, legacy]);
    expect(transactionBytes(new Uint8Array())).toEqual([]);
  });
  it("are refused, as an Error, when the list cannot be read", () => {
    expect(() => transactionBytes(Buffer.from("01", "hex"))).toThrow(/not one RLP list/);
    expect(() => transactionBytes(Buffer.from(list(typed).slice(0, -2), "hex"))).toThrow(/RLP ends/);
  });
});

describe("the transaction hashes in a block record", () => {
  it("is empty for a block with no transactions", () => {
    expect(transactionHashes("", 1)).toEqual([]);
  });

  it("hashes a legacy transaction whole and a typed one by its content, in order", () => {
    expect(transactionHashes(list(legacy, typed, legacy), 1)).toEqual([keccak256(legacy), keccak256(typed), keccak256(legacy)]);
  });

  it("stops, naming check C3, on a list that is cut short or has bytes after it", () => {
    const good = list(legacy, typed);
    for (const bad of [good.slice(0, -4), good + "00", "80", "zz".repeat(3).replace(/z/g, "0")]) {
      expect(() => transactionHashes(bad, 9)).toThrow(IndexerStop);
    }
    try { transactionHashes(good.slice(0, -4), 9); } catch (e) { expect((e as IndexerStop).check).toBe("C3"); expect((e as IndexerStop).block).toBe(9); }
  });
});

describe("the hashes of a type 0x06 (frame) transaction and of a type this indexer does not know", () => {
  const eip = JSON.parse(readFileSync(new URL("../../../guest/frames/vectors/eip8141-transaction-hash-vectors.json", import.meta.url), "utf8")) as { name: string; rawTransaction: string; txHash: string }[];
  const typedList = (...contents: string[]) => list(...contents);

  it("is the EIP's transaction hash, not the Keccak of its bytes, for each of the EIP's five vectors, among transactions of other types", () => {
    for (const v of eip) {
      expect([v.name, transactionHashes(typedList(typed, v.rawTransaction, typed), 1)]).toEqual([v.name, [keccak256(typed), v.txHash, keccak256(typed)]]);
      expect(v.txHash).not.toBe(keccak256(v.rawTransaction as `0x${string}`));
    }
  });

  it("hashes a type it does not know by the Keccak of its bytes and goes on, and does not stop on one", () => {
    const unknown = "0x07c4" + "010203".padEnd(6, "0") + "04";
    expect(transactionHashes(typedList(typed, unknown, legacy), 1)).toEqual([keccak256(typed), keccak256(unknown as `0x${string}`), keccak256(legacy)]);
  });

  it("hashes a type 0x06 that cannot be read by the Keccak of its bytes, which reth's hash will not match: the block stops at check C3, as for any other mismatch", () => {
    const damaged = eip[0]!.rawTransaction.slice(0, -4);
    expect(transactionHashes(typedList(damaged), 1)).toEqual([keccak256(damaged as `0x${string}`)]);
  });
});
