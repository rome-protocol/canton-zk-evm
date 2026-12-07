import { describe, expect, it } from "vitest";
import { sha256 } from "viem";
import { PHRASE_WORDS, phraseToSeed, seedToPhrase } from "./phrase.ts";
import { HASH_BYTES, PUBLIC_KEY_BYTES, SEED_BYTES, SIGNATURE_BYTES, keyFromSeed, newSeed, publicKeyHash, signUserOpHash, toHex, verifyUserOpHash } from "./signer.ts";
import { WrongPassphraseError, checkPassphrase, clearRecord, loadRecord, openSeed, saveRecord, sealSeed, type VaultRecord } from "./vault.ts";

// A fixed public seed (bytes 0 to 31) and a fixed operation hash: test material only, never a real key.
const SEED = Uint8Array.from({ length: SEED_BYTES }, (_, i) => i);
const HASH = sha256(new TextEncoder().encode("ostia pq signer test userOpHash"));
const PASS = `horse-${crypto.randomUUID()}`; // made at run time
const FAST = 1000; // PBKDF2 rounds in tests; the page uses 600,000 (vault.ts).

const memory = () => { const m = new Map<string, string>(); return { m, store: { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), removeItem: (k: string) => void m.delete(k) } }; };

describe("key from a seed", () => {
  it("makes a 1,952-byte public key, the same one every time, and a different one for another seed", () => {
    const a = keyFromSeed(SEED), b = keyFromSeed(SEED);
    expect(a.publicKey.length).toBe(PUBLIC_KEY_BYTES);
    expect(toHex(a.publicKey)).toBe(toHex(b.publicKey));
    const other = Uint8Array.from(SEED); other[0] = other[0]! ^ 1;
    expect(toHex(keyFromSeed(other).publicKey)).not.toBe(toHex(a.publicKey));
  });
  it("matches the known answer for the fixed seed (the same key and signature OpenSSL 4.1.0 makes: see README)", () => {
    expect(sha256(keyFromSeed(SEED).publicKey)).toBe("0xd666806e11cee19a7c989f7445f90dd419cf4d2d51db8c0fdb4c0f0a542238c9");
    expect(publicKeyHash(keyFromSeed(SEED).publicKey)).toBe("0x837ee9749c5976bf15efe169c04e7e8933966eac97dfbe95a89c125095cf27c9");
  });
  it("refuses a seed of the wrong size", () => {
    expect(() => keyFromSeed(new Uint8Array(31))).toThrow();
    expect(() => keyFromSeed(new Uint8Array(33))).toThrow();
  });
  it("a fresh seed is 32 bytes and not the same twice", () => {
    expect(newSeed().length).toBe(SEED_BYTES);
    expect(toHex(newSeed())).not.toBe(toHex(newSeed()));
  });
});

describe("backup phrase", () => {
  it("is 24 words and gives the seed back", () => {
    const phrase = seedToPhrase(SEED);
    expect(phrase.split(" ").length).toBe(PHRASE_WORDS);
    expect(phrase).toBe("abandon amount liar amount expire adjust cage candy arch gather drum bullet absurd math era live bid rhythm alien crouch range attend journey unaware");
    expect(Array.from(phraseToSeed(phrase)!)).toEqual(Array.from(SEED));
  });
  it("matches the published BIP-39 vectors for 32 bytes of 0x00 and of 0x7f", () => {
    expect(seedToPhrase(new Uint8Array(32))).toBe(`${"abandon ".repeat(23)}art`);
    expect(seedToPhrase(new Uint8Array(32).fill(0x7f))).toBe("legal winner thank year wave sausage worth useful legal winner thank year wave sausage worth useful legal winner thank year wave sausage worth title");
  });
  it("round-trips a random seed and gives the same key", () => {
    const seed = newSeed();
    const back = phraseToSeed(seedToPhrase(seed))!;
    expect(toHex(keyFromSeed(back).publicKey)).toBe(toHex(keyFromSeed(seed).publicKey));
  });
  it("accepts capitals and extra spaces, and refuses a wrong word, a missing word and a 12-word phrase", () => {
    const words = seedToPhrase(SEED).split(" ");
    expect(phraseToSeed(`  ${words.join("  ").toUpperCase()} \n`)).not.toBeNull();
    expect(phraseToSeed([...words.slice(0, 23), words[23] === "abandon" ? "ability" : "abandon"].join(" "))).toBeNull();
    expect(phraseToSeed(words.slice(0, 23).join(" "))).toBeNull();
    expect(phraseToSeed("legal winner thank year wave sausage worth useful legal winner thank yellow")).toBeNull();
    expect(phraseToSeed("")).toBeNull();
  });
});

