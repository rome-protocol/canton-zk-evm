/**
 * What a transaction is signed with, read from what the node holds of it: the transaction's own ECDSA signature (secp256k1), and, for a call of `handleOps` on the ERC-4337 EntryPoint, the signature of each
 * user operation in its input. A Quantum Safe account signs its operations with ML-DSA-65 (3,309 bytes, over the operation's hash) and signs no ECDSA message; the bundle that carries them is sent by the
 * bundler with an ordinary key, so the transaction's own signature is ECDSA whatever it carries.
 */
import { concat, decodeFunctionData, encodeAbiParameters, keccak256, stringToBytes, toHex, type Hex } from "viem";
import { split, type FrameTx } from "./frame-tx.ts";

/** The first four bytes of `handleOps((address,uint256,bytes,bytes,bytes32,uint256,bytes32,bytes,bytes)[],address)`, the same in EntryPoint v0.7 to v0.9. */
export const HANDLE_OPS_SELECTOR = "0x765e827f";
/** An ML-DSA-65 signature (FIPS 204) is 3,309 bytes. */
export const ML_DSA_65_SIGNATURE_BYTES = 3309;

/** The protocol verifiers of a frame transaction (guest/frames `VERIFIERS`), by address: the scheme, and the sizes of its public key and its signature (guest/mldsa, guest/slhdsa); in a proof the signature is the rest after the key. */
export const PROOF_VERIFIERS: Readonly<Record<string, { scheme: "ML-DSA-65" | "ML-DSA-87" | "SLH-DSA-SHA2-128s"; key: number; signature: number }>> = {
  "0x0000000000000000000000000000000000007713": { scheme: "ML-DSA-65", key: 1952, signature: ML_DSA_65_SIGNATURE_BYTES },
  "0x0000000000000000000000000000000000007714": { scheme: "ML-DSA-87", key: 2592, signature: 4627 },
  "0x0000000000000000000000000000000000007715": { scheme: "SLH-DSA-SHA2-128s", key: 32, signature: 7856 },
};

/** A proof frame of a frame transaction: its claim (the data's `key hash || message || public key || signature`, guest/frames `resolve_claim`), the message resolved (32 zero bytes mean the transaction's signature hash) and the proof's parts. */
export interface FrameProof { frame: number; scheme: "ML-DSA-65" | "ML-DSA-87" | "SLH-DSA-SHA2-128s"; verifier: string; publicKey: string; signature: string; signedHash: string }

/** The proof frames of a frame transaction that go to a protocol verifier, in frame order; `own` is the transaction's signature hash (`sigHash`), which a zero message resolves to. */
export function frameProofs(tx: FrameTx, own: string): FrameProof[] {
  return tx.frames.flatMap((f, frame) => {
    const verifier = f.target, v = verifier === null ? undefined : PROOF_VERIFIERS[verifier];
    if (f.mode !== 3 || verifier === null || !v) return [];
    const [claim, proof] = split(f.data), message = claim.subarray(32);
    return [{ frame, scheme: v.scheme, verifier, publicKey: toHex(proof.subarray(0, v.key)), signature: toHex(proof.subarray(v.key)), signedHash: message.every((b) => b === 0) ? own : toHex(message) }];
  });
}

const PACKED = [
  { name: "sender", type: "address" }, { name: "nonce", type: "uint256" }, { name: "initCode", type: "bytes" }, { name: "callData", type: "bytes" },
  { name: "accountGasLimits", type: "bytes32" }, { name: "preVerificationGas", type: "uint256" }, { name: "gasFees", type: "bytes32" }, { name: "paymasterAndData", type: "bytes" }, { name: "signature", type: "bytes" },
] as const;
const HANDLE_OPS_ABI = [{ type: "function", name: "handleOps", stateMutability: "nonpayable", inputs: [{ name: "ops", type: "tuple[]", components: PACKED }, { name: "beneficiary", type: "address" }], outputs: [] }] as const;

