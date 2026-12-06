import { createHash } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { parsePins } from "../../server/config.ts";
import type { KeyRangePin } from "../pins.ts";
import { checkBlock, checkCheckpoint, fetchVerifier, FOLD_KEYS_NOT_PINS, loadVerifier, parseAnswer, parseFoldAnswer, pinBytes, PLAIN_IN_PLONK, PLONK_IN_STARK, type BlockFields, type CheckpointFields, type Verifier } from "./verifier.ts";

const fixture = (path: string) => readFileSync(new URL(`../../../${path}`, import.meta.url));
const parsed = parsePins(fixture("prover/fixtures/session.txt").toString(), "session.txt");
// The check takes the release from the pins it is given, as the page does from the key range of the block: the session's is the first range's (ZisK 1.4.0).
const pins = { ...parsed, zisk: parsed.keys[0]!.zisk };
const proofHex = fixture("prover/fixtures/wrapped-proof.hex").toString().trim();
// A real block, but not the one the session proof is for.
const other = JSON.parse(fixture("sidecar/tests/fixtures/block.json").toString()) as { header: string; txs: string };
const block: BlockFields = { proofHex, headerHex: other.header, txsHex: other.txs };

describe("pinBytes", () => {
  it("reads 0x and bare hex, any case, into the program key and then the root", () => {
    const bytes = pinBytes({ programVK: "0x" + "01".repeat(32), rootC: "AB".repeat(32), zisk: "1.3.1" });
    expect([...bytes.slice(0, 32)]).toEqual(Array(32).fill(1));
    expect([...bytes.slice(32, 64)]).toEqual(Array(32).fill(0xab));
    expect(bytes).toHaveLength(65);
    expect(bytes[64]).toBe(0);
  });
  it("ends with the ZisK release: 0 for 1.3.1, 1 for 1.3.2 and 2 for 1.4.0", () => {
    const pins = { programVK: "0x" + "01".repeat(32), rootC: "0x" + "02".repeat(32) };
    expect(pinBytes({ ...pins, zisk: "1.3.1" })[64]).toBe(0);
    expect(pinBytes({ ...pins, zisk: "1.3.2" })[64]).toBe(1);
    expect(pinBytes({ ...pins, zisk: "1.4.0" })[64]).toBe(2);
  });
  it("ends with 3 for the plain STARK, which only 1.4.0 has", () => {
    const pins = { programVK: "0x" + "01".repeat(32), rootC: "0x" + "02".repeat(32), kind: "stark" as const };
    expect(pinBytes({ ...pins, zisk: "1.4.0" })[64]).toBe(3);
    expect(() => pinBytes({ ...pins, zisk: "1.3.2" })).toThrow("no STARK check");
    expect(() => pinBytes(pins)).toThrow("no STARK check");
  });
  it("refuses pins that name no release, instead of checking under 1.3.1's key", () => {
    expect(() => pinBytes({ programVK: "00".repeat(32), rootC: "00".repeat(32) })).toThrow("name no ZisK release");
    expect(() => pinBytes({ programVK: "00".repeat(32), rootC: "00".repeat(32), zisk: "" })).toThrow("not a release this check knows");
  });
  it("refuses a release it does not know", () => {
    expect(() => pinBytes({ programVK: "00".repeat(32), rootC: "00".repeat(32), zisk: "1.2.0" })).toThrow("not a release this check knows");
  });
  it("refuses a pin that is not 32 bytes of hex", () => {
    for (const bad of ["", "0x12", "zz".repeat(32), "00".repeat(33)]) {
      expect(() => pinBytes({ programVK: bad, rootC: "00".repeat(32), zisk: "1.3.1" })).toThrow("64 hex digits");
    }
  });
});

describe("parseAnswer", () => {
  it("reads a refusal with its reason", () => {
    expect(parseAnswer("no the proof does not verify")).toEqual({ ok: false, reason: "the proof does not verify" });
  });
  it("reads a pass with its ten facts", () => {
    const a = parseAnswer("ok vk root hash parent 7 state 12 30000000 21000 1");
    expect(a).toEqual({ ok: true, programVK: "vk", rootC: "root", blockHash: "hash", parentHash: "parent", number: "7", stateRoot: "state", timestamp: "12", gasLimit: "30000000", gasUsed: "21000", txCount: "1" });
  });
  it("refuses an answer that is in neither form", () => {
    for (const bad of ["", "no", "ok a b", "maybe"]) expect(() => parseAnswer(bad)).toThrow("not in its form");
  });
});

