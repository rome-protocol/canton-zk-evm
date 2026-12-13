import { createHmac, randomBytes, timingSafeEqual } from "node:crypto";
import { encodeFunctionData, hashMessage, parseAbi, type Hex } from "viem";

/**
 * The message a person signs to claim from the faucet. It names the address, the kind of account, the chain, a one-time nonce and an expiry, and ends with a check that only this faucet can make, so the
 * faucet keeps nothing for a message it issued. The nonce is used up by the first claim that carries it (the faucet's own store of used page passes does that).
 */
type ClaimKind = "regular" | "quantum" | "direct";

const TITLE = "Claim test coin from the faucet";
/** How long a message is good for. */
const VALID_SECONDS = 300;
const MESSAGE = /^Claim test coin from the faucet\nAddress: (0x[0-9a-f]{40})\nKind: (regular|quantum|direct)\nChain ID: (\d+)\nNonce: ([A-Za-z0-9_-]{22})\nExpires: (\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ)\nCheck: ([A-Za-z0-9_-]{43})$/;

/** The key the checks are made with, derived from the faucet's own key as the page pass's is, so every instance of one faucet issues and checks alike. */
export const claimKey = (faucetKey: Hex): Buffer => createHmac("sha256", Buffer.from(faucetKey.slice(2), "hex")).update("faucet claim challenge").digest();

const check = (key: Buffer, lines: string): string => createHmac("sha256", key).update(lines).digest("base64url");

/** A new message for the address, good for five minutes. */
export function issueChallenge(key: Buffer, address: string, kind: ClaimKind, chainId: number, nowMs: number): string {
  const expires = new Date(Math.floor(nowMs / 1000) * 1000 + VALID_SECONDS * 1000).toISOString().slice(0, 19) + "Z";
  const lines = [TITLE, `Address: ${address}`, `Kind: ${kind}`, `Chain ID: ${chainId}`, `Nonce: ${randomBytes(16).toString("base64url")}`, `Expires: ${expires}`].join("\n");
  return `${lines}\nCheck: ${check(key, lines)}`;
}

/** What a message says, when it is one this faucet issued for this chain and has not expired; null otherwise. `expiresAt` is in milliseconds. */
export function readChallenge(given: unknown, key: Buffer, chainId: number, nowMs: number): { address: string; kind: ClaimKind; nonce: string; expiresAt: number } | null {
  const m = typeof given === "string" ? MESSAGE.exec(given) : null;
  if (!m) return null;
  const want = Buffer.from(check(key, m.input.slice(0, m.input.lastIndexOf("\n")))), got = Buffer.from(m[6]!);
  if (got.length !== want.length || !timingSafeEqual(got, want)) return null;
  const expiresAt = Date.parse(m[5]!);
  if (m[3] !== String(chainId) || nowMs >= expiresAt) return null;
  return { address: m[1]!, kind: m[2] as ClaimKind, nonce: m[4]!, expiresAt };
}

/** What a Quantum Safe account answers to `isValidSignature` when it accepts a signature (ERC-1271). */
export const ERC1271_MAGIC = "0x1626ba7e";
const ERC1271 = parseAbi(["function isValidSignature(bytes32 hash, bytes signature) view returns (bytes4)"]);

/** The account's own check of the signature over the message: the call is made to the account, with the EIP-191 hash of the message, the way the account's validator takes it. */
export const isValidSignatureCall = (message: string, signature: Hex): Hex => encodeFunctionData({ abi: ERC1271, functionName: "isValidSignature", args: [hashMessage(message), signature] });
