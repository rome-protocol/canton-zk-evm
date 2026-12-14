// A send's proof frame holds the claim for the protocol verifier and the account's signature over the transaction's own signature hash.
//   node --test load/mixed/scripts/mldsa.test.mjs      (needs the kit's packages: npm ci in load/mixed)
import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { concat, decodeRlp, getBytes, getCreate2Address, hexlify, keccak256, ZeroHash } from "ethers";
import { ml_dsa65, ml_dsa87 } from "@noble/post-quantum/ml-dsa.js";
import { slh_dsa_sha2_128s } from "@noble/post-quantum/slh-dsa.js";
import { frameSend, initcode, mldsaKeys, namesOf, accountOf } from "./mldsa.mjs";
import { sigHash } from "./frame-tx.mjs";

const keyFile = () => join(mkdtempSync(join(tmpdir(), "mldsa-")), "mldsa.json");
const fees = { maxFeePerGas: 3_000_000_000n, maxPriorityFeePerGas: 1_000_000_000n };
const FACTORY = "0x00000000000000000000000000000000000000fa", TO = "0x00000000000000000000000000000000000000b0";

for (const [kind, verifier, alg, limit] of [["mldsa65", "0x0000000000000000000000000000000000007713", ml_dsa65, 37_900], ["mldsa87", "0x0000000000000000000000000000000000007714", ml_dsa87, 57_400], ["slh128s", "0x0000000000000000000000000000000000007715", slh_dsa_sha2_128s, 31_300]]) {
  test(`${kind}: a send is a proof frame for ${verifier.slice(-4)}, a VERIFY frame and a SENDER frame, and the proof is a valid signature of the signature hash`, () => {
    const key = mldsaKeys(keyFile(), namesOf(kind, 1), true)[`${kind}-001`];
    const from = accountOf(FACTORY, key);
    const { raw } = frameSend({ chainId: 770101, nonce: 1, key, from, to: TO, value: 1n, fees, proofLimit: limit });
    const [chainId, , nonce, sender, frames, [maxFee, maxPriorityFee]] = decodeRlp("0x" + raw.slice(4));
    assert.deepEqual([BigInt(chainId), BigInt(nonce), sender.toLowerCase(), BigInt(maxPriorityFee)], [770101n, 1n, from.toLowerCase(), fees.maxPriorityFeePerGas]);
    assert.deepEqual(frames.map(([mode, flags, target, [exec]]) => [mode, flags, target, BigInt(exec)]), [["0x03", "0x", verifier, BigInt(limit)], ["0x01", "0x03", "0x", 40_000n], ["0x02", "0x", TO, 100_000n]]);
    assert.equal(frames[2][4], "0x01", "the SENDER frame moves one wei");
    // the proof frame's data: the key hash and the zero message word, then the key and the signature
    const data = getBytes(frames[0][5]);
    assert.equal(hexlify(data.slice(0, 32)), keyHash(key));
    assert.equal(hexlify(data.slice(32, 64)), ZeroHash);
    assert.deepEqual(data.slice(64, 64 + key.publicKey.length), key.publicKey);
    const signature = data.slice(64 + key.publicKey.length);
    // the signature hash of the transaction as sent: the same transaction with its proof frame holding the claim and the proof's length
    const tx = { chainId: 770101n, nonce: 1n, sender: from, maxFee: BigInt(maxFee), maxPriorityFee: fees.maxPriorityFeePerGas, frames: frames.map(([mode, flags, target, [exec], value, d]) => ({ mode: Number(n(mode)), flags: Number(n(flags)), target: target === "0x" ? null : target, execLimit: n(exec), value: n(value), data: d })) };
    assert.ok(alg.verify(signature, getBytes(sigHash(tx)), key.publicKey), "the proof is the key's signature of the signature hash");
  });
}

// The valid case of guest/frames' claims-slh128s.json, whose head holds the key's seed. It has no SENDER frame, so the load tool's send (which has one) cannot be that very transaction: what is held equal is the key, its hash,
// the signing and the proof's layout, on the claim's own signature hash.
const claim = (() => {
  const file = JSON.parse(readFileSync(new URL("../../../guest/frames/vectors/claims-slh128s.json", import.meta.url), "utf8"));
  const c = file.claims.find((x) => x.name === "c16-128s-valid");
  const frames = decodeRlp("0x" + c.tx.slice(4))[4];
  return { seed: file.seed, sigHash: c.sigHash, data: getBytes(frames[0][5]) };
})();
const slhKey = (seed) => { const file = keyFile(); writeFileSync(file, JSON.stringify({ "slh128s-001": "0x" + seed })); return mldsaKeys(file, namesOf("slh128s", 1))["slh128s-001"]; };

