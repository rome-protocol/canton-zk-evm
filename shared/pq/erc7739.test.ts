import { describe, expect, it } from "vitest";
import { concat, encodeAbiParameters, hexToBytes, keccak256, stringToBytes, toHex, type Address, type Hex } from "viem";
import { personalSignDigest, nexusDomain, parseDescription, signPersonal, signTypedData, typedDataHash, typedDataSignDigest, validContentsName, withValidator, type AccountDomain, type TypedData } from "./erc7739.ts";
import { SEED_BYTES, SIGNATURE_BYTES, keyFromSeed, verifyUserOpHash } from "./signer.ts";

const KEY = keyFromSeed(Uint8Array.from({ length: SEED_BYTES }, (_, i) => i)); // public test seed
// The worked values of accounts/README.md (canton-zk-evm, #351): chain id 31337, account 0xA11CE, domain Nexus / 1.2.0.
const DOMAIN = nexusDomain("0x00000000000000000000000000000000000A11CE", 31337);
const HASH = keccak256(stringToBytes("hello"));
const APP_DOMAIN = keccak256(stringToBytes("app domain separator example"));
const CONTENTS = keccak256(stringToBytes("contents example"));
const MAIL = "Mail(address from,address to,string message)";
const MAIL_NESTED = "Person(string name,address wallet)Mail(Person from,Person to,string message)";
const typed = (contentsDescription: string): TypedData => ({ appDomainSeparator: APP_DOMAIN, contents: CONTENTS, contentsDescription });

const README = {
  personal: "0xb10b9464d9baab03638f2b4f2df0109060bd5d5b19e580bdba95fd9c5ea7e597",
  typedHash: "0xbd8d9e3f6695926fa0862592f238e2020a2e2359b2496e835b30412fb9e19718",
  implicit: "0xc686b31970b10b489a36b668fb6c466a931b9869eeaace5a73818a56b1998d36",
  explicit: "0x2d5e833416c9474fce61132f95b764822435c4f67552783b2000bf1fd03acdc2",
  // Worked out with `cast` (keccak, abi-encode) from the ERC's formulas, not with this code: implicit mode with nested types after the contents type.
  nestedImplicit: "0xfa9f74b6783df5d4e177abba9224084255e3b6b785b2f407b6ccd46c5bc84630",
} as const;

// A port of PqValidator.erc7739Digest(account, hash, data): the digest the validator checks, from the data it is given. null = no digest (the signature is invalid).
function validatorDigest(d: AccountDomain, hash: Hex, data: Uint8Array): Hex | null {
  const n = data.length;
  if (n >= SIGNATURE_BYTES + 66 && n === SIGNATURE_BYTES + 66 + ((data[n - 2]! << 8) | data[n - 1]!)) {
    const appDomain = toHex(data.subarray(SIGNATURE_BYTES, SIGNATURE_BYTES + 32)), contents = toHex(data.subarray(SIGNATURE_BYTES + 32, SIGNATURE_BYTES + 64));
    if (hash === keccak256(concat(["0x1901", appDomain, contents]))) {
      const description = new TextDecoder().decode(data.subarray(SIGNATURE_BYTES + 64, n - 2));
      try { return typedDataSignDigest(d, { appDomainSeparator: appDomain, contents, contentsDescription: description }); } catch { return null; }
    }
  }
  return n === SIGNATURE_BYTES ? personalSignDigest(d, hash) : null;
}

