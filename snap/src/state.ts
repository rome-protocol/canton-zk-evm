// What the Snap keeps in its encrypted state (snap_manageState; MetaMask encrypts it with the user's password). Nothing here is ever sent anywhere or shown, except by the person's own request.
import type { Address, Hex } from "viem";

export interface LastSend {
  /** Absent when nothing was sent. */
  txHash?: Hex;
  opHash?: Hex;
  /** One line for the screen: "Sent 1.5 CC to 0xabc...". */
  summary: string;
  status: "pending" | "ok" | "failed";
  reason?: string;
}

export interface SnapState {
  /** The 32-byte seed of the ML-DSA-65 key, hex. The 24 words are this seed. */
  seed?: string;
  /** The ERC-4337 account of that key (computed from the chain once, then kept). */
  account?: Address;
  /** The random secp256k1 key that sends the account's transactions and is refunded their fee. It signs nothing of the account. */
  gasKey?: Hex;
  /** A new key whose 24 words are shown and not yet checked: it is kept as the key only after the check. */
  pending?: { seed: string; positions: number[] };
  last?: LastSend;
}

export interface Store { load(): Promise<SnapState>; save(state: SnapState): Promise<void> }
