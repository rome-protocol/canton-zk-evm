// The arithmetic of one ERC-4337 user operation for EntryPoint v0.9 (the packed form), with the account's calls and its ML-DSA-65 signature layout.
// MetaMask hands the Snap the operation unpacked (`EthUserOperation` of @metamask/keyring-api: initCode, separate gas limits, paymasterAndData); the EntryPoint hashes the packed form.
import { concat, encodeAbiParameters, encodeFunctionData, getAddress, hexToBytes, isHex, keccak256, pad, stringToBytes, toHex, type Address, type Hex } from "viem";
import { SIGNATURE_BYTES } from "./signer.ts";

/** MetaMask's operation (keyring-api EthUserOperation): every number a hex string. */
export interface UserOp {
  sender: string; nonce: string; initCode: string; callData: string;
  callGasLimit: string; verificationGasLimit: string; preVerificationGas: string;
  maxFeePerGas: string; maxPriorityFeePerGas: string; paymasterAndData: string; signature: string;
}

/** The EntryPoint's PackedUserOperation. */
export interface PackedUserOp {
  sender: Address; nonce: bigint; initCode: Hex; callData: Hex;
  accountGasLimits: Hex; preVerificationGas: bigint; gasFees: Hex; paymasterAndData: Hex; signature: Hex;
}

const U128 = (1n << 128n) - 1n;
const big = (v: string, what: string): bigint => {
  if (!/^0x[0-9a-fA-F]+$/.test(v)) throw new Error(`${what} is not a hex number.`);
  return BigInt(v);
};
const hex = (v: string, what: string): Hex => {
  if (!isHex(v) || v.length % 2 !== 0) throw new Error(`${what} is not hex bytes.`);
  return v.toLowerCase() as Hex;
};
const word128 = (hi: bigint, lo: bigint, what: string): Hex => {
  if (hi > U128 || lo > U128) throw new Error(`${what} does not fit in 16 bytes.`);
  return `0x${hi.toString(16).padStart(32, "0")}${lo.toString(16).padStart(32, "0")}`;
};

/** accountGasLimits = verificationGasLimit (16 bytes) || callGasLimit (16 bytes); gasFees = maxPriorityFeePerGas (16 bytes) || maxFeePerGas (16 bytes): the EntryPoint's own packing. */
export function packUserOp(op: UserOp): PackedUserOp {
  return {
    sender: getAddress(op.sender), nonce: big(op.nonce, "nonce"), initCode: hex(op.initCode, "initCode"), callData: hex(op.callData, "callData"),
    accountGasLimits: word128(big(op.verificationGasLimit, "verificationGasLimit"), big(op.callGasLimit, "callGasLimit"), "a gas limit"),
    preVerificationGas: big(op.preVerificationGas, "preVerificationGas"),
    gasFees: word128(big(op.maxPriorityFeePerGas, "maxPriorityFeePerGas"), big(op.maxFeePerGas, "maxFeePerGas"), "a fee"),
    paymasterAndData: hex(op.paymasterAndData, "paymasterAndData"), signature: hex(op.signature, "signature"),
  };
}

const PACKED_USEROP_TYPEHASH = keccak256(stringToBytes("PackedUserOperation(address sender,uint256 nonce,bytes initCode,bytes callData,bytes32 accountGasLimits,uint256 preVerificationGas,bytes32 gasFees,bytes paymasterAndData)"));
const DOMAIN_TYPEHASH = keccak256(stringToBytes("EIP712Domain(string name,string version,uint256 chainId,address verifyingContract)"));

/** EntryPoint v0.9's getUserOpHash: the EIP-712 hash (domain "ERC4337", version "1", this chain, the EntryPoint) of the packed operation, the signature left out.
 *  The paymaster's signature suffix and EIP-7702 init codes change that hash in v0.9; this account has neither, and the function refuses them rather than hash them wrongly. */
export function userOpHash(op: PackedUserOp, entryPoint: Address, chainId: bigint | number): Hex {
  if (op.paymasterAndData !== "0x") throw new Error("This account uses no paymaster.");
  if (op.initCode.toLowerCase().startsWith("0x7702")) throw new Error("An EIP-7702 init code is not supported.");
  const structHash = keccak256(encodeAbiParameters(
    [{ type: "bytes32" }, { type: "address" }, { type: "uint256" }, { type: "bytes32" }, { type: "bytes32" }, { type: "bytes32" }, { type: "uint256" }, { type: "bytes32" }, { type: "bytes32" }],
    [PACKED_USEROP_TYPEHASH, op.sender, op.nonce, keccak256(op.initCode), keccak256(op.callData), op.accountGasLimits, op.preVerificationGas, op.gasFees, keccak256(op.paymasterAndData)]));
  const domain = keccak256(encodeAbiParameters(
    [{ type: "bytes32" }, { type: "bytes32" }, { type: "bytes32" }, { type: "uint256" }, { type: "address" }],
    [DOMAIN_TYPEHASH, keccak256(stringToBytes("ERC4337")), keccak256(stringToBytes("1")), BigInt(chainId), entryPoint]));
  return keccak256(concat(["0x1901", domain, structHash]));
}

