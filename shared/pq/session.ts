// The unlocked key, held in this page's memory only: never written to storage, gone on a reload or on lock.
import type { PqKey } from "./signer.ts";

let held: PqKey | null = null;

export const heldKey = (): PqKey | null => held;
export const holdKey = (k: PqKey): void => { held = k; };
/** Forgets the key and overwrites its secret bytes. */
export function lockKey(): void { held?.signingKey.fill(0); held = null; }
