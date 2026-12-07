import { createHash } from "node:crypto";
import { describe, expect, it, vi } from "vitest";
import type { KeyRangePin } from "../pins.ts";
import {
  checkBlock, downloadProof, HASH_MISMATCH, keyBytes, KEY_BYTES, MAX_PROOF_BYTES, missingProofNote, PROOF_GAP_AFTER_MS, ProofNotHeld, PLAIN_IN_PLONK, PLONK_IN_STARK, PROOF_ROUTE, sha256Hex, type BlockFields, type BlockPins, type Verifier,
} from "./verifier.ts";

const VK = "0x" + "a1".repeat(32), ROOT = "0x" + "b2".repeat(32);
const PROOF = new Uint8Array(Array.from({ length: 3000 }, (_, i) => (i * 13) % 251));
const SHA = createHash("sha256").update(PROOF).digest("hex");
const plonkRange: KeyRangePin = { programVK: VK, rootC: ROOT, zisk: "1.4.0", kind: "plonk", fromBlock: 0, untilBlock: 100 };
const starkRange: KeyRangePin = { programVK: VK, rootC: ROOT, zisk: "1.4.0", kind: "stark", fromBlock: 100, untilBlock: null };
const keys = [plonkRange, starkRange];
const inStark: BlockPins = { programVK: VK, rootC: ROOT, zisk: "1.4.0", kind: "stark", keys };
const inPlonk: BlockPins = { programVK: VK, rootC: ROOT, zisk: "1.4.0", kind: "plonk", keys };
const plonkBlock: BlockFields = { proofHex: "ee".repeat(1344), headerHex: "f9".repeat(40), txsHex: "02".repeat(20) };
const starkBlock: BlockFields = { proofHex: "", proofSha256: SHA, headerHex: "f9".repeat(40), txsHex: "02".repeat(20) };

/** A stand-in for the loaded module that records what it was asked, and answers what it is told to. */
function module(answer = "ok x") {
  const calls: { plonk: unknown[][]; keys: unknown[][] } = { plonk: [], keys: [] };
  const verify: Verifier = Object.assign((b: BlockFields, p: unknown) => { calls.plonk.push([b, p]); return answer; }, {
    withKeys: (k: KeyRangePin[], proof: Uint8Array | null, line: string) => { calls.keys.push([k, proof, line]); return answer; },
  });
  return { verify, calls };
}
const noPaint = { beforeCheck: async () => undefined };

