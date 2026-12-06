// node --test scripts/rate-file.test.mjs : no chain needed.
import test from "node:test";
import assert from "node:assert/strict";
import { parseRate, nextRate, readRateFile } from "./rate-file.mjs";

test("parseRate: numbers, stop, and nothing else", () => {
  assert.equal(parseRate("17.3\n"), 17.3);
  assert.equal(parseRate("  4 "), 4);
  assert.equal(parseRate("0"), 0);
  assert.equal(parseRate("stop"), "stop");
  assert.equal(parseRate(" STOP\n"), "stop");
  for (const bad of ["", "   ", "abc", "-3", "1e3", "1.", ".5", "NaN", "Infinity", "3 4", undefined, null]) assert.equal(parseRate(bad), null, JSON.stringify(bad));
});

test("nextRate: a good value replaces the last, anything else keeps it", () => {
  assert.deepEqual(nextRate("12.5", 3), { rate: 12.5, stop: false });
  assert.deepEqual(nextRate("junk", 3), { rate: 3, stop: false });
  assert.deepEqual(nextRate(undefined, 3), { rate: 3, stop: false });
  assert.deepEqual(nextRate("", 3), { rate: 3, stop: false });
  assert.deepEqual(nextRate("stop", 3), { rate: 3, stop: true });
});

test("readRateFile: a missing or unreadable file keeps the last rate", () => {
  const boom = () => { throw Object.assign(new Error("ENOENT"), { code: "ENOENT" }); };
  assert.deepEqual(readRateFile("/nope", 6, boom), { rate: 6, stop: false });
  assert.deepEqual(readRateFile("/x", 6, () => "9\n"), { rate: 9, stop: false });
  assert.deepEqual(readRateFile("/x", 6, () => "stop\n"), { rate: 6, stop: true });
});

test("readRateFile reads a real file", async () => {
  const { mkdtempSync, writeFileSync, rmSync } = await import("node:fs");
  const { tmpdir } = await import("node:os");
  const d = mkdtempSync(`${tmpdir()}/rate-`);
  try {
    writeFileSync(`${d}/rate`, "2.5\n");
    assert.deepEqual(readRateFile(`${d}/rate`, 0), { rate: 2.5, stop: false });
    assert.deepEqual(readRateFile(`${d}/missing`, 2.5), { rate: 2.5, stop: false });
  } finally { rmSync(d, { recursive: true, force: true }); }
});
