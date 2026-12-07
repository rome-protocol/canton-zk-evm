// The unlocked key, held in this page's memory only: never written to storage, gone on a reload or on lock.
import type { PqKey } from "./signer.ts";

let held: PqKey | null = null;
const listeners = new Set<() => void>();
const changed = () => { for (const l of [...listeners]) l(); };

export const heldKey = (): PqKey | null => held;
export const holdKey = (k: PqKey): void => { held = k; changed(); };
/** Forgets the key and overwrites its secret bytes. */
export function lockKey(): void { held?.signingKey.fill(0); held = null; changed(); }
/** Calls `listener` whenever a key is held or locked; the returned function stops it. */
export function onKeyChange(listener: () => void): () => void { listeners.add(listener); return () => { listeners.delete(listener); }; }
