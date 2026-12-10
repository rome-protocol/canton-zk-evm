import { describe, expect, it } from "vitest";
import { existsSync, readFileSync } from "node:fs";
import { keccak256, type Hex } from "viem";
import { anchors, decodeFrameTx, feeTerms, FrameTxError, frameTxFromJson, otherTxFields, sigHash, staticCheck, txHash, txHashFromDigests } from "./frame-tx.ts";

const FIXTURES = new URL("../test/fixtures/frames/", import.meta.url);
const read = (name: string) => JSON.parse(readFileSync(new URL(name, FIXTURES), "utf8")) as never;

interface EipVector { name: string; rawTransaction: Hex; sigHash: Hex; proofDigests: Hex[]; witnessHash: Hex; txHash: Hex; partial?: { signingPreimage: Hex } }
const eip: EipVector[] = read("eip8141-transaction-hash-vectors.json");
const core = read("frames.json") as {
  chainId: number;
  hash: { name: string; tx: Hex; sigHash: Hex; proofDigests: Hex[]; witnessHash: Hex; txHash: Hex }[];
  decode: { name: string; tx: Hex; error: string | null }[];
  static: { name: string; tx: Hex; expect: { error?: string; anchors?: { intrinsic: number; floor: number; standard: number; maxGas: number } } }[];
  fees: { name: string; tx: Hex; baseFee: Hex; expect: { error?: string; requiredMaxFee?: Hex; maxPriorityFee?: Hex; gasPrice?: Hex } }[];
};
const bytes = (h: string) => Uint8Array.from(Buffer.from(h.slice(2), "hex"));
const code = (f: () => unknown): string | null => { try { f(); return null; } catch (e) { if (e instanceof FrameTxError) return e.code; throw e; } };

describe("the EIP's hash vectors, read with this reader's own RLP", () => {
  for (const v of eip) {
    it(`${v.name}: the signature hash, the witness hash and the transaction hash`, () => {
      const tx = decodeFrameTx(bytes(v.rawTransaction));
      expect(sigHash(tx)).toBe(v.sigHash);
      const digests = tx.frames.filter((f) => f.mode === 3).map((f) => keccak256(f.data.subarray(64)));
      expect(digests).toEqual(v.proofDigests);
      expect(txHash(tx)).toBe(v.txHash);
      // A stripped transaction (its signature hash and the digests of its proofs) keeps its hash.
      expect(txHashFromDigests(v.sigHash, v.proofDigests)).toBe(v.txHash);
    });
  }
});

describe("the core crate's vector file", () => {
  it("is the file of the core crate, byte for byte, when the checkout has the crate", () => {
    for (const name of ["eip8141-transaction-hash-vectors.json", "frames.json"]) {
      const original = new URL(`../../guest/frames/vectors/${name}`, import.meta.url);
      if (existsSync(original)) expect(readFileSync(new URL(name, FIXTURES)).equals(readFileSync(original))).toBe(true);
    }
  });

  it("gives the same hashes as the core crate for its eight cases", () => {
    expect(core.hash.length).toBeGreaterThanOrEqual(8);
    for (const v of core.hash) {
      const tx = decodeFrameTx(bytes(v.tx));
      expect([v.name, sigHash(tx)]).toEqual([v.name, v.sigHash]);
      expect([v.name, txHash(tx)]).toEqual([v.name, v.txHash]);
    }
  });

  it("refuses what the core crate's decoder refuses, with the same reason, and reads what it reads", () => {
    expect(core.decode.length).toBeGreaterThanOrEqual(45);
    for (const v of core.decode) expect([v.name, code(() => decodeFrameTx(bytes(v.tx)))]).toEqual([v.name, v.error]);
  });

  it("works out the same gas anchors as the core crate for every transaction whose static rules pass", () => {
    const withAnchors = core.static.filter((v) => v.expect.anchors);
    expect(withAnchors.length).toBeGreaterThanOrEqual(18);
    for (const v of withAnchors) {
      const a = anchors(decodeFrameTx(bytes(v.tx)));
      expect([v.name, Number(a.intrinsic), Number(a.floor), Number(a.standard), Number(a.maxGas)])
        .toEqual([v.name, v.expect.anchors!.intrinsic, v.expect.anchors!.floor, v.expect.anchors!.standard, v.expect.anchors!.maxGas]);
    }
  });

  it("works out the same fee terms as the core crate, and refuses a max fee below the base fee's need", () => {
    expect(core.fees.length).toBeGreaterThanOrEqual(9);
    for (const v of core.fees) {
      const tx = decodeFrameTx(bytes(v.tx));
      const base = BigInt(v.baseFee);
      if (v.expect.error) {
        expect([v.name, code(() => feeTerms(tx, anchors(tx).maxGas, base))]).toEqual([v.name, v.expect.error]);
        continue;
      }
      const f = feeTerms(tx, anchors(tx).maxGas, base);
      expect([v.name, f.requiredMaxFee, f.maxPriorityFee, base + f.tipPerGas]).toEqual([v.name, BigInt(v.expect.requiredMaxFee!), BigInt(v.expect.maxPriorityFee!), BigInt(v.expect.gasPrice!)]);
    }
  });
});

