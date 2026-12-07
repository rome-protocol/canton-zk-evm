import { readFileSync } from "node:fs";
import { decodeAbiParameters, decodeFunctionData, encodeFunctionData, hashTypedData, hexToBytes, type Address, type Hex } from "viem";
import { describe, expect, it } from "vitest";
import { ml_dsa65 } from "@noble/post-quantum/ml-dsa.js";
import { keyFromSeed, SIGNATURE_BYTES } from "./signer.ts";
import { signHash } from "./account.ts";
import { ENTRY_POINT, FACTORY, CHAIN_ID } from "./ostia.ts";
import { DUMMY_SIGNATURE, checkSignatureLayout, executeBatchCallData, executeCallData, executeCalls, executionCalldata, initCodeFor, packUserOp, userOpHash, type PackedUserOp, type UserOp } from "./userop.ts";

// The real operation of Ostia TestNet (2026-12-07): the bundle transaction's input as the chain holds it. shared/pq/real-op.json.
const fx = JSON.parse(readFileSync(new URL("./real-op.json", import.meta.url), "utf8")) as { chainId: number; entryPoint: Address; userOpHash: Hex; handleOpsInput: Hex; event: { topics: Hex[] } };

const OP = { name: "PackedUserOperation", type: "tuple", components: [
  { name: "sender", type: "address" }, { name: "nonce", type: "uint256" }, { name: "initCode", type: "bytes" }, { name: "callData", type: "bytes" },
  { name: "accountGasLimits", type: "bytes32" }, { name: "preVerificationGas", type: "uint256" }, { name: "gasFees", type: "bytes32" }, { name: "paymasterAndData", type: "bytes" }, { name: "signature", type: "bytes" }] } as const;
const HANDLE_OPS = [{ type: "function", name: "handleOps", stateMutability: "nonpayable", inputs: [{ name: "ops", type: "tuple[]", components: OP.components }, { name: "beneficiary", type: "address" }], outputs: [] }] as const;

const decoded = decodeFunctionData({ abi: HANDLE_OPS, data: fx.handleOpsInput });
const onChain = (decoded.args as readonly [readonly PackedUserOp[], Address])[0][0]!;
/** The operation the way MetaMask hands it to a Snap (unpacked, EthUserOperation), rebuilt from the on-chain fields. */
const unpack = (p: PackedUserOp): UserOp => ({
  sender: p.sender, nonce: `0x${p.nonce.toString(16)}`, initCode: p.initCode, callData: p.callData,
  verificationGasLimit: `0x${BigInt(`0x${p.accountGasLimits.slice(2, 34)}`).toString(16)}`, callGasLimit: `0x${BigInt(`0x${p.accountGasLimits.slice(34)}`).toString(16)}`,
  preVerificationGas: `0x${p.preVerificationGas.toString(16)}`,
  maxPriorityFeePerGas: `0x${BigInt(`0x${p.gasFees.slice(2, 34)}`).toString(16)}`, maxFeePerGas: `0x${BigInt(`0x${p.gasFees.slice(34)}`).toString(16)}`,
  paymasterAndData: p.paymasterAndData, signature: p.signature,
});

describe("the real operation of Ostia TestNet (the key check)", () => {
  it("is the one the EntryPoint logged", () => {
    expect(fx.event.topics[1]).toBe(fx.userOpHash);
    expect(fx.chainId).toBe(CHAIN_ID);
    expect(fx.entryPoint.toLowerCase()).toBe(ENTRY_POINT);
    expect(onChain.sender).toBe("0x501C4f5E72CFaf9302c95C2530a695dFEd1514cD");
    expect(onChain.nonce).toBe(1n);
  });

  it("gives the same userOpHash from the on-chain fields", () => {
    expect(userOpHash(onChain, ENTRY_POINT, CHAIN_ID)).toBe(fx.userOpHash);
  });

  it("gives the same userOpHash from the operation as MetaMask hands it over (unpacked, then packed by the Snap)", () => {
    const packed = packUserOp(unpack(onChain));
    expect(userOpHash(packed, ENTRY_POINT, CHAIN_ID)).toBe(fx.userOpHash);
  });

  it("packs byte for byte: every packed field, and the whole handleOps calldata, equal the chain's", () => {
    const packed = packUserOp(unpack(onChain));
    expect(packed.accountGasLimits).toBe(onChain.accountGasLimits);
    expect(packed.gasFees).toBe(onChain.gasFees);
    expect(packed.preVerificationGas).toBe(onChain.preVerificationGas);
    expect(packed.sender).toBe(onChain.sender);
    expect(packed.callData).toBe(onChain.callData);
    const again = encodeFunctionData({ abi: HANDLE_OPS, functionName: "handleOps", args: [[{ ...packed }], decoded.args[1] as Address] });
    expect(again).toBe(fx.handleOpsInput);
  });

  it("rebuilds the account's callData: execute(0, to || value || data) of a real run (1e12 wei to 0x...dEaD)", () => {
    expect(executeCallData("0x000000000000000000000000000000000000dEaD", 1_000_000_000_000n, "0x")).toBe(onChain.callData);
  });

  it("has the signature layout the validator takes: 3,309 raw bytes, nothing around them", () => {
    expect(hexToBytes(checkSignatureLayout(onChain.signature)).length).toBe(SIGNATURE_BYTES);
  });
});

