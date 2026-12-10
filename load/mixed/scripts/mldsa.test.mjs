// A send's proof frame holds the claim for the protocol verifier and the account's signature over the transaction's own signature hash.
//   node --test load/mixed/scripts/mldsa.test.mjs      (needs the kit's packages: npm ci in load/mixed)
import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { decodeRlp, getBytes, hexlify, keccak256, ZeroHash } from "ethers";
import { ml_dsa65, ml_dsa87 } from "@noble/post-quantum/ml-dsa.js";
import { frameSend, mldsaKeys, namesOf, accountOf, creationCode } from "./mldsa.mjs";
import { sigHash } from "./frame-tx.mjs";

const keyFile = () => join(mkdtempSync(join(tmpdir(), "mldsa-")), "mldsa.json");
const fees = { maxFeePerGas: 3_000_000_000n, maxPriorityFeePerGas: 1_000_000_000n };
const FACTORY = "0x00000000000000000000000000000000000000fa", TO = "0x00000000000000000000000000000000000000b0";

for (const [kind, verifier, alg, limit] of [["mldsa65", "0x0000000000000000000000000000000000007713", ml_dsa65, 37_800], ["mldsa87", "0x0000000000000000000000000000000000007714", ml_dsa87, 57_400]]) {
  test(`${kind}: a send is a proof frame for ${verifier.slice(-4)}, a VERIFY frame and a SENDER frame, and the proof is a valid signature of the signature hash`, () => {
    const key = mldsaKeys(keyFile(), namesOf(kind, 1), true)[`${kind}-001`];
    const from = accountOf(FACTORY, key);
    const { raw, hash, gas } = frameSend({ chainId: 770101, nonce: 1, key, from, to: TO, value: 1n, fees, proofLimit: limit });
    const [chainId, , nonce, sender, frames, [maxFee, maxPriorityFee]] = decodeRlp("0x" + raw.slice(4));
    assert.equal(raw.slice(0, 4), "0x06");
    assert.deepEqual([BigInt(chainId), BigInt(nonce), sender.toLowerCase(), BigInt(maxPriorityFee)], [770101n, 1n, from.toLowerCase(), fees.maxPriorityFeePerGas]);
    assert.ok(BigInt(maxFee) >= fees.maxFeePerGas * gas, "the max fee covers the frames' limits at the max fee per gas");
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
    assert.match(hash, /^0x[0-9a-f]{64}$/);
  });
}

test("a wallet's key is made once, kept, and gives the same account again", () => {
  const file = keyFile();
  const a = mldsaKeys(file, namesOf("mldsa65", 2), true);
  const b = mldsaKeys(file, namesOf("mldsa65", 2));
  assert.equal(accountOf(FACTORY, a["mldsa65-002"]), accountOf(FACTORY, b["mldsa65-002"]));
  assert.notEqual(accountOf(FACTORY, a["mldsa65-001"]), accountOf(FACTORY, a["mldsa65-002"]));
  assert.throws(() => mldsaKeys(file, namesOf("mldsa87", 1)), /no key/);
  assert.ok(creationCode(a["mldsa65-001"]).endsWith(keyHash(a["mldsa65-001"]).slice(2)), "the account's creation code ends with its key hash");
});

const n = (x) => (x === "0x" ? 0n : BigInt(x));
const keyHash = (k) => keccak256(k.publicKey);