describe("ERC-7739 digests: the worked values of accounts/README.md", () => {
  it("PersonalSign", () => expect(personalSignDigest(DOMAIN, HASH)).toBe(README.personal));
  it("the hash given to isValidSignature for the typed data", () => expect(typedDataHash(typed(MAIL))).toBe(README.typedHash));
  it("TypedDataSign, implicit mode", () => expect(typedDataSignDigest(DOMAIN, typed(MAIL))).toBe(README.implicit));
  it("TypedDataSign, explicit mode (contentsType followed by contentsName)", () => expect(typedDataSignDigest(DOMAIN, typed(`${MAIL_NESTED}Mail`))).toBe(README.explicit));
  it("TypedDataSign, implicit mode with nested types after the contents type (cross-checked with cast)", () =>
    expect(typedDataSignDigest(DOMAIN, typed("Mail(Person from,Person to,string message)Person(string name,address wallet)"))).toBe(README.nestedImplicit));
  it("matches the formula written out in full for PersonalSign (the validator's constants)", () => {
    const dom = keccak256(encodeAbiParameters([{ type: "bytes32" }, { type: "bytes32" }, { type: "bytes32" }, { type: "uint256" }, { type: "address" }],
      [keccak256(stringToBytes("EIP712Domain(string name,string version,uint256 chainId,address verifyingContract)")), keccak256(stringToBytes("Nexus")), keccak256(stringToBytes("1.2.0")), 31337n, DOMAIN.account.toLowerCase() as Address]));
    const s = keccak256(encodeAbiParameters([{ type: "bytes32" }, { type: "bytes32" }], [keccak256(stringToBytes("PersonalSign(bytes prefixed)")), HASH]));
    expect(keccak256(concat(["0x1901", dom, s]))).toBe(README.personal);
  });
  it("binds the account, the chain and the domain, and is never the bare hash", () => {
    const other = personalSignDigest({ ...DOMAIN, account: "0x0000000000000000000000000000000000000B0B" }, HASH);
    expect(other).not.toBe(README.personal);
    expect(personalSignDigest({ ...DOMAIN, chainId: 1 }, HASH)).not.toBe(README.personal);
    expect(personalSignDigest({ ...DOMAIN, name: "Other" }, HASH)).not.toBe(README.personal);
    expect(typedDataSignDigest({ ...DOMAIN, chainId: 1n }, typed(MAIL))).not.toBe(README.implicit);
    expect(typedDataSignDigest({ ...DOMAIN, account: "0x0000000000000000000000000000000000000B0C" }, typed(MAIL))).not.toBe(README.implicit);
    expect(README.personal).not.toBe(HASH);
  });
});

describe("contentsName and the description", () => {
  const b = (s: string) => stringToBytes(s);
  it("parses implicit and explicit descriptions as the validator does", () => {
    const i = parseDescription(b(MAIL))!;
    expect(new TextDecoder().decode(i.name)).toBe("Mail"); expect(new TextDecoder().decode(i.type)).toBe(MAIL);
    const e = parseDescription(b(`${MAIL_NESTED}Mail`))!;
    expect(new TextDecoder().decode(e.name)).toBe("Mail"); expect(new TextDecoder().decode(e.type)).toBe(MAIL_NESTED);
    expect(parseDescription(b("Mail"))).toBeNull(); expect(parseDescription(b(""))).toBeNull(); expect(parseDescription(b(")"))).toBeNull();
  });
  it("refuses the names the ERC's recommended checks refuse", () => {
    for (const bad of ["(address from)", "mail(address from)", "uint256(address from)", "Ma il(address from)", "Ma,il(address from)", `Ma${"\u0000"}il(address from)`, "Mail", ")", "",
      `${MAIL_NESTED}mail`, `${MAIL_NESTED}Ma il`, `${MAIL_NESTED}(Mail`]) {
      expect(() => typedDataSignDigest(DOMAIN, typed(bad)), JSON.stringify(bad)).toThrow();
    }
    expect(validContentsName(b("Mail"))).toBe(true);
  });
  it("refuses a description longer than a uint16 can say", () => {
    expect(() => typedDataSignDigest(DOMAIN, typed(`Mail(${"x".repeat(0x10000)})`))).toThrow();
  });
});