describe("userOpHash", () => {
  it("equals an independent EIP-712 hash of the same operation (viem), for the real operation and for one with an init code", () => {
    const withInit: PackedUserOp = { ...onChain, nonce: 0n, initCode: initCodeFor(FACTORY, `0x${"ab".repeat(1952)}`), signature: "0x" };
    for (const op of [onChain, withInit]) {
      const typed = hashTypedData({
        domain: { name: "ERC4337", version: "1", chainId: CHAIN_ID, verifyingContract: ENTRY_POINT },
        types: { PackedUserOperation: [
          { name: "sender", type: "address" }, { name: "nonce", type: "uint256" }, { name: "initCode", type: "bytes" }, { name: "callData", type: "bytes" },
          { name: "accountGasLimits", type: "bytes32" }, { name: "preVerificationGas", type: "uint256" }, { name: "gasFees", type: "bytes32" }, { name: "paymasterAndData", type: "bytes" }] },
        primaryType: "PackedUserOperation",
        message: { sender: op.sender, nonce: op.nonce, initCode: op.initCode, callData: op.callData, accountGasLimits: op.accountGasLimits, preVerificationGas: op.preVerificationGas, gasFees: op.gasFees, paymasterAndData: op.paymasterAndData },
      });
      expect(userOpHash(op, ENTRY_POINT, CHAIN_ID)).toBe(typed);
    }
  });

  it("does not depend on the signature, and depends on the chain and the EntryPoint", () => {
    const h = userOpHash(onChain, ENTRY_POINT, CHAIN_ID);
    expect(userOpHash({ ...onChain, signature: "0x" }, ENTRY_POINT, CHAIN_ID)).toBe(h);
    expect(userOpHash(onChain, ENTRY_POINT, CHAIN_ID + 1)).not.toBe(h);
    expect(userOpHash(onChain, "0x4337084D9E255Ff0702461CF8895CE9E3b5Ff108", CHAIN_ID)).not.toBe(h);
  });

  it("refuses what v0.9 hashes differently: a paymaster, an EIP-7702 init code", () => {
    expect(() => userOpHash({ ...onChain, paymasterAndData: "0x01" }, ENTRY_POINT, CHAIN_ID)).toThrow(/paymaster/);
    expect(() => userOpHash({ ...onChain, initCode: `0x7702${"00".repeat(18)}` }, ENTRY_POINT, CHAIN_ID)).toThrow(/7702/);
  });
});

