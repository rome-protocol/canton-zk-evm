// The Snap sends its own operation: EntryPoint.handleOps([op], beneficiary) as an ordinary transaction signed by the Snap's gas key, the way a bundler would.
// The gas key is an ordinary secp256k1 key. It never signs anything of the account: the account only moves with the ML-DSA-65 signature inside the operation.
import { decodeAbiParameters, decodeFunctionData, encodeFunctionData, toEventSelector, type Address, type Hex } from "viem";
import { privateKeyToAccount } from "viem/accounts";
import { revertWords } from "../../shared/pq/bundler.ts";
import { packedTuple, type PackedUserOp } from "../../shared/pq/userop.ts";
import { CHAIN_ID, ENTRY_POINT } from "./config.ts";
import { plainSendError } from "./plain.ts";

const OPERATION = { type: "tuple", components: [
  { name: "sender", type: "address" }, { name: "nonce", type: "uint256" }, { name: "initCode", type: "bytes" }, { name: "callData", type: "bytes" },
  { name: "accountGasLimits", type: "bytes32" }, { name: "preVerificationGas", type: "uint256" }, { name: "gasFees", type: "bytes32" },
  { name: "paymasterAndData", type: "bytes" }, { name: "signature", type: "bytes" },
] } as const;

export const ENTRY_POINT_ABI = [
  { type: "function", name: "handleOps", stateMutability: "nonpayable", outputs: [], inputs: [{ name: "ops", type: "tuple[]", components: OPERATION.components }, { name: "beneficiary", type: "address" }] },
  { type: "function", name: "depositTo", stateMutability: "payable", outputs: [], inputs: [{ name: "account", type: "address" }] },
  { type: "function", name: "withdrawTo", stateMutability: "nonpayable", outputs: [], inputs: [{ name: "to", type: "address" }, { name: "amount", type: "uint256" }] },
] as const;

/** The calldata of EntryPoint.handleOps([op], beneficiary): the unused fee of the operation goes to the beneficiary, which is the gas address. */
export const encodeHandleOps = (op: PackedUserOp, beneficiary: Address): Hex =>
  encodeFunctionData({ abi: ENTRY_POINT_ABI, functionName: "handleOps", args: [[{ ...asObject(op) }], beneficiary] });

const asObject = (op: PackedUserOp) => { const [sender, nonce, initCode, callData, accountGasLimits, preVerificationGas, gasFees, paymasterAndData, signature] = packedTuple(op); return { sender, nonce, initCode, callData, accountGasLimits, preVerificationGas, gasFees, paymasterAndData, signature }; };

export function decodeHandleOps(data: Hex): { ops: readonly PackedUserOp[]; beneficiary: Address } {
  const { args } = decodeFunctionData({ abi: ENTRY_POINT_ABI, data });
  if (!args || args.length !== 2) throw new Error("That is not a handleOps call.");
  return { ops: args[0] as readonly PackedUserOp[], beneficiary: args[1] as Address };
}

/** EntryPoint.depositTo(account): a payment into the account's fee deposit, which only the account can take out again. */
export const encodeDepositTo = (account: Address): Hex => encodeFunctionData({ abi: ENTRY_POINT_ABI, functionName: "depositTo", args: [account] });

/** EntryPoint.withdrawTo(to, amount): the account's own call that takes what its fee deposit holds out to an address. */
export const encodeWithdrawTo = (to: Address, amount: bigint): Hex => encodeFunctionData({ abi: ENTRY_POINT_ABI, functionName: "withdrawTo", args: [to, amount] });

export interface TxFields { nonce: number; to: Address; data: Hex; value: bigint; gas: bigint; maxFeePerGas: bigint; maxPriorityFeePerGas: bigint }

/** A type-2 transaction on Ostia, signed by the gas key. */
export const signTransaction = (key: Hex, t: TxFields): Promise<Hex> =>
  privateKeyToAccount(key).signTransaction({ type: "eip1559", chainId: CHAIN_ID, nonce: t.nonce, to: t.to, data: t.data, value: t.value, gas: t.gas, maxFeePerGas: t.maxFeePerGas, maxPriorityFeePerGas: t.maxPriorityFeePerGas });

export const USER_OP_EVENT: Hex = toEventSelector("UserOperationEvent(bytes32,address,address,uint256,bool,uint256,uint256)");
export const USER_OP_REVERT_EVENT: Hex = toEventSelector("UserOperationRevertReason(bytes32,address,uint256,bytes)");

export interface ReceiptLike { status?: string; logs?: readonly { address: string; topics: readonly string[]; data: string }[] }
export type OperationResult = { ok: true; fee?: bigint } | { ok: false; reason: string };

/** What the EntryPoint says of this operation in the receipt of the handleOps transaction: it ran and its call succeeded, its call reverted, or the transaction did not take it. */
export function operationResult(receipt: ReceiptLike, opHash: Hex): OperationResult {
  if (receipt.status !== undefined && BigInt(receipt.status) === 0n) return { ok: false, reason: "The network did not accept the operation (the transaction reverted). Nothing moved from your account." };
  const mine = (receipt.logs ?? []).filter((l) => l.address.toLowerCase() === ENTRY_POINT && l.topics[1]?.toLowerCase() === opHash.toLowerCase());
  const event = mine.find((l) => l.topics[0] === USER_OP_EVENT);
  if (!event) return { ok: false, reason: "The transaction was mined but the EntryPoint did not report this operation. Check the explorer before sending again." };
  const success = BigInt(`0x${event.data.slice(2 + 64, 2 + 128) || "0"}`) !== 0n;
  if (success) return { ok: true, fee: BigInt(`0x${event.data.slice(2 + 128, 2 + 192) || "0"}`) };
  const why = mine.find((l) => l.topics[0] === USER_OP_REVERT_EVENT);
  let detail = "";
  if (why) { try { detail = ` ${revertWords(decodeAbiParameters([{ type: "uint256" }, { type: "bytes" }], why.data as Hex)[1])}`; } catch { /* no reason */ } }
  return { ok: false, reason: `The call failed on the chain: it was signed and ran, then reverted.${detail} The network fee was used.` };
}

/** An error of a transaction of the gas key in plain words: no tROME in the gas address or the account for the operation, a transaction of the gas address still pending, a refused signature; anything else as a send says it. */
export function plainOpError(e: unknown, refusedSend = true): string {
  const message = typeof (e as { message?: unknown })?.message === "string" ? (e as { message: string }).message : String(e);
  if (/AA21|prefund/i.test(message)) return "Not enough tROME in the account for the network fee. Add tROME to the account, or to the gas address, and try again.";
  if (/insufficient funds|exceeds balance|insufficient balance/i.test(message)) return "The gas address does not hold enough tROME to send. Add tROME to the gas address and try again.";
  if (/nonce too low|already known|replacement|underpriced|AA25/i.test(message)) return "Another transaction of the gas address is still being processed. Wait a few seconds, then try again.";
  if (/AA24|AA34|invalid signature/i.test(message)) return "The network did not accept the signature of the operation.";
  return plainSendError(e, refusedSend);
}