describe("kept encrypted", () => {
  const pk = keyFromSeed(SEED).publicKey;
  it("gives the seed back for the right passphrase", async () => {
    const rec = await sealSeed(SEED, pk, PASS, FAST);
    expect(Array.from(await openSeed(rec, PASS))).toEqual(Array.from(SEED));
  });
  it("refuses a wrong passphrase, and one that differs only in case or by a space", async () => {
    const rec = await sealSeed(SEED, pk, PASS, FAST);
    for (const p of ["wrong passphrase!", PASS.toUpperCase(), `${PASS} `, ""]) await expect(openSeed(rec, p)).rejects.toBeInstanceOf(WrongPassphraseError);
  });
  it("refuses a record whose ciphertext, public key, salt or rounds were changed", async () => {
    const rec = await sealSeed(SEED, pk, PASS, FAST);
    const flip = (s: string) => (s[0] === "A" ? "B" : "A") + s.slice(1);
    const changed: VaultRecord[] = [{ ...rec, ct: flip(rec.ct) }, { ...rec, publicKey: flip(rec.publicKey) }, { ...rec, salt: flip(rec.salt) }, { ...rec, iter: rec.iter + 1 }];
    for (const r of changed) await expect(openSeed(r, PASS)).rejects.toBeInstanceOf(WrongPassphraseError);
  });
  it("refuses a record of another kind or with absurd rounds without trying", async () => {
    const rec = await sealSeed(SEED, pk, PASS, FAST);
    await expect(openSeed({ ...rec, iter: 1e12 }, PASS)).rejects.toThrow(/not one this page can read/);
    await expect(openSeed({ ...rec, kdf: "x" as never }, PASS)).rejects.toThrow(/not one this page can read/);
  });
  it("uses a new salt and nonce each time", async () => {
    const a = await sealSeed(SEED, pk, PASS, FAST), b = await sealSeed(SEED, pk, PASS, FAST);
    expect(a.salt).not.toBe(b.salt);
    expect(a.iv).not.toBe(b.iv);
    expect(a.ct).not.toBe(b.ct);
  });
  it("refuses a short passphrase", async () => {
    expect(checkPassphrase("short")).not.toBeNull();
    expect(checkPassphrase(PASS)).toBeNull();
    await expect(sealSeed(SEED, pk, "short", FAST)).rejects.toThrow();
  });
  it("stores nothing in plain: not the seed, the phrase, the passphrase or the secret key", async () => {
    const { m, store } = memory();
    expect(saveRecord(await sealSeed(SEED, pk, PASS, FAST), store)).toBe(true);
    const text = [...m.values()].join("\n");
    expect(m.size).toBe(1);
    const words = seedToPhrase(SEED).split(" ");
    const mustNotAppear = [toHex(SEED).slice(2), btoa(String.fromCharCode(...SEED)), words.join(" "), `${words[0]} ${words[1]}`, PASS, toHex(keyFromSeed(SEED).signingKey).slice(2, 200)];
    for (const s of mustNotAppear) expect(text).not.toContain(s);
    expect(loadRecord(store)).not.toBeNull();
    clearRecord(store);
    expect(loadRecord(store)).toBeNull();
  });
  it("copes with a browser that keeps nothing", async () => {
    const rec = await sealSeed(SEED, pk, PASS, FAST);
    expect(saveRecord(rec, null)).toBe(false);
    expect(saveRecord(rec, { getItem: () => null, setItem: () => { throw new Error("full"); }, removeItem: () => {} })).toBe(false);
    expect(loadRecord(null)).toBeNull();
    expect(loadRecord({ getItem: () => "{not json", setItem: () => {}, removeItem: () => {} })).toBeNull();
  });
});

