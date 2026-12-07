// An account of the Snap: one ML-DSA-65 key from one 32-byte seed, and the ERC-4337 account the factory makes for that key.
// Reuses the signer in shared/pq: the same seed gives the same key, and the same 24-word phrase, as the post-quantum account built into Ostia's Swap.
import type { Hex } from "viem";
import { signHash as signWithKey } from "../../shared/pq/account.ts";
import { keyFromSeed, publicKeyHash, toHex } from "../../shared/pq/signer.ts";
import { phraseToSeed, seedToPhrase } from "../../shared/pq/phrase.ts";

export const seedToHex = (seed: Uint8Array): string => Array.from(seed, (b) => b.toString(16).padStart(2, "0")).join("");
export function seedFromHex(text: string): Uint8Array {
  if (!/^[0-9a-f]{64}$/.test(text)) throw new Error("The stored seed is damaged.");
  return Uint8Array.from(text.match(/../g)!, (h) => parseInt(h, 16));
}

export { seedToPhrase, phraseToSeed };

export { accountAddress } from "../../shared/pq/account.ts";

/** Signs the operation hash with the seed's key (checked with the same library before it leaves). */
export const signHash = (seed: Uint8Array, hash: Hex): Hex => signWithKey(keyFromSeed(seed), hash);

export { keyFromSeed, publicKeyHash, toHex };
