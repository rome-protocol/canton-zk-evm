// Post-quantum frame sends for the load: a key and a frame account (accounts/frames/*.yul, made through Create2Factory.yul) per wallet, and the type 0x06 transaction that one of them sends.
// A send is what the corpus of tests/frames/differential builds as a send (node/tests/frames_corpus.rs, Kind::Send), with a value move in place of the counter call: a proof frame with the claim for the protocol verifier (0x7713 for
// ML-DSA-65, 0x7714 for ML-DSA-87, 0x7715 for SLH-DSA-SHA2-128s), a VERIFY frame that approves, and a SENDER frame that moves a little value. The proof signs the transaction's signature hash (empty context).
// An SLH-DSA-SHA2-128s key comes from a 48-byte seed (SK.seed, SK.prf and PK.seed, noble's keygen order, as guest/frames' claims-slh128s.json holds it) and signs deterministically (opt_rand = PK.seed).
import { readFileSync, writeFileSync, existsSync, chmodSync } from "node:fs";
import { randomBytes } from "node:crypto";
import { concat, getBytes, getCreate2Address, hexlify, keccak256, ZeroHash } from "ethers";
import { ml_dsa65, ml_dsa87 } from "@noble/post-quantum/ml-dsa.js";
import { slh_dsa_sha2_128s } from "@noble/post-quantum/slh-dsa.js";
import { MODE, encodeFrameTx, sigHash, txHash } from "./frame-tx.mjs";

export const KINDS = ["mldsa65", "mldsa87", "slh128s"];
const ALG = { mldsa65: ml_dsa65, mldsa87: ml_dsa87, slh128s: slh_dsa_sha2_128s };
const VERIFIER = { mldsa65: "0x0000000000000000000000000000000000007713", mldsa87: "0x0000000000000000000000000000000000007714", slh128s: "0x0000000000000000000000000000000000007715" };
const SEED_BYTES = { mldsa65: 32, mldsa87: 32, slh128s: 48 };
const SIGN_OPTIONS = { slh128s: { extraEntropy: false } };
const VERIFY_LIMIT = 40_000n, SENDER_LIMIT = 100_000n;
const OVERHEAD = 12_000n + 3n * 475n + 6_000n; // the transaction's base cost, its three frames and the one value move
const VECTORS = process.env.FRAME_ACCOUNT_VECTORS || new URL("../../../accounts/test/vectors/frame-account.json", import.meta.url);

/** The creation code of the CREATE2 factory (`which` "factory") or of a claim account ("mldsa65", "mldsa87", "slh128s"; its key hash goes after it). */
export const initcode = (which) => JSON.parse(readFileSync(VECTORS, "utf8"))[which].initcode;

/** The sum of a send's frame limits, given the proof frame's. */
export const sendGas = (proofLimit) => Number(BigInt(proofLimit) + VERIFY_LIMIT + SENDER_LIMIT);

/** The wallets' names for a kind: mldsa65-001, mldsa65-002, ... */
export const namesOf = (kind, n) => Array.from({ length: n }, (_, i) => `${kind}-${String(i + 1).padStart(3, "0")}`);

/** The keys of the named wallets, from `path` (seeds, 0600, never printed); with `create`, a wallet that has none gets a random seed. A wallet's kind is its name's prefix. */
export function mldsaKeys(path, names, create = false) {
  const seeds = existsSync(path) ? JSON.parse(readFileSync(path, "utf8")) : {};
  let changed = false;
  const keys = {};
  for (const name of names) {
    const kind = name.split("-")[0];
    if (!seeds[name]) {
      if (!create) throw new Error(`${name} has no key in ${path}: run seed first`);
      seeds[name] = hexlify(randomBytes(SEED_BYTES[kind])); changed = true;
    }
    const pair = ALG[kind].keygen(getBytes(seeds[name]));
    keys[name] = { name, kind, publicKey: pair.publicKey, signingKey: pair.secretKey, keyHash: keccak256(pair.publicKey) };
  }
  if (changed) { writeFileSync(path, JSON.stringify(seeds, null, 2), { mode: 0o600 }); chmodSync(path, 0o600); }
  return keys;
}

/** What the factory is called with to make the wallet's frame account, and the address it gives it. */
const creationCode = (key) => concat([initcode(key.kind), key.keyHash]);
export const accountOf = (factory, key) => getCreate2Address(factory, ZeroHash, keccak256(creationCode(key)));
export const deployCall = (key) => concat([ZeroHash, creationCode(key)]);

/**
 * One send of the account `from` (the nonce is the account's own): `value` wei to `to`. `fees` is { maxFeePerGas, maxPriorityFeePerGas } per gas; the transaction's max fee is a total, so
 * it is the per-gas figure times a bound on the gas the transaction may use (its frames' limits and the 40 gas a byte of data that the floor can charge).
 * Returns { raw, hash }.
 */
export function frameSend({ chainId, nonce, key, from, to, value, fees, proofLimit }) {
  const proof = { mode: MODE.proof, flags: 0, target: VERIFIER[key.kind], execLimit: BigInt(proofLimit) };
  const frames = [proof, { mode: MODE.verify, flags: 3, target: null, execLimit: VERIFY_LIMIT, data: "0x" }, { mode: MODE.sender, flags: 0, target: to, execLimit: SENDER_LIMIT, value, data: "0x" }];
  const claim = concat([key.keyHash, ZeroHash]); // the claim's message word is zero: the proof covers the transaction's own signature hash
  const bytes = BigInt(64 + key.publicKey.length + ALG[key.kind].lengths.signature);
  const tx = { chainId: BigInt(chainId), nonce: BigInt(nonce), sender: from, frames, maxFee: fees.maxFeePerGas * (OVERHEAD + 40n * bytes + BigInt(sendGas(proofLimit))), maxPriorityFee: fees.maxPriorityFeePerGas };
  proof.data = concat([claim, key.publicKey, new Uint8Array(ALG[key.kind].lengths.signature)]); // the signature hash holds the proof's length only: the signature goes in after it is signed
  proof.data = concat([claim, key.publicKey, ALG[key.kind].sign(getBytes(sigHash(tx)), key.signingKey, SIGN_OPTIONS[key.kind])]);
  return { raw: encodeFrameTx(tx), hash: txHash(tx) };
}
