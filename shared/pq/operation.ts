// The UserOperation of one or more calls from a post-quantum account: its nonce, init code on first use, gas and fees. Pure: it reads nothing and signs nothing (send.ts does both).
import type { Address, Hex } from "viem";
import { FACTORY, GAS } from "./ostia.ts";
import { executeCalls, initCodeFor, type Execution, type UserOp } from "./userop.ts";

/** The gas of an ERC-20 approve when it cannot be estimated (it is estimated on its own whenever it can). */
export const APPROVE_GAS = 100_000n;
/** What the account's execute and the EntryPoint's accounting add around the calls (the Snap's figure). */
const OVERHEAD = 80_000n;
/** An estimate is sent with this margin (13/10), as every other send of Ostia's apps. */
const MARGIN = { n: 13n, d: 10n } as const;
/** maxFeePerGas is 1.3 x the node's gas price and the tip is the gas price itself: the shape of the live check that the chain accepted. */
const FEE = { n: 13n, d: 10n } as const;
/** Calldata is paid for by the bundler's pre-verification gas: 16 gas a byte on top of the reference figure (which covers the signature and a small call). */
const CALLDATA_GAS = 16n;

const hex = (n: bigint): string => `0x${n.toString(16)}`;

/** The call gas of an operation: each call's own estimate with the margin, or its fallback when no estimate can be made, plus the overhead; never under the 200,000 floor. */
export function callGasLimit(estimates: readonly (bigint | null)[], fallbacks: readonly bigint[]): bigint {
  let sum = OVERHEAD;
  estimates.forEach((e, i) => { sum += e === null ? fallbacks[i] ?? 0n : (e * MARGIN.n) / MARGIN.d; });
  return sum > GAS.call ? sum : GAS.call;
}

export interface OperationInput {
  account: Address;
  /** The ML-DSA-65 public key, hex: it goes into the init code while the account has no code. */
  publicKey: Hex;
  deployed: boolean;
  nonce: bigint;
  calls: readonly Execution[];
  callGas: bigint;
  /** The node's gas price, in wei. */
  gasPrice: bigint;
}

/** The unsigned operation (signature "0x"): the calls in one execute (one call: the single mode, several: the batch), the init code while the account is not deployed, and the gas of a real run on TestNet (first use: the first-use figures). */
export function buildOperation(i: OperationInput): UserOp {
  const callData = executeCalls(i.calls);
  const bytes = BigInt((callData.length - 2) / 2);
  return {
    sender: i.account, nonce: hex(i.nonce), initCode: i.deployed ? "0x" : initCodeFor(FACTORY, i.publicKey), callData,
    callGasLimit: hex(i.callGas),
    verificationGasLimit: hex(i.deployed ? GAS.verification : GAS.verificationCreate),
    preVerificationGas: hex((i.deployed ? GAS.preVerification : GAS.preVerificationCreate) + CALLDATA_GAS * bytes),
    maxFeePerGas: hex((i.gasPrice * FEE.n) / FEE.d), maxPriorityFeePerGas: hex(i.gasPrice),
    paymasterAndData: "0x", signature: "0x",
  };
}

/** What the EntryPoint takes from the account as prefund before it runs the operation: every gas limit at the maximum fee. */
export const requiredPrefund = (op: UserOp): bigint => (BigInt(op.callGasLimit) + BigInt(op.verificationGasLimit) + BigInt(op.preVerificationGas)) * BigInt(op.maxFeePerGas);

/** The coin the calls themselves send (a swap from tROME): held on top of the prefund. */
export const totalValue = (calls: readonly Execution[]): bigint => calls.reduce((s, c) => s + c.value, 0n);
