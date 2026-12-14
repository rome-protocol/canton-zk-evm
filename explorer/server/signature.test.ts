import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { encodeFunctionData } from "viem";
import { ML_DSA_65_SIGNATURE_BYTES, PROOF_VERIFIERS, decodeHandleOps, ecdsaOf, frameProofs, userOpHashOf } from "./signature.ts";
import { decodeFrameTx, sigHash } from "./frame-tx.ts";
import { USER_OPERATION_EVENT, quantumFor } from "./quantum.ts";

/** The real transaction 0xc1d43468…be8c of Ostia TestNet, as the node answered (test/fixtures/handleops-tx.json). */
export const REAL = JSON.parse(readFileSync(new URL("../test/fixtures/handleops-tx.json", import.meta.url), "utf8")) as { transaction: Record<string, string>; receipt: { logs: { address: string; topics: string[]; data: string }[] } };
const d = quantumFor(770101)!;

describe("the input of a handleOps call", () => {
  const ops = decodeHandleOps(REAL.transaction.input!)!;

  it("decodes the real bundle: one operation of the account its init code makes, with an ML-DSA-65 signature", () => {
    expect(ops).toHaveLength(1);
    expect(ops[0]!.sender).toBe("0x7b11297ea5195536935b54c789e7bcb6ab5b8e9a");
    expect(ops[0]!.nonce).toBe(0n);
    expect(ops[0]!.initCode.startsWith(d.factory)).toBe(true);
    expect(ops[0]!.paymasterAndData).toBe("0x");
    expect((ops[0]!.signature.length - 2) / 2).toBe(ML_DSA_65_SIGNATURE_BYTES);
  });

  it("gives the hash the EntryPoint wrote in its UserOperationEvent, computed from the operation alone", () => {
    const event = REAL.receipt.logs.find((l) => l.address === d.entryPoint && l.topics[0] === USER_OPERATION_EVENT)!;
    expect(event).toBeDefined();
    expect(userOpHashOf(ops[0]!, d.entryPoint, 770101)).toBe(event.topics[1]);
    // The chain id is part of the hash.
    expect(userOpHashOf(ops[0]!, d.entryPoint, 1)).not.toBe(event.topics[1]);
  });

  it("gives no hash for an operation whose hash has more in it (a paymaster)", () => {
    expect(userOpHashOf({ ...ops[0]!, paymasterAndData: "0x" + "11".repeat(30) }, d.entryPoint, 770101)).toBeNull();
    expect(userOpHashOf({ ...ops[0]!, initCode: "0x7702" + "00".repeat(20) }, d.entryPoint, 770101)).toBeNull();
  });

  it("is not a bundle for another call or for an input that does not decode", () => {
    expect(decodeHandleOps("0x")).toBeNull();
    expect(decodeHandleOps("0xa9059cbb" + "00".repeat(64))).toBeNull();
    expect(decodeHandleOps("0x765e827f" + "00".repeat(10))).toBeNull();
    expect(decodeHandleOps(REAL.transaction.input!.slice(0, 200))).toBeNull();
  });

  it("round-trips an operation built here", () => {
    const abi = [{ type: "function", name: "handleOps", stateMutability: "nonpayable", inputs: [{ name: "ops", type: "tuple[]", components: [
      { name: "sender", type: "address" }, { name: "nonce", type: "uint256" }, { name: "initCode", type: "bytes" }, { name: "callData", type: "bytes" }, { name: "accountGasLimits", type: "bytes32" },
      { name: "preVerificationGas", type: "uint256" }, { name: "gasFees", type: "bytes32" }, { name: "paymasterAndData", type: "bytes" }, { name: "signature", type: "bytes" }] }, { name: "beneficiary", type: "address" }], outputs: [] }] as const;
    const op = { sender: "0x00000000000000000000000000000000000000ab", nonce: 5n, initCode: "0x", callData: "0x1234", accountGasLimits: `0x${"00".repeat(32)}`, preVerificationGas: 7n, gasFees: `0x${"00".repeat(32)}`, paymasterAndData: "0x", signature: "0xabcd" } as const;
    const got = decodeHandleOps(encodeFunctionData({ abi, functionName: "handleOps", args: [[op, op], "0x0000000000000000000000000000000000000001"] }))!;
    expect(got.map((o) => [o.sender, o.nonce, o.signature])).toEqual([["0x00000000000000000000000000000000000000ab", 5n, "0xabcd"], ["0x00000000000000000000000000000000000000ab", 5n, "0xabcd"]]);
  });
});

describe("a transaction's own signature", () => {
  it("is read from the node's answer: yParity, v, and r and s as 32-byte words", () => {
    expect(ecdsaOf(REAL.transaction)).toEqual({
      yParity: 1, v: "1",
      r: "0xc9040999951ed12a68b49c29825aba1a98d12ba0f25836445da151cc1a19feed",
      s: "0x27cf7d06365ac4e2c27586eabe8078acf87a2b306ebc6c205ae8e22141e5737b",
    });
  });

  it("pads a short r or s to 32 bytes, and takes a legacy transaction's v with no yParity", () => {
    expect(ecdsaOf({ v: "0x1c", r: "0x1", s: "0xff" })).toEqual({ yParity: null, v: "28", r: "0x" + "00".repeat(31) + "01", s: "0x" + "00".repeat(31) + "ff" });
  });

  it("is null when the answer has no signature or a malformed one", () => {
    expect(ecdsaOf({})).toBeNull();
    expect(ecdsaOf({ v: "0x1", r: "0x1" })).toBeNull();
    expect(ecdsaOf({ v: "1", r: "0x1", s: "0x2" })).toBeNull();
    expect(ecdsaOf({ v: "0x1", r: "zz", s: "0x2" })).toBeNull();
    expect(ecdsaOf({ v: "0x1", r: "0x" + "11".repeat(33), s: "0x2" })).toBeNull();
  });
});

describe("the proof frames of a frame transaction", () => {
  const vectors = (file: string) => JSON.parse(readFileSync(new URL(`../../guest/frames/vectors/${file}`, import.meta.url), "utf8"));
  const long = (a: string) => "0x" + a.slice(2).padStart(40, "0");

  it("go to the protocol verifiers of guest/frames (vectors/verifiers.json), entry for entry: address, key size and signature size", () => {
    const rows = vectors("verifiers.json") as { address: string; keyLen: number; sigLen: number }[];
    expect(Object.entries(PROOF_VERIFIERS).map(([a, v]) => [a, v.key, v.signature])).toEqual(rows.map((r) => [long(r.address), r.keyLen, r.sigLen]));
    expect(PROOF_VERIFIERS[long("0x7715")]!.scheme).toBe("SLH-DSA-SHA2-128s");
  });

  it("read the SLH-DSA-SHA2-128s proof of the frame crate's valid claim: the verifier 0x7715, a key of 32 bytes, a signature of 7,856, over the transaction's own hash", () => {
    const claim = (vectors("claims-slh128s.json").claims as { name: string; tx: string; sigHash: string }[]).find((x) => x.name === "c16-128s-valid")!;
    const tx = decodeFrameTx(Buffer.from(claim.tx.slice(2), "hex"));
    expect(sigHash(tx)).toBe(claim.sigHash);
    const [p] = frameProofs(tx, claim.sigHash);
    expect(p).toMatchObject({ frame: 0, scheme: "SLH-DSA-SHA2-128s", verifier: long("0x7715"), signedHash: claim.sigHash });
    expect([(p!.publicKey.length - 2) / 2, (p!.signature.length - 2) / 2]).toEqual([32, 7856]);
  });
});
