// The kit's type 0x06 bytes and hashes against the core crate's vector file, and the shape of a proof-bearing send.
//   node --test load/mixed/scripts/frame-tx.test.mjs      (needs the kit's packages: npm ci in load/mixed)
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { decodeRlp, keccak256, getBytes } from "ethers";
import { encodeFrameTx, sigHash, txHash, MODE } from "./frame-tx.mjs";

const vectors = JSON.parse(readFileSync(new URL("../../../guest/frames/vectors/eip8141-transaction-hash-vectors.json", import.meta.url), "utf8"));

/** The fields of a transaction from its bytes: what the kit would have been given to make them. */
function fieldsOf(raw) {
  const [chainId, , nonce, sender, frames, fees, blobs] = decodeRlp("0x" + raw.slice(4));
  const n = (x) => BigInt(x === "0x" ? 0 : x);
  return {
    chainId: n(chainId), nonce: n(nonce), sender, maxFee: n(fees[0]), maxPriorityFee: n(fees[1]), blobs,
    frames: frames.map(([mode, flags, target, [exec, state], value, data]) => ({ mode: Number(n(mode)), flags: Number(n(flags)), target: target === "0x" ? null : target, execLimit: n(exec), stateLimit: n(state), value: n(value), data })),
  };
}

for (const v of vectors) {
  test(`${v.name}: the bytes, the signature hash and the transaction hash are the crate's`, () => {
    const tx = fieldsOf(v.rawTransaction);
    assert.equal(encodeFrameTx(tx), v.rawTransaction);
    assert.equal(sigHash(tx), v.sigHash);
    assert.deepEqual(tx.frames.filter((f) => f.mode === MODE.proof).map((f) => keccak256(getBytes(f.data).slice(64))), v.proofDigests);
    assert.equal(txHash(tx), v.txHash);
  });
}
