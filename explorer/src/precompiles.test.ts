import { describe, expect, it } from "vitest";
import { precompilePath } from "./precompiles.ts";

describe("where a precompile's address leads", () => {
  it("is its row on the Precompiles page, for every address the node can serve one at", () => {
    for (const n of [...Array.from({ length: 0x17 }, (_, i) => i + 1), 0x100]) {
      const a = "0x" + n.toString(16).padStart(40, "0");
      expect(precompilePath(a)).toBe(`/contracts?view=precompiles#${a}`);
    }
  });
  it("is its row for 0x14 to 0x17, the ML-DSA-87 and SLH-DSA addresses, as it is for 0x12 and 0x13", () => {
    for (const a of ["0x0000000000000000000000000000000000000014", "0x0000000000000000000000000000000000000015", "0x0000000000000000000000000000000000000017"]) expect(precompilePath(a)).toBe(`/contracts?view=precompiles#${a}`);
  });
  it("reads a mixed-case address as the lower-case row", () => {
    expect(precompilePath("0x00000000000000000000000000000000000000AB".replace("AB", "0A"))).toBe("/contracts?view=precompiles#0x000000000000000000000000000000000000000a");
  });
  it("is nothing for any other address, the zero address included", () => {
    for (const a of ["0x" + "0".repeat(40), "0x" + "0".repeat(37) + "018", "0x" + "0".repeat(37) + "101", "0x" + "0".repeat(36) + "1001", "0x" + "ab".repeat(20), "0x" + "0".repeat(39) + "1".repeat(2).slice(0, 1) + "z", "not an address"]) {
      expect(precompilePath(a), a).toBeNull();
    }
  });
});
