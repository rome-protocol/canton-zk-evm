// The WebAssembly leanSPHINCS signer (snap/leansphincs), built, in Node. It runs when LEANSPHINCS_WASM names the built file (./build.sh puts it at
// leansphincs/dist/leansphincs.wasm); with LEANSPHINCS_WASM_REQUIRED=1 a missing file fails instead of skipping.
// Seeds and messages are derived, never literal: S[i] = 37 i + 11 and m_j[i] = (7 i + 3 + j) mod 256, so m_0 is leanVM's known-answer message.
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { beforeAll, describe, expect, it } from "vitest";
import { loadLeanSphincs, type LeanSphincs } from "../src/leansphincs.ts";

const WASM = process.env.LEANSPHINCS_WASM;
const REQUIRED = process.env.LEANSPHINCS_WASM_REQUIRED === "1";
const KNOWN_ANSWER = resolve(import.meta.dirname, "../../guest/leansphincs/tests/data/known_answer.hex");
const seed = () => Uint8Array.from({ length: 32 }, (_, i) => (37 * i + 11) % 256);
const message = (j: number) => Uint8Array.from({ length: 40 }, (_, i) => (7 * i + 3 + j) % 256);
const bytes = (n: number) => new Uint8Array(n);
const unhex = (line: string) => Uint8Array.from(line.trim().match(/../g)!, (b) => parseInt(b, 16));
// The eight names the module defines, and the two memory-layout globals rustc adds to every wasm32 cdylib (constants, not functions).
const EXPORTS = ["alloc", "dealloc", "free_key", "keygen", "memory", "sign", "signature_limit", "verify"];
const LINKER_GLOBALS = ["__data_end", "__heap_base"];

it("the built module is there when it is required", () => {
  if (REQUIRED) expect(WASM !== undefined && existsSync(WASM)).toBe(true);
});

describe.skipIf(WASM === undefined || !existsSync(WASM))("the leanSPHINCS module", () => {
  // Read in beforeAll: the body of a skipped describe still runs when the tests are collected.
  let wasm: Uint8Array<ArrayBuffer>, publicLine: Uint8Array, signatureLine: Uint8Array;
  beforeAll(() => {
    wasm = new Uint8Array(readFileSync(WASM!));
    const lines = readFileSync(KNOWN_ANSWER, "utf8").trim().split("\n").map((line) => unhex(line));
    [publicLine, signatureLine] = [lines[0]!, lines[1]!];
  });
  const load = (): Promise<LeanSphincs> => loadLeanSphincs(wasm);
  const flips = (a: Uint8Array) => [0, a.length >> 1, a.length - 1].map((at) => { const c = a.slice(); c[at]! ^= 1; return c; });

  it("W1: imports nothing, exports its eight names and the two linker globals and nothing else, and carries the scheme's limit", async () => {
    const module = new WebAssembly.Module(wasm);
    expect(WebAssembly.Module.imports(module)).toEqual([]);
    const exports = WebAssembly.Module.exports(module);
    expect(exports.map((e) => e.name).sort()).toEqual([...LINKER_GLOBALS, ...EXPORTS]);
    expect(exports.filter((e) => e.kind === "global").map((e) => e.name).sort()).toEqual(LINKER_GLOBALS);
    expect((await load()).signatureLimit).toBe(130687);
  });

  it("W2: the known-answer key and signature, and the wasm verify accepts them", async () => {
    const lib = await load(), signer = lib.keygen(seed());
    expect(signer.publicKey).toEqual(publicLine);
    const signature = signer.sign(message(0));
    expect(signature).toEqual(signatureLine);
    expect(lib.verify(signer.publicKey, message(0), signature)).toBe(true);
    signer.free();
  });

  it("W3: a flipped bit in the message or the signature fails", async () => {
    const lib = await load();
    for (const bad of flips(message(0))) expect(lib.verify(publicLine, bad, signatureLine)).toBe(false);
    for (const bad of flips(signatureLine)) expect(lib.verify(publicLine, message(0), bad)).toBe(false);
    for (const bad of flips(publicLine)) expect(lib.verify(bad, message(0), signatureLine)).toBe(false);
  });

  it("W4: one key signs m_1 to m_10, each one verifies, and m_0 still gives the known answer", async () => {
    const lib = await load(), signer = lib.keygen(seed());
    for (let j = 1; j <= 10; j++) expect(lib.verify(signer.publicKey, message(j), signer.sign(message(j)))).toBe(true);
    expect(signer.sign(message(0))).toEqual(signatureLine);
    signer.free();
  });

  it("W5: wrong lengths are refused, and a freed signer does not sign", async () => {
    const lib = await load();
    for (const n of [0, 31, 33]) expect(() => lib.keygen(bytes(n))).toThrow(RangeError);
    const signer = lib.keygen(seed());
    for (const n of [39, 41]) expect(() => signer.sign(bytes(n))).toThrow(RangeError);
    // The known answer with one byte added (the module would read only the valid prefix and accept) and with one byte cut.
    const [added, cut] = [(a: Uint8Array) => Uint8Array.from([...a, 0]), (a: Uint8Array) => a.slice(0, -1)];
    for (const change of [added, cut]) {
      expect(lib.verify(change(publicLine), message(0), signatureLine)).toBe(false);
      expect(lib.verify(publicLine, change(message(0)), signatureLine)).toBe(false);
      expect(lib.verify(publicLine, message(0), change(signatureLine))).toBe(false);
    }
    signer.free();
    expect(() => signer.sign(message(0))).toThrow("freed");
  });
});