// The built modules, from the explorer's CI job: VERIFY_WASM is the path of the PLONK module (the one a PLONK block downloads) and VERIFY_STARK_WASM that of the module with the STARK check in it.
// The PLONK check is in both, and the same cases run on each: the answers must be the sidecar's (the Rust tests in explorer/verify/tests/ hold the same cases against the sidecar itself).
const PLONK_WASM = process.env.VERIFY_WASM;
const STARK_WASM = process.env.VERIFY_STARK_WASM;
// The verify-wasm job sets VERIFY_WASM_REQUIRED: there, a built module that is not given is a failure, not a skipped test.
if (process.env.VERIFY_WASM_REQUIRED === "1") {
  describe("the built modules are given to the tests", () => {
    it("names both files", () => {
      expect(PLONK_WASM, "VERIFY_WASM").toBeTruthy();
      expect(STARK_WASM, "VERIFY_STARK_WASM").toBeTruthy();
    });
  });
}
describe.each([["PLONK module", PLONK_WASM], ["STARK module", STARK_WASM]] as const)("the built %s, through the loader", (_name, path) => { describe.skipIf(!path)("the PLONK check", () => {
  const load = (): Promise<Verifier> => loadVerifier(readFileSync(path!));

  it("passes the proof with its own block: the real ZisK 1.4.0 proof of block 1 and that block's own header and transactions", async () => {
    const own = JSON.parse(fixture("prover/fixtures/block1.json").toString()) as { hash: string; number: number; header: string; txs: string };
    const line = (await load())({ proofHex, headerHex: own.header, txsHex: own.txs }, pins);
    const answer = parseAnswer(line);
    expect(answer).toMatchObject({ ok: true, blockHash: own.hash, number: String(own.number), programVK: pins.programVK.replace(/^0x/, ""), rootC: pins.rootC.replace(/^0x/, "") });
  });
  it("passes the proof and refuses a header that is not its block's", async () => {
    expect((await load())(block, pins)).toBe("no the header does not hash to the proven block hash");
  });
  it("refuses a proof with one byte flipped", async () => {
    const flipped = proofHex.slice(0, 20) + (proofHex[20] === "0" ? "1" : "0") + proofHex.slice(21);
    expect((await load())({ ...block, proofHex: flipped }, pins)).toBe("no the proof does not verify");
  });
  it("refuses a proof made for other pins", async () => {
    const wrong = { ...pins, programVK: "0x" + "00".repeat(32) };
    expect((await load())(block, wrong)).toBe("no the proof was made by another program or ZisK release");
  });
  it("takes the release from the pins: the session proof is a 1.4.0 proof, so only the 1.4.0 key checks it, and the page cannot name another release", async () => {
    const verify = await load();
    const key = pins.keys[0]!;
    expect(key.zisk).toBe("1.4.0");
    expect(verify(block, { ...pins, zisk: "1.4.0" })).toBe("no the header does not hash to the proven block hash");
    for (const zisk of ["1.3.1", "1.3.2"]) expect(verify(block, { ...pins, zisk })).toBe("no the proof does not verify");
    expect(() => verify(block, { ...pins, zisk: "1.2.0" })).toThrow("not a release this check knows");
  });
  it("answers a malformed line, and keeps answering after one", async () => {
    const verify = await load();
    expect(verify({ ...block, txsHex: "xyz" }, pins)).toBe("no malformed input");
    expect(verify({ proofHex: "", headerHex: "", txsHex: "" }, pins)).toBe("no the proof is not 1,344 bytes");
    expect(verify(block, pins)).toBe("no the header does not hash to the proven block hash");
  });
  it("turns what it answers into a refusal the page can show", async () => {
    expect(parseAnswer((await load())(block, pins))).toEqual({ ok: false, reason: "the header does not hash to the proven block hash" });
  });
  it("is timed once, for the README (printed, not asserted)", async () => {
    const verify = await load();
    const time = () => { const t = performance.now(); verify(block, pins); return Math.round(performance.now() - t); };
    console.log(`one check in Node: first ${time()} ms, second ${time()} ms`);
  });
}); });

