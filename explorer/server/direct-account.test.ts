import { describe, expect, it } from "vitest";
import { bytesToHex, hexToBytes, keccak256, stringToHex } from "viem";
import { runtimeOf, SCHEME, VECTORS } from "../test/direct-account.ts";
import { directAddress, directLevel, directSchemeOf } from "./direct-account.ts";

describe("recognising a direct-signing account by its code", () => {
  for (const level of Object.keys(SCHEME)) {
    const { keyOffset } = VECTORS.levels[level]!;
    const keys = [...VECTORS.accounts.filter((a) => a.level === level).map((a) => a.keyHash), keccak256(stringToHex(`${level} one`)), keccak256(stringToHex(`${level} two`))];

    it(`${level}: the runtime with any key is that level, and only that level`, () => {
      expect(keys).toHaveLength(5);
      for (const k of keys) expect(directSchemeOf(runtimeOf(level, k)), k).toBe(SCHEME[level]);
    });

    it(`${level}: a change of any one byte outside the key field, a byte more or a byte less is not recognised`, () => {
      const b = hexToBytes(runtimeOf(level, keys[0]!));
      for (let i = 0; i < b.length; i++) {
        if (i >= keyOffset && i < keyOffset + 32) continue;
        const c = b.slice();
        c[i] = c[i]! ^ 1;
        expect(directSchemeOf(bytesToHex(c)), `byte ${i}`).toBeNull();
      }
      expect(directSchemeOf(bytesToHex(Uint8Array.of(...b, 0)))).toBeNull();
      expect(directSchemeOf(bytesToHex(b.slice(0, -1)))).toBeNull();
    });
  }

  it("does not recognise no code, or the code of an ordinary contract", () => {
    expect(directSchemeOf("0x")).toBeNull();
    expect(directSchemeOf("0x6080")).toBeNull();
  });
});

describe("the address of a direct-signing account", () => {
  it("is the CREATE2 address of the level and the hash of the public key, as the vector file says, in lower case", () => {
    expect(VECTORS.accounts.length).toBeGreaterThanOrEqual(6);
    for (const a of VECTORS.accounts) expect(directAddress(directLevel(a.level)!, a.publicKey)).toBe(a.address.toLowerCase());
  });

  it("is a level of the template file only: an own name, never a name every object has", () => {
    expect(directLevel("mldsa65")).toMatchObject({ scheme: "ML-DSA-65", precompile: "0x0000000000000000000000000000000000000013", key: 1952, signature: 3309 });
    expect(directLevel("mldsa87")).toMatchObject({ scheme: "ML-DSA-87", precompile: "0x0000000000000000000000000000000000000014", key: 2592, signature: 4627 });
    for (const x of ["mldsa44", "constructor", "__proto__", "toString", "", undefined, 65]) expect(directLevel(x), String(x)).toBeNull();
  });
});