describe("checkBlock", () => {
  it("runs a PLONK block in a PLONK range as it always was: the PLONK check, with the three pins and nothing else, and no download", async () => {
    const m = module("no the proof does not verify");
    const fetchProof = vi.fn();
    const got = await checkBlock(m.verify, plonkBlock, inPlonk, { ...noPaint, fetchProof });
    expect(got.line).toBe("no the proof does not verify");
    expect(m.calls.plonk).toEqual([[plonkBlock, { programVK: VK, rootC: ROOT, zisk: "1.4.0" }]]);
    expect(m.calls.keys).toHaveLength(0);
    expect(fetchProof).not.toHaveBeenCalled();
  });

  it("runs a PLONK block with no kind in its pins (a server from before the STARK) the same way", async () => {
    const m = module();
    await checkBlock(m.verify, plonkBlock, { programVK: VK, rootC: ROOT, zisk: "1.3.1" });
    expect(m.calls.plonk).toHaveLength(1);
    expect(m.calls.keys).toHaveLength(0);
  });

  it("downloads a STARK block's proof by the hash the record names, checks its SHA-256 here, and hands the bytes and the ranges to the module", async () => {
    const m = module("ok yes");
    const steps: string[] = [];
    const fetchProof = vi.fn(async () => PROOF);
    const got = await checkBlock(m.verify, starkBlock, inStark, { ...noPaint, fetchProof, step: (s) => steps.push(s) });
    expect(got.line).toBe("ok yes");
    expect(fetchProof).toHaveBeenCalledWith(SHA);
    expect(steps).toEqual(["proof", "check"]);
    expect(m.calls.plonk).toHaveLength(0);
    expect(m.calls.keys).toEqual([[keys, PROOF, `${starkBlock.headerHex},${starkBlock.txsHex}`]]);
  });

  it("shows a failed check when the downloaded proof is not the one the hash names, and never gives it to the module", async () => {
    const m = module("ok must not be asked");
    const other = Uint8Array.from(PROOF);
    other[5] = (other[5] ?? 0) ^ 1;
    const got = await checkBlock(m.verify, starkBlock, inStark, { ...noPaint, fetchProof: async () => other });
    expect(got.line).toBe(`no ${HASH_MISMATCH}`);
    expect(m.calls.keys).toHaveLength(0);
    // Shorter, longer and empty bytes are the same refusal.
    for (const bytes of [PROOF.slice(1), new Uint8Array([...PROOF, 0]), new Uint8Array(0)]) {
      expect((await checkBlock(m.verify, starkBlock, inStark, { ...noPaint, fetchProof: async () => bytes })).line).toBe(`no ${HASH_MISMATCH}`);
    }
    expect(m.calls.keys).toHaveLength(0);
  });

  it("refuses a STARK's hash for a block in a PLONK range with the sidecar's words, before any download", async () => {
    const m = module();
    const fetchProof = vi.fn();
    expect((await checkBlock(m.verify, starkBlock, inPlonk, { ...noPaint, fetchProof })).line).toBe(`no ${PLAIN_IN_PLONK}`);
    expect(fetchProof).not.toHaveBeenCalled();
    expect(m.calls.keys).toHaveLength(0);
    expect(m.calls.plonk).toHaveLength(0);
  });

  it("gives a PLONK proof for a block in a STARK range to the module, with the PLONK line, which refuses it by the sidecar's own rule", async () => {
    const m = module(`no ${PLONK_IN_STARK}`);
    const fetchProof = vi.fn();
    const got = await checkBlock(m.verify, plonkBlock, inStark, { ...noPaint, fetchProof });
    expect(got.line).toBe(`no ${PLONK_IN_STARK}`);
    expect(m.calls.keys).toEqual([[keys, null, `${plonkBlock.proofHex},${plonkBlock.headerHex},${plonkBlock.txsHex}`]]);
    expect(m.calls.plonk).toHaveLength(0);
    expect(fetchProof).not.toHaveBeenCalled();
  });

  it("falls back to the one key it is given when the pins list no ranges, and refuses a stand-in that cannot run a STARK", async () => {
    const m = module();
    await checkBlock(m.verify, starkBlock, { programVK: VK, rootC: ROOT, zisk: "1.4.0", kind: "stark" }, { ...noPaint, fetchProof: async () => PROOF });
    expect(m.calls.keys[0]![0]).toEqual([{ programVK: VK, rootC: ROOT, zisk: "1.4.0", kind: "stark", fromBlock: 0, untilBlock: null }]);
    const plain: Verifier = () => "ok x";
    await expect(checkBlock(plain, starkBlock, inStark, { ...noPaint, fetchProof: async () => PROOF })).rejects.toThrow(/cannot run a block that is proven with a STARK/);
  });

  it("lets a failed download stop the check with its own message, and times only the module's run", async () => {
    const m = module();
    await expect(checkBlock(m.verify, starkBlock, inStark, { ...noPaint, fetchProof: async () => { throw new Error("The explorer does not hold this block's proof."); } })).rejects.toThrow("does not hold");
    let t = 0;
    const got = await checkBlock(m.verify, starkBlock, inStark, { beforeCheck: async () => { t += 5000; }, now: () => (t += 7), fetchProof: async () => PROOF });
    expect(got.ms).toBe(7); // the clock moved 5000 in the wait before the check and 7 across the run
  });

  it("does the wait before the check once the proof is in, and not before the download", async () => {
    const order: string[] = [];
    await checkBlock(module().verify, starkBlock, inStark, { beforeCheck: async () => { order.push("paint"); }, fetchProof: async () => { order.push("download"); return PROOF; } });
    expect(order).toEqual(["download", "paint"]);
  });
});

describe("downloadProof", () => {
  const answer = (status: number, body: BodyInit | null = null, headers: Record<string, string> = {}) => vi.fn(async () => new Response(body, { status, headers })) as unknown as typeof fetch;

  it("fetches the route of the hash and returns the bytes", async () => {
    const fetcher = answer(200, PROOF as BufferSource);
    expect(await downloadProof(SHA, fetcher)).toEqual(PROOF);
    expect(fetcher).toHaveBeenCalledWith(`/api/proof/${SHA}`);
    expect(PROOF_ROUTE(SHA)).toBe(`/api/proof/${SHA}`);
  });

  it("says so when the explorer does not hold the proof, or cannot read it", async () => {
    await expect(downloadProof(SHA, answer(404))).rejects.toThrow("does not hold this block's proof");
    await expect(downloadProof(SHA, answer(404))).rejects.toBeInstanceOf(ProofNotHeld);
    await expect(downloadProof(SHA, answer(502))).rejects.toThrow("could not be downloaded (502)");
    await expect(downloadProof(SHA, answer(429))).rejects.toThrow("could not be downloaded (429)");
  });

  it("refuses a proof longer than a proof may be, by its announced length or by its bytes", async () => {
    await expect(downloadProof(SHA, answer(200, "x", { "content-length": String(MAX_PROOF_BYTES + 1) }))).rejects.toThrow("longer than a proof may be");
    await expect(downloadProof(SHA, answer(200, new Uint8Array(MAX_PROOF_BYTES + 1)))).rejects.toThrow("longer than a proof may be");
    expect((await downloadProof(SHA, answer(200, new Uint8Array(MAX_PROOF_BYTES)))).length).toBe(MAX_PROOF_BYTES);
  });
});

