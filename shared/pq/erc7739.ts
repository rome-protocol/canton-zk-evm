// The ERC-7739 envelope for ERC-1271 (PqValidator.isValidSignatureWithSender), exactly as accounts/README.md of canton-zk-evm defines it
// ("ERC-1271 and ERC-7739", merged in #351, 7ea7c478) and as accounts/src/PqValidator.sol computes it. The ML-DSA message is the 32-byte digest, empty context.
// The signer never signs the bare hash and never applies an EIP-191 prefix: for a personal message the application already built `hash`.
import { concat, encodeAbiParameters, hexToBytes, keccak256, stringToBytes, toHex, type Address, type Hex } from "viem";
import { SIGNATURE_BYTES, signUserOpHash } from "./signer.ts";

/** The account's EIP-712 domain as its eip712Domain() (ERC-5267) gives it. Nexus v1.2.0: name "Nexus", version "1.2.0", this chain, the account itself, fields 0x0f, salt 0. */
export interface AccountDomain { name: string; version: string; chainId: bigint | number; account: Address }

/** The domain Nexus v1.2.0 gives for an account on a chain. */
export const nexusDomain = (account: Address, chainId: bigint | number): AccountDomain => ({ name: "Nexus", version: "1.2.0", chainId, account });

const DOMAIN_TYPEHASH = keccak256(stringToBytes("EIP712Domain(string name,string version,uint256 chainId,address verifyingContract)"));
const PERSONAL_SIGN_TYPEHASH = keccak256(stringToBytes("PersonalSign(bytes prefixed)"));
const TYPED_PREFIX = "TypedDataSign(";
const TYPED_SUFFIX = " contents,string name,string version,uint256 chainId,address verifyingContract,bytes32 salt)";
const word = (h: Hex): Hex => { if (hexToBytes(h).length !== 32) throw new Error("Expected 32 bytes."); return h; };

const accountDomainHash = (d: AccountDomain): Hex => keccak256(encodeAbiParameters(
  [{ type: "bytes32" }, { type: "bytes32" }, { type: "bytes32" }, { type: "uint256" }, { type: "address" }],
  [DOMAIN_TYPEHASH, keccak256(stringToBytes(d.name)), keccak256(stringToBytes(d.version)), BigInt(d.chainId), d.account.toLowerCase() as Address]));

/** PersonalSign: keccak256(0x1901 || ACCOUNT_DOMAIN || keccak256(abi.encode(keccak256("PersonalSign(bytes prefixed)"), hash))). `hash` is the bytes32 given to isValidSignature. */
export function personalSignDigest(domain: AccountDomain, hash: Hex): Hex {
  const structHash = keccak256(encodeAbiParameters([{ type: "bytes32" }, { type: "bytes32" }], [PERSONAL_SIGN_TYPEHASH, word(hash)]));
  return keccak256(concat(["0x1901", accountDomainHash(domain), structHash]));
}

/** The ERC's recommended checks on contentsName, as the validator makes them: not empty; not starting with a to z or "("; none of "," " " ")" or a zero byte inside. */
export function validContentsName(name: Uint8Array): boolean {
  if (name.length === 0) return false;
  const first = name[0]!;
  if ((first >= 0x61 && first <= 0x7a) || first === 0x28) return false;
  return name.every((b) => b !== 0x2c && b !== 0x20 && b !== 0x29 && b !== 0x00);
}

const CLOSE = 0x29, OPEN = 0x28;

/** Splits contentsDescription: implicit mode (ends with ")": the name runs to the first "(", the type is all of it) or explicit mode (type ends at the last ")", the name is what follows). null when it has neither shape. */
export function parseDescription(d: Uint8Array): { name: Uint8Array; type: Uint8Array } | null {
  const c = d.length;
  if (c === 0) return null;
  if (d[c - 1] === CLOSE) {
    const i = d.indexOf(OPEN);
    return i < 0 ? null : { name: d.subarray(0, i), type: d };
  }
  let j = c;
  while (j > 0 && d[j - 1] !== CLOSE) --j;
  return j === 0 ? null : { name: d.subarray(j, c), type: d.subarray(0, j) };
}

