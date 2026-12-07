// The companion signer's key: ML-DSA-65 (FIPS 204) from its own 32-byte seed, signing the message the validator checks (accounts/README.md): the 32-byte userOpHash, empty context.
// The seed is never derived from a wallet signature. The signing library is @noble/post-quantum at the exact version pinned in snap/package.json.
import { ml_dsa65 } from "@noble/post-quantum/ml-dsa.js";
import { bytesToHex, hexToBytes, keccak256, type Hex } from "viem";

export const SEED_BYTES = 32;
export const HASH_BYTES = 32;
export const PUBLIC_KEY_BYTES = 1952;
export const SIGNATURE_BYTES = 3309;

export interface PqKey { publicKey: Uint8Array; signingKey: Uint8Array }

/** A fresh seed from the browser's random source. */
export function newSeed(): Uint8Array { return crypto.getRandomValues(new Uint8Array(SEED_BYTES)); }

/** The key a seed makes (FIPS 204 key generation from the 32-byte seed): the same seed always gives the same key. */
export function keyFromSeed(seed: Uint8Array): PqKey {
  if (seed.length !== SEED_BYTES) throw new Error(`The seed must be ${SEED_BYTES} bytes.`);
  const pair = ml_dsa65.keygen(seed);
  const publicKey = pair.publicKey, signingKey = pair.secretKey;
  if (publicKey.length !== PUBLIC_KEY_BYTES) throw new Error("The signing library gave a public key of the wrong size.");
  return { publicKey, signingKey };
}

/** keccak256 of the public key: what the validator keeps on the chain beside the key (see accounts/README.md). */
export const publicKeyHash = (publicKey: Uint8Array): Hex => keccak256(publicKey);

const asHash = (userOpHash: Uint8Array | Hex): Uint8Array => {
  const b = typeof userOpHash === "string" ? hexToBytes(userOpHash) : userOpHash;
  if (b.length !== HASH_BYTES) throw new Error(`The operation hash must be ${HASH_BYTES} bytes.`);
  return b;
};

/** Signs the 32-byte userOpHash. FIPS 204's default is hedged (a new signature each call); `deterministic` is for tests. The result is the raw 3,309-byte signature. */
export function signUserOpHash(signingKey: Uint8Array, userOpHash: Uint8Array | Hex, opts: { deterministic?: boolean } = {}): Uint8Array {
  const sig = ml_dsa65.sign(asHash(userOpHash), signingKey, opts.deterministic ? { extraEntropy: false } : undefined);
  if (sig.length !== SIGNATURE_BYTES) throw new Error("The signing library gave a signature of the wrong size.");
  return sig;
}

/** The same check the validator makes at 0x13, in the browser: a wrong size or a wrong signature answers false. */
export function verifyUserOpHash(publicKey: Uint8Array, userOpHash: Uint8Array | Hex, signature: Uint8Array): boolean {
  if (publicKey.length !== PUBLIC_KEY_BYTES || signature.length !== SIGNATURE_BYTES) return false;
  return ml_dsa65.verify(signature, asHash(userOpHash), publicKey);
}

export const toHex = (b: Uint8Array): Hex => bytesToHex(b);