// What the PLONK module does not hold: the STARK check. A page that gets it for a block of a STARK range is refused, and a PLONK block downloads no more than it did before.
describe.skipIf(!PLONK_WASM)("the built PLONK module, which holds the PLONK check alone", () => {
  const load = (): Promise<Verifier> => loadVerifier(readFileSync(PLONK_WASM!));
  const own = JSON.parse(fixture("prover/fixtures/block1.json").toString()) as { hash: string; number: number; header: string; txs: string };

  it("has no key-list, STARK or fold check, and its exports are the five of the PLONK check", async () => {
    const verify = await load();
    expect(verify.withKeys).toBeUndefined();
    expect(verify.stark).toBeUndefined();
    expect(verify.fold).toBeUndefined();
    // (The linker's two address globals, `__data_end` and `__heap_base`, are exported by every build and are not part of the interface.)
    const exported = WebAssembly.Module.exports(new WebAssembly.Module(readFileSync(PLONK_WASM!))).filter((e) => e.kind === "function" || e.kind === "memory").map((e) => e.name).sort();
    expect(exported).toEqual(["alloc", "answer_ptr", "dealloc", "memory", "verify_block"]);
  });
  it("still passes a PLONK block exactly as before, through the page's own check", async () => {
    const verify = await load();
    const record: BlockFields = { proofHex, headerHex: own.header, txsHex: own.txs };
    const got = await checkBlock(verify, record, { programVK: pins.programVK, rootC: pins.rootC, zisk: "1.4.0", kind: "plonk" });
    expect(parseAnswer(got.line)).toMatchObject({ ok: true, blockHash: own.hash });
  });
  it("cannot run a block of a STARK range, and says why instead of passing it", async () => {
    const verify = await load();
    const record: BlockFields = { proofHex, headerHex: own.header, txsHex: own.txs };
    await expect(checkBlock(verify, record, { ...pins, kind: "stark", keys: [{ programVK: pins.programVK, rootC: pins.rootC, zisk: "1.4.0", kind: "stark", fromBlock: 0, untilBlock: null }] })).rejects.toThrow("no STARK check in it");
  });
});

// A module that holds the PLONK check and neither `verify_keys` nor `verify_fold`: an older file a browser still has cached runs the PLONK check. (Built by hand: the exports of the
// PLONK module with a `verify_block` that answers a fixed text.)
describe("a module without the key-list and fold exports", () => {
  it("runs the PLONK check and offers nothing else", async () => {
    const verify = await loadVerifier(wasmWithFixedAnswer(new TextEncoder().encode("no fixed")));
    expect(verify({ proofHex: "", headerHex: "", txsHex: "" }, { programVK: "00".repeat(32), rootC: "00".repeat(32), zisk: "1.4.0" })).toBe("no fixed");
    expect(verify.withKeys).toBeUndefined();
    expect(verify.stark).toBeUndefined();
    expect(verify.fold).toBeUndefined();
  });
});

/** A WebAssembly module with the exports of the PLONK module (memory, alloc, dealloc, verify_block, answer_ptr), whose check always answers `answer` (under 24 bytes, kept at address 8; `alloc` hands out address 32). */
function wasmWithFixedAnswer(answer: Uint8Array): Uint8Array<ArrayBuffer> {
  const u = (n: number) => [n]; // a LEB128 byte, for values under 128
  const str = (t: string) => [t.length, ...new TextEncoder().encode(t)];
  const section = (id: number, body: number[]) => [id, ...u(body.length), ...body];
  const types = section(1, [4, 0x60, 1, 0x7f, 1, 0x7f, 0x60, 2, 0x7f, 0x7f, 0, 0x60, 5, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 1, 0x7f, 0x60, 0, 1, 0x7f]);
  const funcs = section(3, [4, 0, 1, 2, 3]);
  const memory = section(5, [1, 0, 1]);
  const exports = section(7, [5, ...str("memory"), 2, 0, ...str("alloc"), 0, 0, ...str("dealloc"), 0, 1, ...str("verify_block"), 0, 2, ...str("answer_ptr"), 0, 3]);
  const code = section(10, [4, 4, 0, 0x41, 32, 0x0b, 2, 0, 0x0b, 4, 0, 0x41, answer.length, 0x0b, 4, 0, 0x41, 8, 0x0b]);
  const data = section(11, [1, 0, 0x41, 8, 0x0b, answer.length, ...answer]);
  return new Uint8Array([0, 0x61, 0x73, 0x6d, 1, 0, 0, 0, ...types, ...funcs, ...memory, ...exports, ...code, ...data]);
}