/** The tuple of the EntryPoint's getUserOpHash / handleOps. */
export const packedTuple = (op: PackedUserOp) => [op.sender, op.nonce, op.initCode, op.callData, op.accountGasLimits, op.preVerificationGas, op.gasFees, op.paymasterAndData, op.signature] as const;

const EXECUTE_ABI = [{ type: "function", name: "execute", stateMutability: "payable", inputs: [{ name: "mode", type: "bytes32" }, { name: "executionCalldata", type: "bytes" }], outputs: [] }] as const;
const CREATE_ABI = [{ type: "function", name: "createAccount", stateMutability: "nonpayable", inputs: [{ name: "publicKey", type: "bytes" }], outputs: [{ type: "address" }] }] as const;

/** Nexus's single-call executionCalldata: abi.encodePacked(to, value, data). */
export function executionCalldata(to: Address, value: bigint, data: Hex): Hex {
  if (value < 0n || value >= 1n << 256n) throw new Error("The value does not fit in 32 bytes.");
  return concat([to.toLowerCase() as Hex, pad(toHex(value), { size: 32 }), data.toLowerCase() as Hex]);
}

/** The account's callData: execute(bytes32 mode = 0 (one call, default exec type), executionCalldata). */
export const executeCallData = (to: Address, value: bigint, data: Hex): Hex =>
  encodeFunctionData({ abi: EXECUTE_ABI, functionName: "execute", args: [`0x${"00".repeat(32)}`, executionCalldata(to, value, data)] });

/** The init code of a first operation: the factory's address, then createAccount(publicKey). The EntryPoint's sender creator is the factory's caller. */
export const initCodeFor = (factory: Address, publicKey: Hex): Hex => concat([factory, encodeFunctionData({ abi: CREATE_ABI, functionName: "createAccount", args: [publicKey] })]);

/** The signature the validator accepts: the 3,309 raw bytes of ML-DSA-65 over userOpHash, nothing in front (the nonce key chooses the validator) and nothing after. */
export function checkSignatureLayout(signature: Hex): Hex {
  if (!isHex(signature) || hexToBytes(signature).length !== SIGNATURE_BYTES) throw new Error(`The signature must be ${SIGNATURE_BYTES} bytes.`);
  return signature;
}

/** A placeholder of the real signature's size, for the bundler's gas estimate (MetaMask's dummySignature). Not a valid signature. */
export const DUMMY_SIGNATURE: Hex = `0x${"01".repeat(SIGNATURE_BYTES)}`;

/** One call of a batch: what the account sends to `to`, with `value` of the coin and `data`. */
export interface Execution { to: Address; value: bigint; data: Hex }

/** ERC-7579 modes: the first byte is the call type (0x00 one call, 0x01 a batch); the exec type (the second byte) 0x00 reverts the whole operation when a call fails, so an approve and the call that needs it stand or fall together. */
const MODE_BATCH: Hex = `0x01${"00".repeat(31)}`;
const EXECUTIONS_ABI = [{ type: "tuple[]", components: [{ name: "target", type: "address" }, { name: "value", type: "uint256" }, { name: "callData", type: "bytes" }] }] as const;

/** The account's callData for several calls in one operation: execute(batch mode, abi.encode(Execution[])). */
export function executeBatchCallData(calls: readonly Execution[]): Hex {
  if (calls.length === 0) throw new Error("A batch needs at least one call.");
  for (const c of calls) if (c.value < 0n || c.value >= 1n << 256n) throw new Error("The value does not fit in 32 bytes.");
  const encoded = encodeAbiParameters(EXECUTIONS_ABI, [calls.map((c) => ({ target: c.to, value: c.value, callData: c.data }))]);
  return encodeFunctionData({ abi: EXECUTE_ABI, functionName: "execute", args: [MODE_BATCH, encoded] });
}

/** The callData for one or more calls: the single mode for one (the form of the real run), the batch mode for several. */
export function executeCalls(calls: readonly Execution[]): Hex {
  if (calls.length === 0) throw new Error("An operation needs at least one call.");
  return calls.length === 1 ? executeCallData(calls[0]!.to, calls[0]!.value, calls[0]!.data) : executeBatchCallData(calls);
}
