/**
 * The direct-signing quantum account: a contract the standard deployer creates, whose address is set by its level and the hash of its ML-DSA public key, and whose code is one template per level with that hash in a key field.
 * The deploy constants are accounts/direct/template.json, the one file they are written in; the sizes and the precompile of a level are the explorer's own tables for its scheme (signature.ts, quantum.ts).
 */
import { concat, getCreate2Address, hexToBytes, keccak256, type Address, type Hex } from "viem";
import DIRECT from "../../accounts/direct/template.json" with { type: "json" };
import { LEVELS } from "./quantum.ts";
import { PROOF_VERIFIERS } from "./signature.ts";

/** The levels of the template file: its own name, the scheme, the sizes of the key and the signature, and the ML-DSA precompile that checks the scheme on the chain. */
const TABLE = (Object.keys(DIRECT.levels) as (keyof typeof DIRECT.levels)[]).map((name) => {
  const l = DIRECT.levels[name], v = PROOF_VERIFIERS[l.verifier]!;
  return { name, ...l, scheme: v.scheme, key: v.key, signature: v.signature, precompile: LEVELS.find((p) => p.name === v.scheme)!.address };
});
export type DirectLevel = (typeof TABLE)[number];

/** The level of that name, or null: a name the template file does not hold (never one every object has). */
export const directLevel = (name: unknown): DirectLevel | null => TABLE.find((l) => l.name === name) ?? null;

/** The address a direct-signing account of this level and public key has, in lower case: CREATE2 by the standard deployer of the level's init code and the key's hash. No chain is read. */
export const directAddress = (level: DirectLevel, publicKey: Hex): string =>
  getCreate2Address({ from: DIRECT.deployer.address as Address, salt: DIRECT.deployer.salt as Hex, bytecode: concat([level.initcode as Hex, keccak256(publicKey)]) }).toLowerCase();

/** The scheme of a direct-signing account, read from its runtime code: the code with the key field zeroed hashes to a level's template hash. Null for any other code. */
export function directSchemeOf(code: string): DirectLevel["scheme"] | null {
  const bytes = hexToBytes(code as Hex);
  for (const l of TABLE) {
    const blank = bytes.slice();
    blank.fill(0, l.keyOffset, l.keyOffset + 32);
    if (keccak256(blank) === l.templateHash) return l.scheme;
  }
  return null;
}
