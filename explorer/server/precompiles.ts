/**
 * The precompiles the chain's node serves, for the Precompiles page and `GET /api/precompiles`. The set is read from the node's rules (node/src/evm.rs): reth's stock set for the Osaka fork (the chain's
 * genesis starts every fork through Osaka), and on top of it ML-DSA-44 at 0x12, ML-DSA-65 at 0x13 and ML-DSA-87 at 0x14 from the block times the genesis names (`ostiaMlDsa`), and SLH-DSA-SHA2-128s, -192s and -256s at 0x15 to 0x17 from
 * the time it names (`ostiaSlhDsa`). Each one was called on the chain with a known answer (test/fixtures/precompile-vectors.json, replayed by `PRECOMPILE_RPC=<url> npx vitest run server/precompiles.test.ts`).
 *
 * The signature rows take their gas and their start from the chain's own `ostiaMlDsa` and `ostiaSlhDsa` settings, as they are at the head of the chain (server/quantum.ts `mlDsaAt` and `slhDsaAt`); a chain with none does not serve them, so the list has no row for them.
 */
import type { QuantumPrecompile } from "./quantum.ts";

export interface Precompile {
  /** 0x and 40 hex digits, lower case. */
  address: string;
  name: string;
  /** What it does, in one plain sentence. */
  what: string;
  /** What a call costs, in words. */
  gas: string;
  /** True when what it does rests on cryptography that a large quantum computer cannot break (a hash, ML-DSA or SLH-DSA); false when it rests on one that Shor's algorithm breaks; null when it does no cryptography of its own, and the answer is the use's. */
  quantumSafe: boolean | null;
  /** Why the answer is the answer, in one sentence. */
  why: string;
  /** `live`, or `to be disabled` for one the node still serves but that a future upgrade removes. */
  status: "live" | "to be disabled";
  /** What the status means, when it is more than `live`; otherwise null. */
  statusNote: string | null;
}

export const PRECOMPILE_DOCS = "https://docs.rome.builders/canton-zk-evm/quantum-safety";

const at = (n: number) => "0x" + n.toString(16).padStart(40, "0");

const BN254_NOTE = "The node still answers it, and a future upgrade will disable it.";
const SHOR = "It rests on elliptic curves and pairings, which Shor's algorithm on a large quantum computer breaks.";
const HASH = "It is a hash function, which a large quantum computer does not break.";

