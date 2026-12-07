// The ERC-4337 account of one ML-DSA-65 key: the address the factory gives it, and the signature over an operation hash. The Snap (from a seed) and a dapp (from the held key) both use it.
import { getAddress, type Address, type Hex } from "viem";
import type { Chain } from "./chain.ts";
import { publicKeyHash, signUserOpHash, toHex, verifyUserOpHash, type PqKey } from "./signer.ts";
import { checkSignatureLayout } from "./userop.ts";

/** The address the account has when the EntryPoint's sender creator deploys it (the init-code flow): factory.computeAddress(senderCreator, publicKey). No transaction from the user's own address is needed. */
export async function accountAddress(chain: Chain, key: Pick<PqKey, "publicKey">): Promise<Address> {
  const creator = await chain.senderCreator();
  return getAddress(await chain.computeAddress(creator, toHex(key.publicKey)));
}

/** Signs the operation hash with the key and checks the result with the same library before it leaves. Returns the 3,309 raw bytes the validator takes. */
export function signHash(key: PqKey, hash: Hex): Hex {
  const sig = signUserOpHash(key.signingKey, hash);
  if (!verifyUserOpHash(key.publicKey, hash, sig)) throw new Error("The signature does not verify with its own key.");
  return checkSignatureLayout(toHex(sig));
}

export { publicKeyHash, toHex };
