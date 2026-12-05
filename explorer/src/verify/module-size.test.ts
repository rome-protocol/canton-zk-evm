import { readFileSync } from "node:fs";
import { brotliCompressSync, gzipSync } from "node:zlib";
import { describe, expect, it, vi } from "vitest";
import { moduleUrlFor, readModuleSize, STARK_MODULE_URL, VERIFY_MODULE_URL } from "./module-size.ts";
import { formatSize } from "./VerifyPanel.tsx";

const answer = (status: number, headers: Record<string, string> = {}) => vi.fn(async () => new Response(null, { status, headers }));

describe("the check's file size", () => {
  it("is where the explorer serves the files: the PLONK module, and the STARK module for a block of a STARK range", () => {
    expect(VERIFY_MODULE_URL).toBe("/verify/zk_explorer_verify.wasm");
    expect(STARK_MODULE_URL).toBe("/verify/zk_explorer_verify_stark.wasm");
    expect(moduleUrlFor("stark")).toBe(STARK_MODULE_URL);
    expect(moduleUrlFor("plonk")).toBe(VERIFY_MODULE_URL);
    expect(moduleUrlFor(undefined)).toBe(VERIFY_MODULE_URL);
  });

  it("asks with a HEAD, so nothing is downloaded, and reads the length", async () => {
    const fetcher = answer(200, { "content-length": "170260" });
    expect(await readModuleSize("/x.wasm", fetcher)).toBe(170260);
    expect(fetcher).toHaveBeenCalledWith("/x.wasm", { method: "HEAD" });
  });

  it("reads a size over a megabyte, and the panel says it in MB", async () => {
    const size = await readModuleSize("/x.wasm", answer(200, { "content-length": "2500000" }));
    expect(size).toBe(2_500_000);
    expect(formatSize(size!)).toBe("2.5 MB");
    expect(formatSize(170_260)).toBe("170 KB");
  });

  it("does not know the size when there is no length, a bad one, a zero, or an error status", async () => {
    expect(await readModuleSize("/x.wasm", answer(200))).toBeUndefined();
    expect(await readModuleSize("/x.wasm", answer(200, { "content-length": "many" }))).toBeUndefined();
    expect(await readModuleSize("/x.wasm", answer(200, { "content-length": "0" }))).toBeUndefined();
    expect(await readModuleSize("/x.wasm", answer(404, { "content-length": "9" }))).toBeUndefined();
  });

  it("does not know the size when the server cannot be reached", async () => {
    expect(await readModuleSize("/x.wasm", vi.fn(async () => { throw new TypeError("offline"); }))).toBeUndefined();
  });
});

// The REAL built files, from the explorer's CI job (VERIFY_WASM and VERIFY_STARK_WASM are their paths): what a visitor downloads. A PLONK block downloads the PLONK module, which must stay about the
// size it was before the STARK check existed (174,137 bytes, 61,902 gzipped, then; the bounds are those plus a small margin), and the STARK module, which holds ZisK's STARK verifier, must stay about its measured size.
// Raw sizes are bounded and the compressed sizes are printed for the README. A bound that is hit is a decision to make, not a number to raise: say what grew.
const PLONK_WASM = process.env.VERIFY_WASM, STARK_WASM = process.env.VERIFY_STARK_WASM;
const PLONK_MAX = 190_000, PLONK_GZIP_MAX = 68_000, PLONK_BROTLI_MAX = 56_000, STARK_MAX = 5_900_000;

// The verify-wasm job sets VERIFY_WASM_REQUIRED: there, a module that is not given is a failure, so a bound cannot vanish by a lost variable.
if (process.env.VERIFY_WASM_REQUIRED === "1") {
  describe("the built modules are given to the size tests", () => {
    it("names both files", () => {
      expect(PLONK_WASM, "VERIFY_WASM").toBeTruthy();
      expect(STARK_WASM, "VERIFY_STARK_WASM").toBeTruthy();
    });
  });
}

describe.skipIf(!PLONK_WASM)("the built PLONK module's size", () => {
  const file = () => readFileSync(PLONK_WASM!);
  it("is about what a PLONK block has always downloaded, with none of the STARK check in it", () => {
    const bytes = file();
    console.log(`PLONK module: ${bytes.length} bytes, gzip ${gzipSync(bytes, { level: 9 }).length}, brotli ${brotliCompressSync(bytes).length}`);
    expect(bytes.length).toBeGreaterThan(100_000);
    expect(bytes.length).toBeLessThanOrEqual(PLONK_MAX);
    expect(gzipSync(bytes, { level: 9 }).length).toBeLessThanOrEqual(PLONK_GZIP_MAX);
    expect(brotliCompressSync(bytes).length).toBeLessThanOrEqual(PLONK_BROTLI_MAX);
  });
});

describe.skipIf(!STARK_WASM)("the built STARK module's size", () => {
  it("stays about its measured size, and is the one that carries the STARK check", () => {
    const bytes = readFileSync(STARK_WASM!);
    console.log(`STARK module: ${bytes.length} bytes, gzip ${gzipSync(bytes, { level: 9 }).length}, brotli ${brotliCompressSync(bytes).length}`);
    expect(bytes.length).toBeGreaterThan(4_500_000);
    expect(bytes.length).toBeLessThanOrEqual(STARK_MAX);
    if (PLONK_WASM) expect(bytes.length).toBeGreaterThan(readFileSync(PLONK_WASM).length * 20);
  });
});