describe("where this reader differs from the core crate", () => {
  const good = core.decode.find((v) => v.name === "decodes-a-good-send")!;
  it("reads the sender from the field and recovers nothing", () => {
    const tx = decodeFrameTx(bytes(good.tx));
    expect(tx.sender).toBe("0x" + "11".repeat(20));
    expect(tx.chainId).toBe(BigInt(core.chainId));
  });

  it("does not apply the static rules or the profile: a transaction with no frame, or with a state limit, is read", () => {
    const none = core.static.find((v) => v.name === "c5-frames-0")!;
    expect(decodeFrameTx(bytes(none.tx)).frames).toHaveLength(0);
    const state = core.static.find((v) => v.name === "c13-state-limit-1-in-default")!;
    expect(decodeFrameTx(bytes(state.tx)).frames.some((f) => f.stateLimit > 0n)).toBe(true);
  });

  it("will not hash a transaction with nonce keys, as the core crate will not", () => {
    const keyed = core.static.find((v) => v.name === "c6-nonce-keys-nonempty")!;
    const tx = decodeFrameTx(bytes(keyed.tx));
    expect(tx.nonceKeysLen).toBeGreaterThan(0);
    expect(code(() => sigHash(tx))).toBe("NonceKeysNotEmpty");
  });

  it("does not read a transaction of another type", () => {
    expect(code(() => decodeFrameTx(bytes("0x02c0")))).toBe("WrongType");
  });
});

describe("the static rules, as the core crate applies them", () => {
  it("name the same first broken rule as the crate for every static vector, and none for the ones that pass", () => {
    expect(core.static.length).toBeGreaterThanOrEqual(53);
    const got = core.static.map((v) => {
      let broken: string | null;
      try { broken = staticCheck(decodeFrameTx(bytes(v.tx))); } catch (e) { broken = (e as FrameTxError).code; }
      return [v.name, broken];
    });
    expect(got).toEqual(core.static.map((v) => [v.name, v.expect.error ?? null]));
  });
});

