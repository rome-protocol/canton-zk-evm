import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { bytesToHex, hexToBytes, type Hex } from "viem";

/** The direct-signing account's test vectors (accounts/test/vectors): each level's runtime template, and accounts with a public key, its hash and the address it makes. */
export interface DirectVectors {
  levels: Record<string, { template: Hex; keyOffset: number }>;
  accounts: { level: string; publicKey: Hex; keyHash: Hex; address: string }[];
  transferGas: number;
}
export const VECTORS = JSON.parse(readFileSync(resolve(import.meta.dirname, "../../accounts/test/vectors/direct-account.json"), "utf8")) as DirectVectors;
/** The scheme each level of the vectors signs with. */
export const SCHEME: Record<string, "ML-DSA-65" | "ML-DSA-87"> = { mldsa65: "ML-DSA-65", mldsa87: "ML-DSA-87" };

/** The runtime a created account holds: the level's template with the key's hash in the key field. */
export const runtimeOf = (level: string, keyHash: Hex): Hex => {
  const l = VECTORS.levels[level]!, b = hexToBytes(l.template);
  b.set(hexToBytes(keyHash), l.keyOffset);
  return bytesToHex(b);
};