// The kinds, through the built module: the sidecar's own refusals by kind, on the real PLONK proof of block 1 with the same program key and root on both sides of the switch. The module
// answers as the sidecar's `verify` and `verify3` do (the Rust tests in explorer/verify/tests/verify.rs hold the same cases against the sidecar itself).
describe.skipIf(!STARK_WASM)("the built STARK module, by proof kind", () => {
  const load = (): Promise<Verifier> => loadVerifier(readFileSync(STARK_WASM!));
  const own = JSON.parse(fixture("prover/fixtures/block1.json").toString()) as { hash: string; number: number; header: string; txs: string };
  const sessionBlock: BlockFields = { proofHex, headerHex: own.header, txsHex: own.txs };
  const programVK = pins.programVK, rootC = pins.rootC;
  const range = (kind: "plonk" | "stark", fromBlock: number, untilBlock: number | null): KeyRangePin => ({ programVK, rootC, zisk: "1.4.0", kind, fromBlock, untilBlock });
  // The chain switches to the STARK at block 1: the PLONK range ends before it.
  const switchedAt1 = [range("plonk", 0, 1), range("stark", 1, null)];
  const sha = (b: Uint8Array) => createHash("sha256").update(b).digest("hex");
  const wrapped = Uint8Array.from(Buffer.from(proofHex, "hex"));

  it("passes a PLONK block in a PLONK range exactly as before, whether it goes through the PLONK check or the key list", async () => {
    const verify = await load();
    const before = verify(sessionBlock, pins);
    expect(before).toMatch(/^ok /);
    const viaChecker = await checkBlock(verify, sessionBlock, { programVK, rootC, zisk: "1.4.0", kind: "plonk", keys: [range("plonk", 0, null)] });
    expect(viaChecker.line).toBe(before);
    expect(verify.withKeys!([range("plonk", 0, null)], null, `${proofHex},${own.header},${own.txs}`)).toBe(before);
    // Later ranges around it change nothing for a block they do not cover.
    expect(verify.withKeys!([range("plonk", 0, 2), range("stark", 2, null)], null, `${proofHex},${own.header},${own.txs}`)).toBe(before);
  });

  it("refuses a real PLONK proof for a block in a STARK range, with the same program key and root, by the sidecar's own words (the downgrade)", async () => {
    const verify = await load();
    const asked = await checkBlock(verify, sessionBlock, { programVK, rootC, zisk: "1.4.0", kind: "stark", keys: switchedAt1 });
    expect(asked.line).toBe(`no ${PLONK_IN_STARK}`);
    // The module alone says it too, with the STARK range the only one listed.
    expect(verify.withKeys!([range("stark", 1, null)], null, `${proofHex},${own.header},${own.txs}`)).toBe(`no ${PLONK_IN_STARK}`);
    expect(parseAnswer(asked.line)).toEqual({ ok: false, reason: PLONK_IN_STARK });
  });

  it("refuses a STARK's hash for a block in a PLONK range, before it downloads anything", async () => {
    const verify = await load();
    let downloads = 0;
    const record: BlockFields = { proofHex: "", proofSha256: sha(wrapped), headerHex: own.header, txsHex: own.txs };
    const got = await checkBlock(verify, record, { programVK, rootC, zisk: "1.4.0", kind: "plonk", keys: [range("plonk", 0, 100), range("stark", 100, null)] }, { fetchProof: async () => { downloads++; return wrapped; } });
    expect(got.line).toBe(`no ${PLAIN_IN_PLONK}`);
    expect(downloads).toBe(0);
  });

  it("refuses the wrapped proof where a block's STARK is wanted, by name, even when its hash is the one the record names", async () => {
    const verify = await load();
    const record: BlockFields = { proofHex: "", proofSha256: sha(wrapped), headerHex: own.header, txsHex: own.txs };
    const got = await checkBlock(verify, record, { programVK, rootC, zisk: "1.4.0", kind: "stark", keys: switchedAt1 }, { fetchProof: async () => wrapped });
    expect(got.line).toBe("no a wrapped proof is not accepted as a block's STARK");
    // As the hex text of the record, too.
    const text = new TextEncoder().encode(proofHex);
    const asText = await checkBlock(verify, { ...record, proofSha256: sha(text) }, { programVK, rootC, zisk: "1.4.0", kind: "stark", keys: switchedAt1 }, { fetchProof: async () => text });
    expect(asText.line).toBe("no a wrapped proof is not accepted as a block's STARK");
  });

  it("refuses bytes that are not a STARK, though their hash is the record's, and bytes that are not the hash's", async () => {
    const verify = await load();
    const junk = new Uint8Array(5000).fill(7);
    const at = { programVK, rootC, zisk: "1.4.0", kind: "stark" as const, keys: switchedAt1 };
    const record: BlockFields = { proofHex: "", proofSha256: sha(junk), headerHex: own.header, txsHex: own.txs };
    expect((await checkBlock(verify, record, at, { fetchProof: async () => junk })).line).toBe("no the proof does not verify");
    expect((await checkBlock(verify, record, at, { fetchProof: async () => new Uint8Array(5000).fill(8) })).line).toBe("no the proof does not match its hash");
  });

  it("answers the key list's refusals, and keeps answering after one", async () => {
    const verify = await load();
    const line = `${proofHex},${own.header},${own.txs}`;
    expect(verify.withKeys!([range("plonk", 0, 10), range("stark", 5, null)], null, line)).toMatch(/^no .*overlap/);
    expect(verify.withKeys!([range("plonk", 0, null), range("stark", 5, null)], null, line)).toMatch(/^no .*no block range/);
    expect(verify.withKeys!([], null, line)).toBe("no malformed keys");
    expect(verify.withKeys!([range("plonk", 0, null)], null, line)).toMatch(/^ok /);
  });

  it("takes release byte 3 for the plain STARK, with the proof apart from the line, and answers as the key list's one STARK key does", async () => {
    const verify = await load();
    const at = { programVK: pins.programVK, rootC: pins.rootC, zisk: "1.4.0", kind: "stark" as const };
    const line = `${own.header},${own.txs}`;
    const junk = new Uint8Array(4096).fill(7);
    expect(verify.stark!(at, junk, line)).toBe("no the proof does not verify");
    expect(verify.stark!(at, junk, line)).toBe(verify.withKeys!([range("stark", 0, null)], junk, line));
    expect(verify.stark!(at, new Uint8Array(0), line)).toBe("no the proof is not available");
    expect(verify.stark!(at, new TextEncoder().encode(proofHex), line)).toBe("no a wrapped proof is not accepted as a block's STARK");
    // The PLONK check by the same loader is as it was.
    expect(verify(sessionBlock, pins)).toMatch(/^ok /);
    expect(() => verify(sessionBlock, { ...pins, zisk: "1.4.1" })).toThrow("not a release this check knows");
  });

  it("takes the fold through its own export, the leaf pins and the foldRoot apart, and runs the sidecar's fold check on it", async () => {
    const verify = await load();
    const at = { programVK: pins.programVK, rootC: pins.rootC, zisk: "1.4.0", kind: "stark" as const };
    const window = `1,2,${"ab".repeat(64)}`;
    expect(verify.fold!(at, "ab".repeat(32), new Uint8Array(64).fill(1), window)).toBe("no the proof does not verify");
    expect(verify.fold!(at, "ab".repeat(32), new Uint8Array(0), window)).toBe("no the proof is not available");
    expect(verify.fold!(at, "ab".repeat(32), new Uint8Array(64).fill(1), "1,2")).toBe("no malformed input");
    expect(() => verify.fold!(at, "ab", new Uint8Array(1), "00")).toThrow("64 hex digits");
  });
});

