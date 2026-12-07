import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { decodeFunctionData, type Address, type Hex } from "viem";
import { keyFromSeed } from "../../shared/pq/signer.ts";
import { signHash } from "../src/account.ts";
import { makeChain } from "../src/chain.ts";
import { CHAIN_ID, ENTRY_POINT, FACTORY, RPC_URL, SCOPE } from "../src/config.ts";
import { executeCallData, userOpHash, type PackedUserOp } from "../src/userop.ts";

// The Snap's operation code is the shared code (shared/pq): the real operation's key check is in shared/pq/userop.test.ts; here the Snap's own import paths are shown to reach it.
const fx = JSON.parse(readFileSync(new URL("../../shared/pq/real-op.json", import.meta.url), "utf8")) as { userOpHash: Hex; handleOpsInput: Hex };

describe("the Snap's paths to the shared code", () => {
  it("rebuilds the real operation's hash and callData through the Snap's modules", () => {
    const HANDLE_OPS = [{ type: "function", name: "handleOps", stateMutability: "nonpayable", inputs: [{ name: "ops", type: "tuple[]", components: [
      { name: "sender", type: "address" }, { name: "nonce", type: "uint256" }, { name: "initCode", type: "bytes" }, { name: "callData", type: "bytes" },
      { name: "accountGasLimits", type: "bytes32" }, { name: "preVerificationGas", type: "uint256" }, { name: "gasFees", type: "bytes32" }, { name: "paymasterAndData", type: "bytes" }, { name: "signature", type: "bytes" }] },
      { name: "beneficiary", type: "address" }], outputs: [] }] as const;
    const op = (decodeFunctionData({ abi: HANDLE_OPS, data: fx.handleOpsInput }).args as readonly [readonly PackedUserOp[], Address])[0][0]!;
    expect(userOpHash(op, ENTRY_POINT, CHAIN_ID)).toBe(fx.userOpHash);
    expect(executeCallData("0x000000000000000000000000000000000000dEaD", 1_000_000_000_000n, "0x")).toBe(op.callData);
  });
  it("signs from a seed, and the settings are the deployment's", () => {
    expect(signHash(new Uint8Array(32).fill(3), fx.userOpHash).length).toBe(2 + 3309 * 2);
    expect(keyFromSeed(new Uint8Array(32).fill(3)).publicKey.length).toBe(1952);
    expect(SCOPE).toBe("eip155:770101");
    expect(FACTORY).toBe("0xb7773d6f5bef02e3bf84c5e406f6561368c0558d");
    expect(RPC_URL).toMatch(/^https?:\/\//);
    expect(typeof makeChain).toBe("function");
  });
});