test("slh128s: the key is made from the claim file's 48-byte seed in the same order, and its hash, public key and deterministic signature of the claim's signature hash are the claim's, byte for byte", () => {
  assert.equal(claim.seed.length, 96, "SK.seed, SK.prf and PK.seed, 16 bytes each");
  const key = slhKey(claim.seed);
  assert.equal(hexlify(claim.data.slice(0, 32)), keyHash(key));
  assert.equal(hexlify(claim.data.slice(32, 64)), ZeroHash);
  assert.deepEqual(claim.data.slice(64, 96), key.publicKey);
  const signature = claim.data.slice(96);
  assert.equal(signature.length, 7856);
  assert.deepEqual(slh_dsa_sha2_128s.sign(getBytes(claim.sigHash), key.signingKey, { extraEntropy: key.publicKey.slice(0, 16) }), signature, "opt_rand is PK.seed");
  assert.ok(slh_dsa_sha2_128s.verify(signature, getBytes(claim.sigHash), key.publicKey));
});

test("slh128s: the 48-byte seed is SK.seed, SK.prf and PK.seed, in that order", () => {
  const seed = Array.from({ length: 48 }, (_, i) => i.toString(16).padStart(2, "0")).join(""), key = slhKey(seed), s = getBytes("0x" + seed);
  assert.deepEqual(key.signingKey.slice(0, 32), s.slice(0, 32), "the secret key starts with SK.seed and SK.prf");
  assert.deepEqual(key.signingKey.slice(32, 48), s.slice(32), "PK.seed is the seed's last 16 bytes");
  assert.deepEqual(key.publicKey.slice(0, 16), s.slice(32), "the public key starts with PK.seed");
});

test("slh128s: a send signs deterministically with opt_rand = PK.seed: the same send twice is the same bytes, and its proof is that signature of its own signature hash", () => {
  const key = slhKey(claim.seed), from = accountOf(FACTORY, key);
  const send = () => frameSend({ chainId: 770101, nonce: 1, key, from, to: TO, value: 1n, fees, proofLimit: 31_300 });
  const { raw } = send();
  assert.equal(send().raw, raw);
  const frames = decodeRlp("0x" + raw.slice(4))[4], data = getBytes(frames[0][5]);
  assert.deepEqual(data.slice(0, 32), getBytes(keyHash(key)));
  const tx = { chainId: 770101n, nonce: 1n, sender: from, maxFee: BigInt(decodeRlp("0x" + raw.slice(4))[5][0]), maxPriorityFee: fees.maxPriorityFeePerGas, frames: frames.map(([mode, flags, target, [exec], value, d]) => ({ mode: Number(n(mode)), flags: Number(n(flags)), target: target === "0x" ? null : target, execLimit: n(exec), value: n(value), data: d })) };
  assert.deepEqual(data.slice(96), slh_dsa_sha2_128s.sign(getBytes(sigHash(tx)), key.signingKey, { extraEntropy: key.publicKey.slice(0, 16) }));
  assert.equal(data.length, 64 + 32 + 7856);
});

test("slh128s: its account is the test account made through the factory, and the ML-DSA kinds are as they were: 32-byte seeds, and signatures that differ send to send", () => {
  const file = keyFile();
  const keys = mldsaKeys(file, [...namesOf("slh128s", 1), ...namesOf("mldsa65", 1)], true);
  const seeds = JSON.parse(readFileSync(file, "utf8"));
  assert.equal(getBytes(seeds["slh128s-001"]).length, 48);
  assert.equal(getBytes(seeds["mldsa65-001"]).length, 32);
  assert.equal(accountOf(FACTORY, keys["slh128s-001"]), getCreate2Address(FACTORY, ZeroHash, keccak256(concat([initcode("slh128s"), keyHash(keys["slh128s-001"])]))));
  assert.match(initcode("slh128s"), /617715b46006600ab0b3025f5faa$/);
  const k = keys["mldsa65-001"], from = accountOf(FACTORY, k);
  const send = () => frameSend({ chainId: 770101, nonce: 1, key: k, from, to: TO, value: 1n, fees, proofLimit: 37_900 }).raw;
  assert.notEqual(send(), send(), "ML-DSA signs with fresh randomness, as it did");
});

test("a wallet's key is made once, kept, and gives the same account again", () => {
  const file = keyFile();
  const a = mldsaKeys(file, namesOf("mldsa65", 2), true);
  const b = mldsaKeys(file, namesOf("mldsa65", 2));
  assert.equal(statSync(file).mode & 0o777, 0o600);
  assert.equal(accountOf(FACTORY, a["mldsa65-002"]), accountOf(FACTORY, b["mldsa65-002"]));
  assert.notEqual(accountOf(FACTORY, a["mldsa65-001"]), accountOf(FACTORY, a["mldsa65-002"]));
  assert.throws(() => mldsaKeys(file, namesOf("mldsa87", 1)), /no key/);
});

const n = (x) => (x === "0x" ? 0n : BigInt(x));
const keyHash = (k) => keccak256(k.publicKey);