describe("signing the envelope", () => {
  it("PersonalSign: data is the bare 3,309-byte signature, and it verifies on the digest, not on the hash", () => {
    const { digest, data } = signPersonal(KEY.signingKey, DOMAIN, HASH);
    expect(digest).toBe(README.personal);
    expect(data.length).toBe(SIGNATURE_BYTES);
    expect(verifyUserOpHash(KEY.publicKey, digest, data)).toBe(true);
    expect(verifyUserOpHash(KEY.publicKey, HASH, data)).toBe(false);
    expect(validatorDigest(DOMAIN, HASH, data)).toBe(digest);
  });
  for (const [label, description, digest] of [["implicit", MAIL, README.implicit], ["explicit", `${MAIL_NESTED}Mail`, README.explicit]] as const) {
    it(`TypedDataSign ${label}: the data layout, and the validator's rebuilt digest is the signed one`, () => {
      const t = typed(description);
      const r = signTypedData(KEY.signingKey, DOMAIN, t);
      const len = stringToBytes(description).length;
      expect(r.digest).toBe(digest);
      expect(r.hash).toBe(README.typedHash);
      expect(r.data.length).toBe(SIGNATURE_BYTES + 66 + len);
      expect(toHex(r.data.subarray(SIGNATURE_BYTES, SIGNATURE_BYTES + 32))).toBe(APP_DOMAIN);
      expect(toHex(r.data.subarray(SIGNATURE_BYTES + 32, SIGNATURE_BYTES + 64))).toBe(CONTENTS);
      expect(new TextDecoder().decode(r.data.subarray(SIGNATURE_BYTES + 64, SIGNATURE_BYTES + 64 + len))).toBe(description);
      expect((r.data[r.data.length - 2]! << 8) | r.data[r.data.length - 1]!).toBe(len);
      expect(validatorDigest(DOMAIN, r.hash, r.data)).toBe(digest);
      expect(verifyUserOpHash(KEY.publicKey, digest, r.data.subarray(0, SIGNATURE_BYTES))).toBe(true);
      expect(verifyUserOpHash(KEY.publicKey, r.hash, r.data.subarray(0, SIGNATURE_BYTES))).toBe(false);
    });
  }
  it("data of one workflow is never read as the other, and a wrong hash gives no digest", () => {
    const r = signTypedData(KEY.signingKey, DOMAIN, typed(MAIL));
    expect(validatorDigest(DOMAIN, HASH, r.data)).toBeNull(); // typed shape, hash not the rebuilt one: not PersonalSign either
    expect(validatorDigest(DOMAIN, r.hash, r.data.subarray(0, SIGNATURE_BYTES))).toBe(personalSignDigest(DOMAIN, r.hash));
    expect(validatorDigest(DOMAIN, HASH, new Uint8Array(3308))).toBeNull();
    expect(validatorDigest(DOMAIN, HASH, new Uint8Array(3310))).toBeNull();
  });
  it("a signature made for one account or chain does not verify for another", () => {
    const { data } = signPersonal(KEY.signingKey, DOMAIN, HASH);
    const forOther = validatorDigest({ ...DOMAIN, account: "0x0000000000000000000000000000000000000B0B" }, HASH, data)!;
    expect(verifyUserOpHash(KEY.publicKey, forOther, data)).toBe(false);
    expect(verifyUserOpHash(KEY.publicKey, validatorDigest({ ...DOMAIN, chainId: 1 }, HASH, data)!, data)).toBe(false);
  });
  it("signs deterministically when asked, and refuses a hash or contents of the wrong size", () => {
    expect(toHex(signPersonal(KEY.signingKey, DOMAIN, HASH, { deterministic: true }).data)).toBe(toHex(signPersonal(KEY.signingKey, DOMAIN, HASH, { deterministic: true }).data));
    expect(() => signPersonal(KEY.signingKey, DOMAIN, "0x1234")).toThrow();
    expect(() => signTypedData(KEY.signingKey, DOMAIN, { ...typed(MAIL), contents: "0x12" })).toThrow();
  });
  it("withValidator puts the validator address first: 20 zero bytes for the default validator", () => {
    const { data } = signPersonal(KEY.signingKey, DOMAIN, HASH);
    const out = hexToBytes(withValidator(data));
    expect(out.length).toBe(20 + SIGNATURE_BYTES);
    expect(out.subarray(0, 20).every((x) => x === 0)).toBe(true);
    expect(withValidator(data, "0x000000000000000000000000000000000000dEaD").startsWith("0x000000000000000000000000000000000000dead")).toBe(true);
  });
});
