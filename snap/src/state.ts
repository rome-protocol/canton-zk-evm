// What the Snap keeps in its encrypted state (snap_manageState; MetaMask encrypts it with the user's password). Nothing here is ever sent anywhere or shown, except by the person's own request.
import type { Address, Hex } from "viem";
import type { Level } from "../../shared/pq/frame.ts";
import { DEFAULT_LEVEL } from "./config.ts";

export interface LastSend {
  /** Absent when nothing was sent. */
  txHash?: Hex;
  /** Only a move (an ERC-4337 operation) has one: its receipt is read for that operation. */
  opHash?: Hex;
  /** One line for the screen: "Sent 1.5 CC to 0xabc...". */
  summary: string;
  status: "pending" | "ok" | "failed";
  reason?: string;
}

export interface SnapState {
  /** The 32-byte seed of the ML-DSA key, hex. The 24 words are this seed. */
  seed?: string;
  /** The level the account is shown and signs at; absent (0.2.x) is ML-DSA-65. */
  level?: Level;
  /** The ERC-4337 account of the seed's ML-DSA-65 key, which the move reads (computed from the chain once, then kept). */
  account?: Address;
  /** The secp256k1 key 0.2.x made to send the ERC-4337 account's transactions. Kept only for the move and one sweep, and never made by 0.3.0. */
  gasKey?: Hex;
  /** A new key whose 24 words are shown and not yet checked: it is kept as the key only after the check. */
  pending?: { seed: string; positions: number[] };
  last?: LastSend;
}

export const levelOf = (s: SnapState): Level => s.level ?? DEFAULT_LEVEL;

export interface Store { load(): Promise<SnapState>; save(state: SnapState): Promise<void> }