// Real Blake3 STARK proofs of this chain's program, through the built STARK module. The folder is the one the sidecar's own real-proof tests read (`SIDECAR_STARK_FIXTURES`, or
// prover/fixtures/stark-blake3, see its README): a manifest.json with the Blake3 `programVK` and `rootC`, cases `{ name, proof, number, blockHash, header, txs }`, and `otherFamily`, a
// Poseidon1 STARK of the block of that number. With the built STARK module given, a missing folder is a failure of the tests below, not a skip.
const STARK_DIR = process.env.SIDECAR_STARK_FIXTURES ?? new URL("../../../prover/fixtures/stark-blake3", import.meta.url).pathname;
describe.skipIf(!STARK_WASM)("the built STARK module on real Blake3 STARK proofs of the chain's program", () => {
  const manifest = () => JSON.parse(readFileSync(`${STARK_DIR}/manifest.json`, "utf8")) as { programVK: string; rootC: string; otherFamily: { poseidon1Stark: string; block: number }; cases: { name: string; proof: string; number: number; blockHash: string; header: string; txs: string }[] };
  const load = (): Promise<Verifier> => loadVerifier(readFileSync(STARK_WASM!));
  const strip = (h: string) => h.replace(/^0x/, "");
  const cases = () => manifest().cases.slice().sort((a, b) => a.number - b.number);
  const bytes = (c: { proof: string }) => Uint8Array.from(readFileSync(`${STARK_DIR}/${c.proof}`));
  const sha = (b: Uint8Array) => createHash("sha256").update(b).digest("hex");
  const rec = (c: { header: string; txs: string }, b: Uint8Array): BlockFields => ({ proofHex: "", proofSha256: sha(b), headerHex: strip(c.header), txsHex: strip(c.txs) });
  const range = (kind: "plonk" | "stark", fromBlock: number, untilBlock: number | null): KeyRangePin => ({ programVK: manifest().programVK, rootC: manifest().rootC, zisk: "1.4.0", kind, fromBlock, untilBlock });
  const at = (keys: KeyRangePin[]) => ({ programVK: manifest().programVK, rootC: manifest().rootC, zisk: "1.4.0", kind: "stark" as const, keys });

  it("has the fixtures: at least a block before another, each with its proof file", () => {
    expect(existsSync(`${STARK_DIR}/manifest.json`), `no STARK fixtures in ${STARK_DIR}`).toBe(true);
    expect(cases().length).toBeGreaterThanOrEqual(2);
    expect(cases()[0]!.number).toBeLessThan(cases().at(-1)!.number);
    for (const c of cases()) expect(bytes(c).length, c.name).toBeGreaterThan(0);
  });

  it("passes each block's STARK in its range, and the answer commits to that block's hash", async () => {
    const verify = await load();
    for (const c of cases()) {
      const b = bytes(c);
      const t0 = performance.now();
      const got = await checkBlock(verify, rec(c, b), at([range("stark", c.number, null)]), { fetchProof: async () => b });
      console.log(`${c.name}: the built STARK module checked its ${b.length}-byte STARK in Node in ${Math.round(performance.now() - t0)} ms`);
      expect(parseAnswer(got.line), c.name).toMatchObject({ ok: true, blockHash: strip(c.blockHash), number: String(c.number) });
    }
  });

  it("refuses the STARK of a block before the STARK range, with the same program key and root on both sides (the downgrade, the other way)", async () => {
    const verify = await load();
    const [before, after] = [cases()[0]!, cases().at(-1)!];
    expect(before.number).toBeLessThan(after.number);
    const keys = [range("plonk", 0, after.number), range("stark", after.number, null)];
    const b = bytes(before);
    // The page itself refuses it by the kind of the key at the block's height; the module refuses it too when the key list is asked directly.
    const viaModule = verify.withKeys!(keys, b, `${strip(before.header)},${strip(before.txs)}`);
    expect(viaModule).toBe(`no ${PLAIN_IN_PLONK}`);
    expect((await checkBlock(verify, rec(before, b), { ...at(keys), kind: "plonk" }, { fetchProof: async () => b })).line).toBe(`no ${PLAIN_IN_PLONK}`);
    const a = bytes(after);
    expect(parseAnswer((await checkBlock(verify, rec(after, a), at(keys), { fetchProof: async () => a })).line)).toMatchObject({ ok: true });
  });

  it("refuses a changed proof (its hash is not the record's, and with the changed bytes' own hash it does not verify), the proof of another block, and other pins", async () => {
    const verify = await load();
    const c = cases()[0]!;
    const good = bytes(c);
    const changed = Uint8Array.from(good);
    changed[Math.floor(changed.length / 2)] = (changed[Math.floor(changed.length / 2)] ?? 0) ^ 1;
    const keys = [range("stark", c.number, null)];
    expect((await checkBlock(verify, rec(c, good), at(keys), { fetchProof: async () => changed })).line).toBe("no the proof does not match its hash");
    expect((await checkBlock(verify, rec(c, changed), at(keys), { fetchProof: async () => changed })).line).toBe("no the proof does not verify");
    const other = cases().at(-1)!;
    if (other.number !== c.number) {
      expect((await checkBlock(verify, { ...rec(other, good) }, at([range("stark", other.number, null)]), { fetchProof: async () => good })).line).toBe("no the header does not hash to the proven block hash");
    }
    const wrong = { ...range("stark", c.number, null), programVK: "0x" + "00".repeat(32) };
    expect((await checkBlock(verify, rec(c, good), at([wrong]), { fetchProof: async () => good })).line).toBe("no the proof was made by another program or ZisK release");
  });

  it("does not take a block's own STARK for a fold, whatever the window says: the check refuses the leaf proof by name", async () => {
    const verify = await load();
    for (const c of cases()) {
      const line = verify.fold!({ programVK: manifest().programVK, rootC: manifest().rootC, zisk: "1.4.0", kind: "stark" }, "ab".repeat(32), bytes(c), `${c.number},2,${strip(c.blockHash)}${strip(c.blockHash)}`);
      expect(line, c.name).toBe("no a block proof is not accepted as a folded proof");
    }
  });

  it("refuses the Poseidon1 STARK of block 1, a STARK of the other hash family", async () => {
    const verify = await load();
    const { poseidon1Stark, block } = manifest().otherFamily;
    const c = cases().find((x) => x.number === block)!;
    expect(c, `the case of block ${block}`).toBeDefined();
    const other = Uint8Array.from(readFileSync(`${STARK_DIR}/${poseidon1Stark}`));
    const got = await checkBlock(verify, rec(c, other), at([range("stark", c.number, null)]), { fetchProof: async () => other });
    expect(got.line).toBe("no the proof does not verify");
  });
});

