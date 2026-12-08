// The Snap sends its own operation: EntryPoint.handleOps([op], beneficiary) as an ordinary transaction signed by the Snap's gas key, the way a bundler would.
// The gas key is an ordinary secp256k1 key. It never signs anything of the account: the account only moves with the ML-DSA-65 signature inside the operation.
import { decodeAbiParameters, decodeFunctionData, encodeFunctionData, toEventSelector, type Address, type Hex } from "viem";
import { privateKeyToAccount } from "viem/accounts";
import { revertWords } from "../../shared/pq/bundler.ts";
import { packedTuple, type PackedUserOp } from "../../shared/pq/userop.ts";
import { CHAIN_ID, ENTRY_POINT } from "./config.ts";

const OPERATION = { type: "tuple", components: [
  { name: "sender", type: "address" }, { name: "nonce", type: "uint256" }, { name: "initCode", type: "bytes" }, { name: "callData", type: "bytes" },
  { name: "accountGasLimits", type: "bytes32" }, { name: "preVerificationGas", type: "uint256" }, { name: "gasFees", type: "bytes32" },
  { name: "paymasterAndData", type: "bytes" }, { name: "signature", type: "bytes" },
] } as const;

export const ENTRY_POINT_ABI = [
  { type: "function", name: "handleOps", stateMutability: "nonpayable", outputs: [], inputs: [{ name: "ops", type: "tuple[]", components: OPERATION.components }, { name: "beneficiary", type: "address" }] },
  { type: "function", name: "depositTo", stateMutability: "payable", outputs: [], inputs: [{ name: "account", type: "address" }] },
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

const first = (s: string): string => { const l = s.split("\n")[0]!.trim(); return l.length > 160 ? `${l.slice(0, 157)}...` : l; };

/** An error whose message is already in plain words for the person. */
export class Plain extends Error {}

export const READ_FAILED = "The network could not be read. Check your connection, then press Refresh.";
export const SEND_LIMIT = "The public Ostia RPC limits sends to 60 an hour and 20 at once for each network address. Wait a few minutes and try again.";
const isLimit = (code: number | undefined, message: string): boolean => code === -32005 || /rate.?limit|too many|429|send limit|throttl/i.test(message);

/** An error of a read (a balance, a screen) in plain words: the network could not be read. The send limit is never the reason of a read. */
export function plainReadError(e: unknown): string {
  if (e instanceof Plain) return e.message;
  const code = (e as { code?: unknown } | null)?.code;
  if (code === 4001) return "Cancelled in MetaMask. Nothing was sent.";
  return READ_FAILED;
}

/**
 * An error of a send in plain words: MetaMask's refusal, the public RPC's send limit, no tROME in the gas address or the account, a transaction still pending.
 * `refusedSend` is true only for the node's refusal of the send itself (eth_sendRawTransaction): only that gets the send-limit message; a limit met while reading says the network could not be read.
 */
export function plainSendError(e: unknown, refusedSend = true): string {
  const o = e as { message?: unknown; code?: unknown };
  const message = typeof o?.message === "string" ? o.message : String(e);
  const code = typeof o?.code === "number" ? o.code : undefined;
  if (code === 4001 || /user rejected|user denied/i.test(message)) return "Cancelled in MetaMask. Nothing was sent.";
  if (isLimit(code, message)) return refusedSend ? SEND_LIMIT : READ_FAILED;
  if (/AA21|prefund/i.test(message)) return "Not enough tROME in the account for the network fee. Add tROME to the account, or to the gas address, and try again.";
  if (/insufficient funds|exceeds balance|insufficient balance/i.test(message)) return "The gas address does not hold enough tROME to send. Add tROME to the gas address and try again.";
  if (/nonce too low|already known|replacement|underpriced|AA25/i.test(message)) return "Another transaction of the gas address is still being processed. Wait a few seconds, then try again.";
  if (/AA24|AA34|invalid signature/i.test(message)) return "The network did not accept the signature of the operation.";
  return first(message) || "The send failed.";
}
