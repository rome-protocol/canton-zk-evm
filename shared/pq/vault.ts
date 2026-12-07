// The seed, kept in this browser only as AES-GCM ciphertext under a key made from the person's passphrase (WebCrypto, PBKDF2-SHA-256). Nothing else secret is stored: not the seed, the secret key, the phrase or the passphrase.
// The public key sits beside the ciphertext (it is public) and is bound into it, so a changed record does not open.
import { SEED_BYTES } from "./signer.ts";

export const ITERATIONS = 600_000;
const MAX_ITERATIONS = 10_000_000;
export const MIN_PASSPHRASE = 10;
const SLOT = "ostia-pq-signer-v1";

export interface VaultRecord { v: 1; kdf: "PBKDF2-SHA256"; iter: number; salt: string; iv: string; ct: string; publicKey: string }

export class WrongPassphraseError extends Error { constructor() { super("That passphrase does not open this signer."); this.name = "WrongPassphraseError"; } }

const b64 = (b: Uint8Array): string => btoa(String.fromCharCode(...b));
const unb64 = (s: string): Uint8Array => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));
const enc = new TextEncoder();
const passBytes = (p: string): Uint8Array<ArrayBuffer> => enc.encode(p.normalize("NFKC"));
const aad = (iter: number, publicKey: string): Uint8Array<ArrayBuffer> => enc.encode(`ostia-pq-signer-v1|${iter}|${publicKey}`);

/** The words for a passphrase that is too short, or null when it is long enough. */
export const checkPassphrase = (p: string): string | null => (p.normalize("NFKC").length < MIN_PASSPHRASE ? `Use at least ${MIN_PASSPHRASE} characters.` : null);

async function aesKey(passphrase: string, salt: Uint8Array<ArrayBuffer>, iter: number, usage: KeyUsage): Promise<CryptoKey> {
  const base = await crypto.subtle.importKey("raw", passBytes(passphrase), "PBKDF2", false, ["deriveKey"]);
  return crypto.subtle.deriveKey({ name: "PBKDF2", hash: "SHA-256", salt, iterations: iter }, base, { name: "AES-GCM", length: 256 }, false, [usage]);
}

/** Encrypts the seed. `iter` is for tests only; the page always uses ITERATIONS. */
export async function sealSeed(seed: Uint8Array, publicKey: Uint8Array, passphrase: string, iter: number = ITERATIONS): Promise<VaultRecord> {
  if (seed.length !== SEED_BYTES) throw new Error(`The seed must be ${SEED_BYTES} bytes.`);
  const bad = checkPassphrase(passphrase);
  if (bad) throw new Error(bad);
  const salt = crypto.getRandomValues(new Uint8Array(16)), iv = crypto.getRandomValues(new Uint8Array(12));
  const pk = b64(publicKey);
  const key = await aesKey(passphrase, salt, iter, "encrypt");
  const ct = new Uint8Array(await crypto.subtle.encrypt({ name: "AES-GCM", iv, additionalData: aad(iter, pk) }, key, seed as Uint8Array<ArrayBuffer>));
  return { v: 1, kdf: "PBKDF2-SHA256", iter, salt: b64(salt), iv: b64(iv), ct: b64(ct), publicKey: pk };
}

/** The seed, or WrongPassphraseError when the passphrase is wrong or the record was changed. */
export async function openSeed(rec: VaultRecord, passphrase: string): Promise<Uint8Array> {
  if (rec.v !== 1 || rec.kdf !== "PBKDF2-SHA256" || !Number.isInteger(rec.iter) || rec.iter < 1 || rec.iter > MAX_ITERATIONS) throw new Error("This signer record is not one this page can read.");
  try {
    const key = await aesKey(passphrase, unb64(rec.salt) as Uint8Array<ArrayBuffer>, rec.iter, "decrypt");
    const seed = new Uint8Array(await crypto.subtle.decrypt({ name: "AES-GCM", iv: unb64(rec.iv) as Uint8Array<ArrayBuffer>, additionalData: aad(rec.iter, rec.publicKey) }, key, unb64(rec.ct) as Uint8Array<ArrayBuffer>));
    if (seed.length !== SEED_BYTES) throw new Error("size");
    return seed;
  } catch { throw new WrongPassphraseError(); }
}

type Store = Pick<Storage, "getItem" | "setItem" | "removeItem">;
function safeStore(): Store | null { try { return typeof localStorage === "undefined" ? null : localStorage; } catch { return null; } }

/** The saved record, or null when there is none or this browser keeps nothing. */
export function loadRecord(store: Store | null = safeStore()): VaultRecord | null {
  try {
    const r = JSON.parse(store?.getItem(SLOT) ?? "null") as VaultRecord | null;
    return r && r.v === 1 && typeof r.ct === "string" && typeof r.publicKey === "string" ? r : null;
  } catch { return null; }
}

/** True when the record was kept; false when this browser keeps nothing (the page then says so, and the backup phrase is the only copy). */
export function saveRecord(rec: VaultRecord, store: Store | null = safeStore()): boolean {
  try { if (!store) return false; store.setItem(SLOT, JSON.stringify(rec)); return true; } catch { return false; }
}

export function clearRecord(store: Store | null = safeStore()): void {
  try { store?.removeItem(SLOT); } catch { /* nothing kept, nothing to remove */ }
}