describe("signing the userOpHash", () => {
  const { publicKey, signingKey } = keyFromSeed(SEED);
  it("signs 32 bytes into a 3,309-byte signature that verifies", () => {
    const sig = signUserOpHash(signingKey, HASH);
    expect(sig.length).toBe(SIGNATURE_BYTES);
    expect(verifyUserOpHash(publicKey, HASH, sig)).toBe(true);
    expect(verifyUserOpHash(publicKey, new Uint8Array(Buffer.from(HASH.slice(2), "hex")), sig)).toBe(true);
  });
  it("matches the known answer for the fixed seed and hash (deterministic mode)", () => {
    const sig = signUserOpHash(signingKey, HASH, { deterministic: true });
    expect(sha256(sig)).toBe("0x3ea9146bb5ba3026fc10563729258e9ba78304e32b33b07aca6a1e92976c59a0");
    expect(toHex(signUserOpHash(signingKey, HASH, { deterministic: true }))).toBe(toHex(sig));
  });
  it("is hedged by default: two signatures differ and both verify", () => {
    const a = signUserOpHash(signingKey, HASH), b = signUserOpHash(signingKey, HASH);
    expect(toHex(a)).not.toBe(toHex(b));
    expect(verifyUserOpHash(publicKey, HASH, b)).toBe(true);
  });
  it("fails for another hash, another key, a changed signature, and wrong sizes", () => {
    const sig = signUserOpHash(signingKey, HASH);
    const other = sha256(new TextEncoder().encode("another operation"));
    expect(verifyUserOpHash(publicKey, other, sig)).toBe(false);
    expect(verifyUserOpHash(keyFromSeed(newSeed()).publicKey, HASH, sig)).toBe(false);
    const bad = Uint8Array.from(sig); bad[100] = bad[100]! ^ 1;
    expect(verifyUserOpHash(publicKey, HASH, bad)).toBe(false);
    expect(verifyUserOpHash(publicKey, HASH, sig.slice(0, SIGNATURE_BYTES - 1))).toBe(false);
    expect(verifyUserOpHash(publicKey.slice(1), HASH, sig)).toBe(false);
  });
  it("refuses to sign anything but a 32-byte hash", () => {
    expect(() => signUserOpHash(signingKey, new Uint8Array(HASH_BYTES - 1))).toThrow();
    expect(() => signUserOpHash(signingKey, "0x1234")).toThrow();
    expect(() => signUserOpHash(signingKey, new Uint8Array(64))).toThrow();
  });
  it("a key restored from the phrase signs for the same public key", async () => {
    const restored = keyFromSeed(phraseToSeed(seedToPhrase(SEED))!);
    expect(verifyUserOpHash(publicKey, HASH, signUserOpHash(restored.signingKey, HASH))).toBe(true);
  });
});

describe("the unlocked key", () => {
  it("is held in memory until locked, then overwritten and gone", async () => {
    const { heldKey, holdKey, lockKey } = await import("./session.ts");
    const k = keyFromSeed(SEED);
    expect(heldKey()).toBeNull();
    holdKey(k);
    expect(heldKey()).toBe(k);
    lockKey();
    expect(heldKey()).toBeNull();
    expect(k.signingKey.every((b) => b === 0)).toBe(true);
  });
});