describe("a type 0x06 transaction as the node's JSON-RPC gives it (a frame's mode and flags are numbers, its gas limits quantities)", () => {
  const tx = {
    type: "0x6", chainId: "0x1", nonce: "0x0", from: "0x1111111111111111111111111111111111111111",
    frames: [
      { mode: 3, flags: 0, target: "0x0000000000000000000000000000000000007713", gasLimit: "0x10000", stateGasLimit: "0x0", value: "0x0", data: "0x" + "01".repeat(64) + "ab".repeat(100) },
      { mode: 1, flags: 3, target: null, gasLimit: "0x10000", stateGasLimit: "0x0", value: "0x0", data: "0x" },
      { mode: 2, flags: 0, target: "0x2222222222222222222222222222222222222222", gasLimit: "0x5208", stateGasLimit: "0x0", value: "0x5", data: "0x1234" },
    ],
    maxPriorityFeePerGas: "0x1", maxFee: "0x2540be400", blobVersionedHashes: [],
  };

  it("gives the sender from the field, the gas the transaction may use, and the value its frames move", () => {
    const v = frameTxFromJson(tx);
    expect(v.from).toBe("0x1111111111111111111111111111111111111111");
    expect(v.nonce).toBe(0);
    expect(v.value).toBe(5n);
    // 12,000 + 3 * 475 + 6,000 (a value to another account) + 4 tokens per byte (the claim's 64 bytes, then every proof byte counts 4) + 3 frames' execution limits
    const expected = 12_000 + 3 * 475 + 6_000 + 4 * (64 * 4 + 100 * 4 + 1 * 4 * 0 + 2 * 4) + 0x10000 + 0x10000 + 0x5208;
    expect(v.gas).toBe(expected);
  });

  it("takes `sender` for the field when the node names it so, and refuses a JSON with no sender at all", () => {
    const { from, ...rest } = tx;
    expect(frameTxFromJson({ ...rest, sender: from }).from).toBe(from);
    expect(() => frameTxFromJson(rest)).toThrow(/sender/);
  });

  it("refuses a JSON with no nonce, and one whose nonce is not a quantity, and never reads either as 0", () => {
    const { nonce, ...rest } = tx;
    expect(() => frameTxFromJson(rest)).toThrow(/nonce/);
    expect(() => frameTxFromJson({ ...tx, nonce: null })).toThrow(/nonce/);
    expect(() => frameTxFromJson({ ...tx, nonce: "1" })).toThrow(/nonce/);
  });

  it("uses the node's own `gas` when it gives one", () => {
    expect(frameTxFromJson({ ...tx, gas: "0x1234" }).gas).toBe(0x1234);
  });

  it("reads a mode and flags given as numbers, and also as quantities", () => {
    const quantities = { ...tx, frames: tx.frames.map((f) => ({ ...f, mode: "0x" + f.mode.toString(16), flags: "0x" + f.flags.toString(16) })) };
    expect(frameTxFromJson(quantities)).toEqual(frameTxFromJson(tx));
  });

  it("refuses a mode or flags that is neither a number nor a quantity", () => {
    for (const bad of ["x", "3", -1, 1.5, null, {}]) {
      expect(() => frameTxFromJson({ ...tx, frames: [{ ...tx.frames[0], mode: bad }] })).toThrow(/mode/);
      expect(() => frameTxFromJson({ ...tx, frames: [{ ...tx.frames[0], flags: bad }] })).toThrow(/flags/);
    }
  });

  it("reads a frame's gas limits from `gasLimit` and `stateGasLimit`, and refuses ones that are not quantities", () => {
    const [first] = tx.frames;
    expect(frameTxFromJson({ ...tx, gas: "0x1", frames: [{ ...first, mode: 2, gasLimit: "0x5208", stateGasLimit: "0x7" }] }).gas).toBe(1);
    const without = frameTxFromJson({ ...tx, frames: [{ ...first, mode: 2, data: "0x", gasLimit: "0x5208" }] }).gas;
    expect(without).toBe(12_000 + 475 + 0x5208);
    expect(() => frameTxFromJson({ ...tx, frames: [{ ...first, gasLimit: 21000 }] })).toThrow(/gas/);
    expect(() => frameTxFromJson({ ...tx, frames: [{ ...first, stateGasLimit: "7" }] })).toThrow(/state gas/);
  });
});

describe("the node's own block JSON (node/tests/node_types.rs writes the fixture from its serializer)", () => {
  const fixture = JSON.parse(readFileSync(new URL("node-rpc-block.json", FIXTURES), "utf8")) as {
    block: { transactions: Record<string, unknown>[] }; expect: { from: string; nonce: number; gas: number; value: string; frames: { mode: number; flags: number; gasLimit: number; stateGasLimit: number }[] };
  };
  const tx = fixture.block.transactions[0]!;

  it("gives the sender, nonce, gas and value of the frame transaction", () => {
    const v = frameTxFromJson(tx);
    expect(v).toMatchObject({ from: fixture.expect.from, nonce: fixture.expect.nonce, gas: fixture.expect.gas, value: BigInt(fixture.expect.value) });
    expect(v.value).toBeGreaterThan(0n);
    expect(otherTxFields(tx, 6)).toMatchObject({ from: fixture.expect.from, to: null, nonce: fixture.expect.nonce, gas: fixture.expect.gas, input: "0x" });
  });

  it("has the frames' modes and limits the node wrote, and the anchors of its own `input` give the node's gas", () => {
    expect((tx.frames as Record<string, unknown>[]).map((f) => [f.mode, f.flags])).toEqual(fixture.expect.frames.map((f) => [f.mode, f.flags]));
    const decoded = decodeFrameTx(Buffer.from((tx.input as string).slice(2), "hex"));
    expect(decoded.frames.map((f) => [f.mode, f.flags, Number(f.execLimit), Number(f.stateLimit)])).toEqual(fixture.expect.frames.map((f) => [f.mode, f.flags, f.gasLimit, f.stateGasLimit]));
    expect(Number(anchors(decoded).maxGas)).toBe(fixture.expect.gas);
    const { gas, ...noGas } = tx;
    expect(frameTxFromJson(noGas).gas).toBe(fixture.expect.gas);
  });
});