/** reth's stock set under the Osaka rules, in address order. */
const STOCK: readonly Precompile[] = [
  { address: at(0x01), name: "ecrecover", what: "Recovers the address that signed a 32-byte hash with ECDSA on secp256k1 (what an ordinary wallet signature is).", gas: "3,000", quantumSafe: false, why: SHOR, status: "live", statusNote: null },
  { address: at(0x02), name: "SHA-256", what: "The SHA-256 hash of its input.", gas: "60 + 12 per 32-byte word", quantumSafe: true, why: HASH, status: "live", statusNote: null },
  { address: at(0x03), name: "RIPEMD-160", what: "The RIPEMD-160 hash of its input, padded to 32 bytes.", gas: "600 + 120 per 32-byte word", quantumSafe: true, why: HASH, status: "live", statusNote: null },
  { address: at(0x04), name: "identity", what: "Returns its input unchanged.", gas: "15 + 3 per 32-byte word", quantumSafe: null, why: "It does no cryptography: it copies its input.", status: "live", statusNote: null },
  { address: at(0x05), name: "modexp", what: "Modular exponentiation of big numbers (EIP-198), with each operand at most 1,024 bytes under Osaka.", gas: "at least 500, priced by operand size (EIP-7883)", quantumSafe: null, why: "It is plain arithmetic. Whether a use of it is safe depends on the use: RSA, which a large quantum computer breaks, is built on it.", status: "live", statusNote: null },
  { address: at(0x06), name: "BN254 add", what: "Adds two points of the alt_bn128 curve (EIP-196).", gas: "150", quantumSafe: false, why: SHOR, status: "to be disabled", statusNote: BN254_NOTE },
  { address: at(0x07), name: "BN254 multiply", what: "Multiplies a point of the alt_bn128 curve by a number (EIP-196).", gas: "6,000", quantumSafe: false, why: SHOR, status: "to be disabled", statusNote: BN254_NOTE },
  { address: at(0x08), name: "BN254 pairing", what: "Checks a pairing equation on alt_bn128 (EIP-197), the check behind many zero-knowledge proofs.", gas: "45,000 + 34,000 per pair", quantumSafe: false, why: SHOR, status: "to be disabled", statusNote: BN254_NOTE },
  { address: at(0x09), name: "BLAKE2 compression", what: "The compression function F of BLAKE2b (EIP-152).", gas: "1 per round", quantumSafe: true, why: HASH, status: "live", statusNote: null },
  { address: at(0x0a), name: "KZG point evaluation", what: "Checks a KZG commitment opens to a value at a point (EIP-4844), as a blob's proof does.", gas: "50,000", quantumSafe: false, why: SHOR, status: "live", statusNote: null },
  { address: at(0x0b), name: "BLS12-381 G1 add", what: "Adds two points of G1 on BLS12-381 (EIP-2537).", gas: "375", quantumSafe: false, why: SHOR, status: "live", statusNote: null },
  { address: at(0x0c), name: "BLS12-381 G1 multi-scalar multiplication", what: "Sums several points of G1 each multiplied by a number (EIP-2537).", gas: "12,000 per pair, less for many pairs", quantumSafe: false, why: SHOR, status: "live", statusNote: null },
  { address: at(0x0d), name: "BLS12-381 G2 add", what: "Adds two points of G2 on BLS12-381 (EIP-2537).", gas: "600", quantumSafe: false, why: SHOR, status: "live", statusNote: null },
  { address: at(0x0e), name: "BLS12-381 G2 multi-scalar multiplication", what: "Sums several points of G2 each multiplied by a number (EIP-2537).", gas: "22,500 per pair, less for many pairs", quantumSafe: false, why: SHOR, status: "live", statusNote: null },
  { address: at(0x0f), name: "BLS12-381 pairing", what: "Checks a pairing equation on BLS12-381 (EIP-2537), the check behind BLS signatures.", gas: "37,700 + 32,600 per pair", quantumSafe: false, why: SHOR, status: "live", statusNote: null },
  { address: at(0x10), name: "BLS12-381 map field element to G1", what: "Maps a field element to a point of G1 (EIP-2537).", gas: "5,500", quantumSafe: false, why: SHOR, status: "live", statusNote: null },
  { address: at(0x11), name: "BLS12-381 map field element to G2", what: "Maps a field element of the quadratic extension to a point of G2 (EIP-2537).", gas: "23,800", quantumSafe: false, why: SHOR, status: "live", statusNote: null },
  { address: at(0x100), name: "P256VERIFY", what: "Checks an ECDSA signature on the secp256r1 (P-256) curve, the curve of passkeys and secure enclaves (EIP-7951).", gas: "6,900", quantumSafe: false, why: SHOR, status: "live", statusNote: null },
];

const signatureGas = (base: number, perWord: number) => `${base.toLocaleString("en-US")} + ${perWord} per 32-byte word of the message`;

const signatureRow = (p: QuantumPrecompile): Precompile => {
  const [family, standard] = p.name.startsWith("SLH-DSA") ? ["SLH-DSA", "FIPS 205"] : ["ML-DSA", "FIPS 204"];
  return {
    address: p.address, name: p.name,
    what: `Checks an ${p.name} signature (${standard}) over a message: the input is the public key, the signature and the message; it answers 1 for a valid signature and 0 for an invalid one.`,
    gas: signatureGas(p.baseGas, p.perWordGas),
    quantumSafe: true, why: `${family} is a post-quantum signature scheme, built to resist a large quantum computer.`, status: "live",
    statusNote: `Live since ${p.liveSince}. This price since ${p.priceSince}.${p.later.map((l) => ` From ${l.since}: ${signatureGas(l.baseGas, l.perWordGas)}.`).join("")}`,
  };
};

/** The precompiles the node serves on a chain, in address order: the stock set, and the ML-DSA and SLH-DSA rows in force at the head (`mlDsaAt`, `slhDsaAt`; none of a family where the chain has no settings for it). */
export function precompilesFor(signatures: QuantumPrecompile[]): Precompile[] {
  return [...STOCK, ...signatures.map(signatureRow)].sort((a, b) => (BigInt(a.address) < BigInt(b.address) ? -1 : 1));
}
