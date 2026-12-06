// node --test scripts/fee.test.mjs : no chain needed.
import test from "node:test";
import assert from "node:assert/strict";
import { fees, parseTipOverride, createFeeSource } from "./fee.mjs";

test("max fee is twice the base fee plus the tip, and covers the tip", () => {
  for (const [base, tip] of [[0n, 0n], [12n, 5n], [1_000_000_000n, 1_000_000_000n], [50n * 10n ** 9n, 3n * 10n ** 9n]]) {
    const f = fees(base, tip);
    assert.equal(f.maxPriorityFeePerGas, tip);
    assert.equal(f.maxFeePerGas, base * 2n + tip);
    assert.ok(f.maxPriorityFeePerGas <= f.maxFeePerGas);
  }
});

test("LOAD_TIP_WEI: whole numbers only", () => {
  assert.equal(parseTipOverride(undefined), undefined);
  assert.equal(parseTipOverride(""), undefined);
  assert.equal(parseTipOverride("2500000000"), 2_500_000_000n);
  assert.equal(parseTipOverride("0"), 0n);
  for (const bad of ["1.5", "-1", "1e9", "abc", "0x10"]) assert.throws(() => parseTipOverride(bad), /whole number/);
});

function fakeChain(over = {}) {
  const calls = [];
  let base = "0x3b9aca00", quote = "0x77359400"; // 1 gwei, 2 gwei
  const rpc = async (m) => {
    calls.push(m);
    if (over.fail) throw new Error("down");
    if (m === "eth_getBlockByNumber") return { baseFeePerGas: base };
    if (m === "eth_maxPriorityFeePerGas") return quote;
    throw new Error("unexpected " + m);
  };
  return { rpc, calls, set: (b, q) => { base = b ?? base; quote = q ?? quote; } };
}

test("fee source: tip from the chain's quote, max fee = 2 x base + tip", async () => {
  const c = fakeChain();
  const s = createFeeSource({ rpc: c.rpc });
  await s.refresh();
  assert.deepEqual(s.fees(), { maxPriorityFeePerGas: 2_000_000_000n, maxFeePerGas: 4_000_000_000n });
  assert.equal(s.price(), 3_000_000_000n);
});

test("fee source: the tip is read at most every 60 s, the base fee every time", async () => {
  let t = 1_000_000;
  const c = fakeChain();
  const s = createFeeSource({ rpc: c.rpc, now: () => t });
  await s.refresh();
  c.set("0x1", "0x1"); t += 30_000;
  await s.refresh();
  assert.deepEqual(s.state(), { baseFee: 1n, tip: 2_000_000_000n });
  assert.equal(c.calls.filter((m) => m === "eth_maxPriorityFeePerGas").length, 1);
  t += 30_000;
  await s.refresh();
  assert.equal(s.state().tip, 1n);
});

test("fee source: LOAD_TIP_WEI overrides the quote and the quote is never read", async () => {
  const c = fakeChain();
  const s = createFeeSource({ rpc: c.rpc, override: 7n });
  await s.refresh();
  assert.equal(s.fees().maxPriorityFeePerGas, 7n);
  assert.equal(s.fees().maxFeePerGas, 2_000_000_007n);
  assert.ok(!c.calls.includes("eth_maxPriorityFeePerGas"));
});

test("fee source: a failed read keeps the last values", async () => {
  let t = 1_000_000;
  let down = false;
  const calls = [];
  const rpc = async (m) => {
    calls.push(m);
    if (down) throw new Error("down");
    if (m === "eth_getBlockByNumber") return { baseFeePerGas: "0x5" };
    if (m === "eth_maxPriorityFeePerGas") return "0x7";
    throw new Error("unexpected " + m);
  };
  const s = createFeeSource({ rpc, now: () => t });
  await s.refresh();
  assert.deepEqual(s.state(), { baseFee: 5n, tip: 7n });
  down = true;
  t += 61_000; // past the 60 s window, so both reads are tried and both fail
  calls.length = 0;
  await s.refresh();
  assert.ok(calls.includes("eth_getBlockByNumber") && calls.includes("eth_maxPriorityFeePerGas"));
  assert.deepEqual(s.state(), { baseFee: 5n, tip: 7n });
  assert.deepEqual(s.fees(), { maxPriorityFeePerGas: 7n, maxFeePerGas: 17n });
});