// ZisK's own test STARKs, the ones sidecar/tests/stark_check.rs reads from zisk-verifier's tests/fixtures (the folder of the pinned ZisK checkout; CI names it in ZISK_VERIFIER_FIXTURES),
// through the built STARK module: they are not blocks of this chain, so what they show is the STARK check itself, run in WebAssembly, and where it stops. The Blake3 leaf of ZisK's fib_mod
// program is a real Blake3 STARK: the full check runs and passes, and the answer is the refusal of its program key (it is not the chain's program). The other families' proofs and the compressed ones are refused.
const ZISK_FIXTURES = process.env.ZISK_VERIFIER_FIXTURES;
describe.skipIf(!STARK_WASM || !ZISK_FIXTURES)("ZisK's own test STARKs, through the built STARK module", () => {
  const load = (): Promise<Verifier> => loadVerifier(readFileSync(STARK_WASM!));
  const upstream = (name: string) => Uint8Array.from(readFileSync(`${ZISK_FIXTURES}/${name}`));
  const at = { programVK: pins.programVK, rootC: pins.rootC, zisk: "1.4.0", kind: "stark" as const };
  // Any well-formed header and transactions: the proof is refused before they are looked at.
  const line = "00,00";
  const OTHER_PROGRAM = "no the proof was made by another program or ZisK release";

  it("runs the whole Blake3 check on the real fib_mod leaf, which ends in the refusal of its program key, by both ways in", async () => {
    const verify = await load();
    const leaf = upstream("blake3_leaf.bin");
    const t0 = performance.now();
    expect(verify.stark!(at, leaf, line)).toBe(OTHER_PROGRAM);
    console.log(`ZisK's Blake3 leaf STARK (${leaf.length} bytes) in the built module under Node: ${Math.round(performance.now() - t0)} ms`);
    // The key-list way in: the same refusal, with the chain's own range.
    const keys: KeyRangePin[] = [{ programVK: pins.programVK, rootC: pins.rootC, zisk: "1.4.0", kind: "stark", fromBlock: 0, untilBlock: null }];
    expect(verify.withKeys!(keys, leaf, line)).toBe(OTHER_PROGRAM);
    // It was the STARK that was run, not a lookup: one flipped byte of the proof, of its public values, and a proof cut short do not verify.
    const flip = (at: number) => { const bytes = Uint8Array.from(leaf); bytes[at] = (bytes[at] ?? 0) ^ 1; return bytes; };
    const mid = flip(Math.floor(leaf.length / 2));
    const publics = flip(16 + 8 * 5);
    for (const bad of [mid, publics, leaf.slice(0, leaf.length - 8)]) expect(verify.stark!(at, bad, line)).toBe("no the proof does not verify");
  });

  it("refuses the other families' proofs and the compressed ones, which are real STARKs under their own keys", async () => {
    const verify = await load();
    for (const name of ["blake3_compressed.bin", "poseidon1_leaf.bin", "poseidon1_compressed.bin", "poseidon2_leaf.bin", "poseidon2_compressed.bin"]) {
      expect(verify.stark!(at, upstream(name), line), name).toBe("no the proof does not verify");
    }
  });
});