export interface TypedData {
  /** The application's EIP-712 domain separator (32 bytes). */
  appDomainSeparator: Hex;
  /** hashStruct(originalStruct) (32 bytes). */
  contents: Hex;
  /** contentsType (implicit mode) or contentsType followed by contentsName (explicit mode). */
  contentsDescription: string;
}

/** keccak256(0x1901 || APP_DOMAIN_SEPARATOR || contents): the `hash` the application passes to isValidSignature for this typed data. */
export const typedDataHash = (t: Pick<TypedData, "appDomainSeparator" | "contents">): Hex => keccak256(concat(["0x1901", word(t.appDomainSeparator), word(t.contents)]));

/** TypedDataSign: the digest keccak256(0x1901 || APP_DOMAIN_SEPARATOR || structHash). Throws where the validator would give no digest. */
export function typedDataSignDigest(domain: AccountDomain, t: TypedData): Hex {
  const description = stringToBytes(t.contentsDescription);
  if (description.length > 0xffff) throw new Error("The contents description is longer than 65,535 bytes.");
  const parsed = parseDescription(description);
  if (!parsed || !validContentsName(parsed.name)) throw new Error("The contents description has no valid contents name.");
  const typeHash = keccak256(concat([stringToBytes(TYPED_PREFIX), parsed.name, stringToBytes(TYPED_SUFFIX), parsed.type]));
  const structHash = keccak256(encodeAbiParameters(
    [{ type: "bytes32" }, { type: "bytes32" }, { type: "bytes32" }, { type: "bytes32" }, { type: "uint256" }, { type: "uint256" }, { type: "bytes32" }],
    [typeHash, word(t.contents), keccak256(stringToBytes(domain.name)), keccak256(stringToBytes(domain.version)), BigInt(domain.chainId), BigInt(domain.account), `0x${"00".repeat(32)}`]));
  return keccak256(concat(["0x1901", word(t.appDomainSeparator), structHash]));
}

/** What isValidSignature(hash, signature) takes: the validator's address (20 zero bytes = the account's default validator, ours) followed by the data the validator is given. */
export const withValidator = (data: Uint8Array, validator: Address = "0x0000000000000000000000000000000000000000"): Hex => concat([validator.toLowerCase() as Address, toHex(data)]);

const signDigest = (signingKey: Uint8Array, digest: Hex, deterministic?: boolean): Uint8Array => {
  const sig = signUserOpHash(signingKey, digest, { deterministic });
  if (sig.length !== SIGNATURE_BYTES) throw new Error("The signature is the wrong size.");
  return sig;
};

/** PersonalSign: signs the digest; `data` is the 3,309-byte signature and nothing else. */
export function signPersonal(signingKey: Uint8Array, domain: AccountDomain, hash: Hex, opts: { deterministic?: boolean } = {}): { digest: Hex; data: Uint8Array } {
  const digest = personalSignDigest(domain, hash);
  return { digest, data: signDigest(signingKey, digest, opts.deterministic) };
}

/** TypedDataSign: signs the digest; `data` is sig || APP_DOMAIN_SEPARATOR || contents || contentsDescription || uint16(contentsDescription.length), the length big-endian. `hash` is what isValidSignature is called with. */
export function signTypedData(signingKey: Uint8Array, domain: AccountDomain, t: TypedData, opts: { deterministic?: boolean } = {}): { digest: Hex; hash: Hex; data: Uint8Array } {
  const digest = typedDataSignDigest(domain, t);
  const sig = signDigest(signingKey, digest, opts.deterministic);
  const description = stringToBytes(t.contentsDescription);
  const data = hexToBytes(concat([toHex(sig), word(t.appDomainSeparator), word(t.contents), toHex(description), toHex(description.length, { size: 2 })]));
  return { digest, hash: typedDataHash(t), data };
}