export interface PackedOp {
  sender: string; nonce: bigint; initCode: string; callData: string; accountGasLimits: string; preVerificationGas: bigint; gasFees: string; paymasterAndData: string; signature: string;
}

/** The operations of a `handleOps` call, or null when the input is not one (another call, or an input that does not decode as one). */
export function decodeHandleOps(input: string): PackedOp[] | null {
  if (!input.toLowerCase().startsWith(HANDLE_OPS_SELECTOR)) return null;
  try {
    const d = decodeFunctionData({ abi: HANDLE_OPS_ABI, data: input as Hex });
    return (d.args[0] as readonly PackedOp[]).map((o) => ({ ...o, sender: o.sender.toLowerCase() }));
  } catch {
    return null;
  }
}

const OP_TYPEHASH = keccak256(stringToBytes("PackedUserOperation(address sender,uint256 nonce,bytes initCode,bytes callData,bytes32 accountGasLimits,uint256 preVerificationGas,bytes32 gasFees,bytes paymasterAndData)"));
const DOMAIN_TYPEHASH = keccak256(stringToBytes("EIP712Domain(string name,string version,uint256 chainId,address verifyingContract)"));

/**
 * EntryPoint v0.9's `getUserOpHash`: the EIP-712 hash of the packed operation with the signature left out, the hash the account's signature is over. Null for an operation whose hash changes with more than
 * these fields (a paymaster signature suffix, an EIP-7702 init code): the page then has the hash from the EntryPoint's event, or none.
 */
export function userOpHashOf(op: PackedOp, entryPoint: string, chainId: number): string | null {
  if (op.paymasterAndData !== "0x" || op.initCode.toLowerCase().startsWith("0x7702")) return null;
  const struct = keccak256(encodeAbiParameters(
    [{ type: "bytes32" }, { type: "address" }, { type: "uint256" }, { type: "bytes32" }, { type: "bytes32" }, { type: "bytes32" }, { type: "uint256" }, { type: "bytes32" }, { type: "bytes32" }],
    [OP_TYPEHASH, op.sender as Hex, op.nonce, keccak256(op.initCode as Hex), keccak256(op.callData as Hex), op.accountGasLimits as Hex, op.preVerificationGas, op.gasFees as Hex, keccak256(op.paymasterAndData as Hex)]));
  const domain = keccak256(encodeAbiParameters(
    [{ type: "bytes32" }, { type: "bytes32" }, { type: "bytes32" }, { type: "uint256" }, { type: "address" }],
    [DOMAIN_TYPEHASH, keccak256(stringToBytes("ERC4337")), keccak256(stringToBytes("1")), BigInt(chainId), entryPoint as Hex]));
  return keccak256(concat(["0x1901", domain, struct]));
}

/** A transaction's own signature, as the node gives it. `yParity` is null for a legacy transaction (it has only `v`, 27 or 28, or the chain's EIP-155 form). */
export interface Ecdsa { yParity: number | null; v: string; r: string; s: string }

const QUANTITY = /^0x[0-9a-fA-F]+$/;
const WORD = /^0x[0-9a-fA-F]{1,64}$/;
const word = (x: unknown): string | null => (typeof x === "string" && WORD.test(x) ? "0x" + x.slice(2).toLowerCase().padStart(64, "0") : null);

/** The signature of a transaction as `eth_getTransactionByHash` answers, or null when the answer lacks it. `v` is kept as the node gave it, as a decimal number. */
export function ecdsaOf(tx: Record<string, unknown>): Ecdsa | null {
  const r = word(tx.r), s = word(tx.s);
  if (r === null || s === null || typeof tx.v !== "string" || !QUANTITY.test(tx.v)) return null;
  const y = typeof tx.yParity === "string" && QUANTITY.test(tx.yParity) ? Number(BigInt(tx.yParity)) : null;
  return { yParity: y, v: BigInt(tx.v).toString(), r, s };
}
