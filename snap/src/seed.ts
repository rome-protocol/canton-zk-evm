// The seed of the Snap's key: 32 bytes kept as hex, and the 24-word phrase it is. The same seed gives the same keys, and the same phrase, as the post-quantum account built into Ostia's Swap.
import { phraseToSeed, seedToPhrase } from "../../shared/pq/phrase.ts";

export const seedToHex = (seed: Uint8Array): string => Array.from(seed, (b) => b.toString(16).padStart(2, "0")).join("");
export function seedFromHex(text: string): Uint8Array {
  if (!/^[0-9a-f]{64}$/.test(text)) throw new Error("The stored seed is damaged.");
  return Uint8Array.from(text.match(/../g)!, (h) => parseInt(h, 16));
}

export { seedToPhrase, phraseToSeed };
