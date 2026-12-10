// A mix with weight 0 for the ML-DSA kinds draws exactly the kinds it drew before they existed.
//   node --test load/mixed/scripts/mix.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { kindPicker } from "./mix.mjs";

const config = JSON.parse(readFileSync(new URL("../config.json", import.meta.url), "utf8"));
const TODAY = { erc20Transfer: 18, erc20Approve: 3, wrap: 5, unwrap: 3, swapUsdToTrome: 5, swapTromeToUsd: 4, swapEthToUsd: 5, swapUsdToEth: 4, addLiquidity: 4, removeLiquidity: 3,
  erc721Mint: 6, erc721Transfer: 5, erc1155Mint: 4, erc1155MintBatch: 4, erc1155Transfer: 3, erc1155BatchTransfer: 2, trexTransfer: 6 };

// The driver's draw before the kinds existed, as it was written.
function before(weights) {
  const entries = Object.entries(weights), totalW = entries.reduce((a, [, v]) => a + v, 0);
  return (rnd) => { let r = rnd() * totalW; for (const [k, v] of entries) { if ((r -= v) < 0) return k; } return entries[0][0]; };
}
// a fixed sequence of draws in [0, 1) that is not random (it covers the ends and every part of the range)
const sequence = () => { let x = 0; return () => (x = (x + 0.6180339887498949) % 1); };

test("config.json carries the ML-DSA kinds at weight 0 and the other weights as they were", () => {
  const { mldsa65, mldsa87, ...rest } = config.mix.weights;
  assert.deepEqual([mldsa65, mldsa87], [0, 0]);
  assert.deepEqual(rest, TODAY);
});

test("with weight 0 for both ML-DSA kinds the draws are those of the mix without them, and neither is ever drawn", () => {
  const withKinds = kindPicker(config.mix.weights), was = before(TODAY);
  const a = sequence(), b = sequence();
  const seen = new Set();
  for (let i = 0; i < 20_000; i++) { const k = withKinds(a); assert.equal(k, was(b)); seen.add(k); }
  assert.ok(!seen.has("mldsa65") && !seen.has("mldsa87"));
  assert.equal(seen.size, Object.keys(TODAY).length, "every kind of today's mix is drawn");
  assert.equal(withKinds(() => 0), "erc20Transfer");
  assert.equal(withKinds(() => 0.999999999), "trexTransfer");
});

test("a kind with a weight is drawn in proportion to it", () => {
  const pick = kindPicker({ erc20Transfer: 1, mldsa65: 3 });
  const count = { erc20Transfer: 0, mldsa65: 0 }, rnd = sequence();
  for (let i = 0; i < 4000; i++) count[pick(rnd)]++;
  assert.ok(Math.abs(count.mldsa65 - 3000) < 20, `drew ${count.mldsa65} of 4000`);
});