describe("packing", () => {
  const base: UserOp = unpack(onChain);
  it("puts verification then call gas, and priority then max fee, in 16 bytes each", () => {
    const p = packUserOp({ ...base, verificationGasLimit: "0x2", callGasLimit: "0x1", maxPriorityFeePerGas: "0x4", maxFeePerGas: "0x3" });
    expect(p.accountGasLimits).toBe(`0x${"0".repeat(31)}2${"0".repeat(31)}1`);
    expect(p.gasFees).toBe(`0x${"0".repeat(31)}4${"0".repeat(31)}3`);
  });
  it("refuses a value that does not fit, a number that is not hex, and bytes that are not", () => {
    expect(() => packUserOp({ ...base, callGasLimit: `0x1${"0".repeat(32)}` })).toThrow(/16 bytes/);
    expect(() => packUserOp({ ...base, nonce: "1" })).toThrow(/hex number/);
    expect(() => packUserOp({ ...base, callData: "0xabc" })).toThrow(/hex bytes/);
  });
  it("lays out execute data as to (20) || value (32) || data", () => {
    const to = "0x000000000000000000000000000000000000dEaD";
    expect(executionCalldata(to, 5n, "0xaabb")).toBe(`0x${to.slice(2).toLowerCase()}${"0".repeat(63)}5aabb`);
  });
  it("builds the init code as the factory then createAccount(publicKey)", () => {
    const key = keyFromSeed(new Uint8Array(32).fill(7));
    const code = initCodeFor(FACTORY, `0x${Buffer.from(key.publicKey).toString("hex")}`);
    expect(code.startsWith(FACTORY)).toBe(true);
    expect(code.slice(42, 50)).toBe(encodeFunctionData({ abi: [{ type: "function", name: "createAccount", stateMutability: "nonpayable", inputs: [{ name: "publicKey", type: "bytes" }], outputs: [{ type: "address" }] }], functionName: "createAccount", args: ["0x"] }).slice(2, 10));
  });
  it("has a dummy signature of the real size", () => {
    expect(hexToBytes(DUMMY_SIGNATURE).length).toBe(SIGNATURE_BYTES);
  });
});

describe("the signature", () => {
  const seed = Uint8Array.from({ length: 32 }, (_, i) => i);
  it("is ML-DSA-65 over the 32-byte userOpHash (empty context), 3,309 bytes, and verifies with the seed's public key", () => {
    const hash = userOpHash(onChain, ENTRY_POINT, CHAIN_ID);
    const sig = signHash(keyFromSeed(seed), hash);
    expect(hexToBytes(sig).length).toBe(3309);
    expect(ml_dsa65.verify(hexToBytes(sig), hexToBytes(hash), keyFromSeed(seed).publicKey)).toBe(true);
    expect(ml_dsa65.verify(hexToBytes(sig), hexToBytes(userOpHash(onChain, ENTRY_POINT, CHAIN_ID + 1)), keyFromSeed(seed).publicKey)).toBe(false);
  });
});

describe("the batch execute (ERC-7579 batch mode)", () => {
  const A = "0x00000000000000000000000000000000000000aa" as const, B = "0x00000000000000000000000000000000000000bb" as const;
  const EXECUTE = [{ type: "function", name: "execute", stateMutability: "payable", inputs: [{ name: "mode", type: "bytes32" }, { name: "executionCalldata", type: "bytes" }], outputs: [] }] as const;
  const EXECUTIONS = [{ type: "tuple[]", components: [{ name: "target", type: "address" }, { name: "value", type: "uint256" }, { name: "callData", type: "bytes" }] }] as const;
  const calls = [{ to: A, value: 0n, data: "0x095ea7b3" as Hex }, { to: B, value: 7n, data: "0xdeadbeef" as Hex }];

  it("is execute(mode 0x01 then zeros, abi.encode(Execution[])), the calls in order", () => {
    const d = decodeFunctionData({ abi: EXECUTE, data: executeBatchCallData(calls) });
    expect(d.args![0]).toBe(`0x01${"00".repeat(31)}`);
    const [list] = decodeAbiParameters(EXECUTIONS, d.args![1] as Hex);
    expect(list.map((e) => [e.target.toLowerCase(), e.value, e.callData])).toEqual([[A, 0n, "0x095ea7b3"], [B, 7n, "0xdeadbeef"]]);
  });

  it("executeCalls: one call is the single mode of the real operation, several are the batch, none is refused", () => {
    expect(executeCalls([{ to: "0x000000000000000000000000000000000000dEaD", value: 1_000_000_000_000n, data: "0x" }])).toBe(onChain.callData);
    expect(executeCalls(calls)).toBe(executeBatchCallData(calls));
    expect(() => executeCalls([])).toThrow(/at least one/);
  });

  it("refuses a value that does not fit in 32 bytes", () => {
    expect(() => executeBatchCallData([{ to: A, value: 1n << 256n, data: "0x" }, calls[1]!])).toThrow();
  });
});
