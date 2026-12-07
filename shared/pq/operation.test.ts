import { hexToBytes, type Hex } from "viem";
import { describe, expect, it } from "vitest";
import { GAS, FACTORY } from "./ostia.ts";
import { APPROVE_GAS, buildOperation, callGasLimit, requiredPrefund, totalValue } from "./operation.ts";
import { executeCalls, initCodeFor, packUserOp, type Execution } from "./userop.ts";

const ACCOUNT = "0x501C4f5E72CFaf9302c95C2530a695dFEd1514cD" as const;
const PK = `0x${"ab".repeat(1952)}` as const;
const A = "0x00000000000000000000000000000000000000aa" as const, B = "0x00000000000000000000000000000000000000bb" as const;
const approve: Execution = { to: A, value: 0n, data: "0x095ea7b3" };
const swap: Execution = { to: B, value: 5n, data: "0x7ff36ab5" };
const GWEI = 10n ** 9n;
const base = { account: ACCOUNT, publicKey: PK, deployed: true, nonce: 3n, gasPrice: 400n * GWEI };

describe("the call gas", () => {
  it("is the estimates with the margin (x1.3) plus the execute overhead, never under the 200,000 floor", () => {
    expect(callGasLimit([1_000_000n], [0n])).toBe(1_300_000n + 80_000n);
    expect(callGasLimit([10_000n], [0n])).toBe(GAS.call);
  });
  it("uses the fallback of each call that has no estimate (a swap after its approve in the same batch cannot be estimated yet)", () => {
    expect(callGasLimit([null, null], [APPROVE_GAS, 300_000n])).toBe(APPROVE_GAS + 300_000n + 80_000n);
    expect(callGasLimit([200_000n, null], [APPROVE_GAS, 300_000n])).toBe(260_000n + 300_000n + 80_000n);
  });
});

describe("the operation of a deployed account", () => {
  const op = buildOperation({ ...base, calls: [swap], callGas: 300_000n });
  it("has the nonce, no init code, no paymaster and the reference verification gas", () => {
    expect(op.sender).toBe(ACCOUNT);
    expect(op.nonce).toBe("0x3");
    expect(op.initCode).toBe("0x");
    expect(op.paymasterAndData).toBe("0x");
    expect(BigInt(op.verificationGasLimit)).toBe(GAS.verification);
    expect(BigInt(op.callGasLimit)).toBe(300_000n);
  });
  it("covers the signature in the pre-verification gas (the bundler needs at least 120,060) and the call data", () => {
    const pre = BigInt(op.preVerificationGas);
    expect(pre).toBeGreaterThanOrEqual(GAS.preVerification);
    expect(pre).toBeLessThan(GAS.preVerification + 20_000n);
  });
  it("prices the fee at 1.3 x the gas price, with the tip at the gas price (the live check's shape)", () => {
    expect(BigInt(op.maxFeePerGas)).toBe(520n * GWEI);
    expect(BigInt(op.maxPriorityFeePerGas)).toBe(400n * GWEI);
  });
  it("is unsigned", () => { expect(op.signature).toBe("0x"); });
  it("packs (every field fits the EntryPoint's words)", () => { expect(() => packUserOp(op)).not.toThrow(); });
  it("takes one call as the single mode", () => { expect(op.callData).toBe(executeCalls([swap])); });
});

describe("the first operation of an account", () => {
  const op = buildOperation({ ...base, deployed: false, nonce: 0n, calls: [approve, swap], callGas: 400_000n });
  it("carries the init code (the factory, then createAccount(publicKey)) and the first-use gas", () => {
    expect(op.initCode).toBe(initCodeFor(FACTORY, PK));
    expect(BigInt(op.verificationGasLimit)).toBe(GAS.verificationCreate);
    expect(BigInt(op.preVerificationGas)).toBeGreaterThanOrEqual(GAS.preVerificationCreate);
    expect(op.nonce).toBe("0x0");
  });
  it("batches approve and swap in one execute (batch mode, in order)", () => {
    expect(op.callData).toBe(executeCalls([approve, swap]));
    expect(hexToBytes(op.callData as Hex).length).toBeGreaterThan(hexToBytes(executeCalls([swap])).length);
  });
  it("refuses an empty batch", () => {
    expect(() => buildOperation({ ...base, calls: [], callGas: 1n })).toThrow(/at least one/);
  });
});

describe("what the account must hold", () => {
  it("is the EntryPoint's prefund: (call + verification + preVerification gas) x maxFeePerGas, plus the coin the calls send", () => {
    const op = buildOperation({ ...base, calls: [swap], callGas: 300_000n });
    const gas = BigInt(op.callGasLimit) + BigInt(op.verificationGasLimit) + BigInt(op.preVerificationGas);
    expect(requiredPrefund(op)).toBe(gas * 520n * GWEI);
    expect(totalValue([approve, swap, swap])).toBe(10n);
  });
});