describe("sha256Hex", () => {
  it("is the SHA-256 of the bytes in lowercase hex, as the record writes it", async () => {
    expect(await sha256Hex(PROOF)).toBe(SHA);
    expect(await sha256Hex(new Uint8Array(0))).toBe("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
  });
});

describe("keyBytes", () => {
  it("writes each key as the program key, the root, the kind byte and the two block numbers, little-endian: 81 bytes", () => {
    const b = keyBytes(keys);
    expect(b).toHaveLength(2 * KEY_BYTES);
    expect(KEY_BYTES).toBe(81);
    expect([...b.slice(0, 32)]).toEqual(Array(32).fill(0xa1));
    expect([...b.slice(32, 64)]).toEqual(Array(32).fill(0xb2));
    expect(b[64]).toBe(2); // PLONK on 1.4.0
    expect([...b.slice(65, 73)]).toEqual([0, 0, 0, 0, 0, 0, 0, 0]);
    expect([...b.slice(73, 81)]).toEqual([100, 0, 0, 0, 0, 0, 0, 0]);
    const second = b.slice(KEY_BYTES);
    expect(second[64]).toBe(3); // the STARK
    expect([...second.slice(65, 73)]).toEqual([100, 0, 0, 0, 0, 0, 0, 0]);
    expect([...second.slice(73, 81)]).toEqual(Array(8).fill(255)); // no end
  });

  it("takes a block number beyond 32 bits, and the PLONK releases' bytes", () => {
    const big = keyBytes([{ ...plonkRange, zisk: "1.3.2", fromBlock: 2 ** 40 + 5, untilBlock: 2 ** 41 }]);
    expect(big[64]).toBe(1);
    expect([...big.slice(65, 73)]).toEqual([5, 0, 0, 0, 0, 1, 0, 0]);
    expect([...big.slice(73, 81)]).toEqual([0, 0, 0, 0, 0, 2, 0, 0]);
    expect(keyBytes([{ ...plonkRange, zisk: "1.3.1" }])[64]).toBe(0);
  });

  it("refuses a key with no release, a STARK on a release that has none, an unknown release and a pin that is not 32 bytes", () => {
    expect(() => keyBytes([{ ...plonkRange, zisk: undefined }])).toThrow("name no ZisK release");
    expect(() => keyBytes([{ ...starkRange, zisk: "1.3.2" }])).toThrow("has no STARK check");
    expect(() => keyBytes([{ ...plonkRange, zisk: "1.2.0" }])).toThrow("not a release this check knows");
    expect(() => keyBytes([{ ...plonkRange, programVK: "0x12" }])).toThrow("64 hex digits");
    expect(() => keyBytes([{ ...plonkRange, rootC: "zz".repeat(32) }])).toThrow("64 hex digits");
  });
});

describe("missingProofNote", () => {
  const now = Date.parse("2026-12-08T12:00:00.000Z");
  const ago = (ms: number) => new Date(now - ms).toISOString();

  it("says the proof is on its way for a block that became final a few minutes ago, and for one whose time is in the future (a clock apart)", () => {
    for (const at of [ago(11 * 60_000), ago(0), ago(-30_000), ago(PROOF_GAP_AFTER_MS - 1)]) {
      const n = missingProofNote(at, now);
      expect(n.soon).toBe(true);
      expect(n.text).toBe("This block's proof is not in the public archive yet. Proofs reach it a few minutes after the block is final, so try again shortly.");
    }
  });

  it("calls it a gap in the archive for a block that has been final for an hour or more", () => {
    expect(PROOF_GAP_AFTER_MS).toBe(3_600_000);
    for (const at of [ago(PROOF_GAP_AFTER_MS), ago(3 * 24 * 3_600_000)]) {
      const n = missingProofNote(at, now);
      expect(n.soon).toBe(false);
      expect(n.text).toMatch(/^The public archive does not hold this block's proof\./);
    }
  });

  it("does not promise a short wait when it does not know when the block became final", () => {
    for (const at of [null, undefined, "", "not a time"]) {
      const n = missingProofNote(at, now);
      expect(n.soon).toBe(true);
      expect(n.text).toContain("if this block is new, try again shortly");
    }
  });
});