describe("fetchVerifier", () => {
  it("says so when the file is not there", async () => {
    const fetcher = (async () => new Response("no", { status: 404 })) as typeof fetch;
    await expect(fetchVerifier("/verify.wasm", fetcher)).rejects.toThrow("could not be downloaded (404)");
  });
  it("refuses a file that is not the module", async () => {
    const fetcher = (async () => new Response(new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]))) as typeof fetch;
    await expect(fetchVerifier("/verify.wasm", fetcher)).rejects.toThrow();
  });
  it.skipIf(!process.env.VERIFY_WASM)("downloads the built file, reports its size and answers as the loader does", async () => {
    const file = readFileSync(process.env.VERIFY_WASM!);
    const fetcher = (async () => new Response(file)) as typeof fetch;
    const { verify, bytes } = await fetchVerifier("/verify.wasm", fetcher);
    expect(bytes).toBe(file.length);
    expect(verify(block, pins)).toBe("no the header does not hash to the proven block hash");
  });
});


// The checkpoint check around the module's fold export, with a stand-in for the module: what is handed to it, and what the page decides before and after.
describe("checkCheckpoint", () => {
  const leaf = { programVK: "0x" + "31".repeat(32), rootC: "0x" + "32".repeat(32), zisk: "1.4.0", kind: "stark" as const };
  const hashes = ["0x" + "aa".repeat(32), "0x" + "bb".repeat(32), "0x" + "cc".repeat(32)];
  const cp: CheckpointFields = { first: 10, last: 12, count: 3, programVK: leaf.programVK, rootC: leaf.rootC, foldRoot: "0x" + "33".repeat(32), proof: "f0".repeat(40), hashes };
  const FOLD = "33".repeat(32);
  const stand = (answer: string) => {
    const calls: { pins: typeof leaf; foldRoot: string; proof: Uint8Array; line: string }[] = [];
    const verify = Object.assign(() => "no", { fold: (pins: typeof leaf, foldRoot: string, proof: Uint8Array, line: string) => { calls.push({ pins, foldRoot, proof, line }); return answer; } }) as unknown as Verifier;
    return { verify, calls };
  };

  it("hands the module the pins, the fold root apart, the proof as bytes and the window as first, count and hashes without 0x, and times only the module's run", async () => {
    const { verify, calls } = stand(`ok ${"31".repeat(32)} ${"32".repeat(32)} ${FOLD} 10 3`);
    const times = [100, 112];
    const order: string[] = [];
    const got = await checkCheckpoint(verify, cp, leaf, "0x" + FOLD, { now: () => times.shift()!, beforeCheck: async () => { order.push("paint"); } });
    expect(got).toEqual({ line: `ok ${"31".repeat(32)} ${"32".repeat(32)} ${FOLD} 10 3`, ms: 12 });
    expect(order).toEqual(["paint"]);
    expect(calls).toHaveLength(1);
    expect(calls[0]!.pins).toEqual(leaf);
    expect(calls[0]!.foldRoot).toBe("0x" + FOLD);
    expect([...calls[0]!.proof]).toEqual(Array(40).fill(0xf0));
    expect(calls[0]!.line).toBe(`10,3,${"aa".repeat(32)}${"bb".repeat(32)}${"cc".repeat(32)}`);
  });

  it("refuses, without running the module, a checkpoint folded under keys that are not the pins' (the explorer's pin decides, not the record)", async () => {
    for (const [field, value] of [["programVK", "0x" + "00".repeat(32)], ["rootC", "0x" + "00".repeat(32)], ["foldRoot", "0x" + "00".repeat(32)]] as const) {
      const { verify, calls } = stand("ok");
      expect((await checkCheckpoint(verify, { ...cp, [field]: value }, leaf, "0x" + FOLD)).line, field).toBe(`no ${FOLD_KEYS_NOT_PINS}`);
      expect(calls).toHaveLength(0);
    }
    // Case and the 0x prefix do not matter.
    const { verify } = stand("ok");
    expect((await checkCheckpoint(verify, { ...cp, foldRoot: "33".repeat(32).toUpperCase() }, leaf, FOLD)).line).toBe("ok");
  });

  it("refuses a checkpoint whose proof or hashes are not what its own count and hex say, before the module runs", async () => {
    const bad: Partial<CheckpointFields>[] = [{ proof: "" }, { proof: "f" }, { proof: "zz" }, { hashes: hashes.slice(1) }, { count: 4 }, { last: 13 }, { hashes: [hashes[0]!, hashes[1]!, "0x12"] }, { proof: "00".repeat((1 << 20) + 1) }];
    for (const over of bad) {
      const { verify, calls } = stand("ok");
      await expect(checkCheckpoint(verify, { ...cp, ...over }, leaf, "0x" + FOLD), JSON.stringify(over).slice(0, 60)).rejects.toThrow(/checkpoint/);
      expect(calls).toHaveLength(0);
    }
  });

  it("needs the module with the fold check: the PLONK module has none", async () => {
    await expect(checkCheckpoint((() => "no") as unknown as Verifier, cp, leaf, "0x" + FOLD)).rejects.toThrow("no fold check");
  });
});

describe("parseFoldAnswer", () => {
  it("reads a pass with its keys and window, and a refusal with its reason", () => {
    expect(parseFoldAnswer("ok vk root fold 10 3")).toEqual({ ok: true, programVK: "vk", rootC: "root", foldRoot: "fold", first: 10, count: 3 });
    expect(parseFoldAnswer("no the proof does not verify")).toEqual({ ok: false, reason: "the proof does not verify" });
  });
  it("refuses an answer that is in neither form, a pass with a window that is not numbers", () => {
    for (const bad of ["", "no", "ok a b c 1", "ok a b c x 3", "ok a b c 1 -3", "maybe"]) expect(() => parseFoldAnswer(bad), bad).toThrow("not in its form");
  });
});
