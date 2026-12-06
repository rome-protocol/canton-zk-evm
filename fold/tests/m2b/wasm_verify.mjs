// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
// Checks the real folds of a folder (the shape fold/tests/real_fold.rs documents) through the explorer's WebAssembly module, the module the Verify
// panel loads: every fold-<k>.proof must answer `ok`, and the same fold with one hash changed must answer `no`. Times each call.
// Usage: node wasm_verify.mjs <zk_explorer_verify_stark.wasm> <folder>
import { readFileSync, existsSync } from "node:fs";

const [wasmPath, dir] = process.argv.slice(2);
const text = (f) => readFileSync(`${dir}/${f}`, "utf8");
const keys = Object.fromEntries(text("keys.txt").split("\n").filter(Boolean).map((l) => l.split("=")));
const hex = (h) => Uint8Array.from(Buffer.from(h.replace(/^0x/, ""), "hex"));
const hashes = text("hashes.txt").split("\n").map((l) => l.trim()).filter(Boolean);
const first = Number(keys.first ?? 1);
const { instance } = await WebAssembly.instantiate(readFileSync(wasmPath), {});
const x = instance.exports;
const put = (bytes) => {
  const p = x.alloc(bytes.length);
  new Uint8Array(x.memory.buffer, p, bytes.length).set(bytes);
  return p;
};
function verify(proof, line) {
  const pins = new Uint8Array([...hex(keys.programVK), ...hex(keys.rootC), 3]);
  const l = new TextEncoder().encode(line);
  const at = [put(pins), put(hex(keys.foldRoot)), put(proof), put(l)];
  const n = x.verify_fold(at[0], at[1], at[2], proof.length, at[3], l.length);
  const out = new TextDecoder().decode(new Uint8Array(x.memory.buffer, x.answer_ptr(), n));
  [65, 32, proof.length, l.length].forEach((len, i) => x.dealloc(at[i], len));
  return out;
}
let bad = 0;
for (let k = 2; k <= hashes.length; k++) {
  if (!existsSync(`${dir}/fold-${k}.proof`)) continue;
  const proof = new Uint8Array(readFileSync(`${dir}/fold-${k}.proof`));
  const window = hashes.slice(0, k);
  const t0 = performance.now();
  const ok = verify(proof, `${first},${k},${window.join("")}`);
  const ms = performance.now() - t0;
  const changed = window.slice();
  changed[k >> 1] = changed[k >> 1].slice(0, 62) + (changed[k >> 1].endsWith("00") ? "01" : "00");
  const no = verify(proof, `${first},${k},${changed.join("")}`);
  const as_wanted = ok.startsWith("ok ") && no.startsWith("no ");
  if (!as_wanted) bad++;
  console.log(`wasm fold-${k}: ${ms.toFixed(1)} ms, ${ok.split(" ")[0]}, changed hash: ${no.split(" ")[0]}${as_wanted ? "" : "  FAIL " + ok + " | " + no}`);
}
process.exit(bad ? 1 : 0);
