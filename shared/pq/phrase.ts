// The backup phrase: the 32-byte seed as 24 words of the standard English list (BIP-39 words, the seed itself, no stretching). It is a phrase of this signer only, not a wallet's recovery phrase.
import { entropyToMnemonic, mnemonicToEntropy, validateMnemonic } from "@scure/bip39";
import { wordlist } from "@scure/bip39/wordlists/english.js";
import { SEED_BYTES } from "./signer.ts";

export const PHRASE_WORDS = 24;

export function seedToPhrase(seed: Uint8Array): string {
  if (seed.length !== SEED_BYTES) throw new Error(`The seed must be ${SEED_BYTES} bytes.`);
  return entropyToMnemonic(seed, wordlist);
}

const clean = (phrase: string): string => phrase.normalize("NFKD").trim().toLowerCase().split(/\s+/).join(" ");

/** The seed a phrase stands for, or null when it is not 24 words of the list with a good checksum. */
export function phraseToSeed(phrase: string): Uint8Array | null {
  const p = clean(phrase);
  if (p.split(" ").length !== PHRASE_WORDS || !validateMnemonic(p, wordlist)) return null;
  const seed = mnemonicToEntropy(p, wordlist);
  return seed.length === SEED_BYTES ? seed : null;
}
