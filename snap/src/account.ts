// An account of the Snap: one ML-DSA-65 key from one 32-byte seed, and the ERC-4337 account the factory makes for that key.
// Reuses the signer in shared/pq: the same seed gives the same key, and the same 24-word phrase, as the Swap's post-quantum signer.
import { getAddress, type Address, type Hex } from "viem";
import { keyFromSeed, publicKeyHash, signUserOpHash, toHex, verifyUserOpHash, type PqKey } from "../../shared/pq/signer.ts";
import { phraseToSeed, seedToPhrase } from "../../shared/pq/phrase.ts";
import type { Chain } from "./chain.ts";
import { checkSignatureLayout } from "./userop.ts";

export const seedToHex = (seed: Uint8Array): string => Array.from(seed, (b) => b.toString(16).padStart(2, "0")).join("");
export function seedFromHex(text: string): Uint8Array {
  if (!/^[0-9a-f]{64}$/.test(text)) throw new Error("The stored seed is damaged.");
  return Uint8Array.from(text.match(/../g)!, (h) => parseInt(h, 16));
}

export { seedToPhrase, phraseToSeed };

/** The address the account has when the EntryPoint's sender creator deploys it (the init-code flow): factory.computeAddress(senderCreator, publicKey). No transaction from the user's own address is needed. */
export async function accountAddress(chain: Chain, key: PqKey): Promise<Address> {
  const creator = await chain.senderCreator();
  return getAddress(await chain.computeAddress(creator, toHex(key.publicKey)));
}

/** Signs the operation hash with the seed's key and checks the result with the same library before it leaves. */
export function signHash(seed: Uint8Array, hash: Hex): Hex {
  const key = keyFromSeed(seed);
  const sig = signUserOpHash(key.signingKey, hash);
  if (!verifyUserOpHash(key.publicKey, hash, sig)) throw new Error("The signature does not verify with its own key.");
  return checkSignatureLayout(toHex(sig));
}

export { keyFromSeed, publicKeyHash, toHex };
