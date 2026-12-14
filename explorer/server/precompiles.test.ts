import { createHash, getHashes } from "node:crypto";
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { recoverAddress } from "viem";
import { PRECOMPILE_DOCS, precompilesFor } from "./precompiles.ts";
import { mlDsaAt, slhDsaAt } from "./quantum.ts";
import { SLH, T, V1 } from "../test/ml-dsa.ts";

interface Vector { address: string; name: string; input: string; output: string; gas?: number }
const FILE = JSON.parse(readFileSync(new URL("../test/fixtures/precompile-vectors.json", import.meta.url), "utf8")) as { vectors: Vector[] };
const vectors = FILE.vectors;
// The prices are read at T, when ML-DSA-87 exists; BEFORE is the ML-DSA set served before it. The known-answer vectors cover the set served at T, both families' rows past their times.
const BEFORE = mlDsaAt(V1, T - 1), AFTER = [...mlDsaAt(V1, T), ...slhDsaAt(SLH, T)];
const bytes = (h: string) => Buffer.from(h.slice(2), "hex");
const word = (n: bigint) => "0x" + n.toString(16).padStart(64, "0");
const of = (a: number) => vectors.filter((v) => BigInt(v.address) === BigInt(a));

describe("the precompiles the node serves", () => {
  const all = precompilesFor(AFTER);
  const at = (a: number) => all.find((p) => BigInt(p.address) === BigInt(a))!;

  it("are reth's Osaka set, ML-DSA at 0x12, 0x13 and 0x14 and SLH-DSA at 0x15, 0x16 and 0x17, in address order, as 0x and 40 lower-case hex digits", () => {
    const want = [...Array.from({ length: 0x17 }, (_, i) => i + 1), 0x100];
    expect(all.map((p) => BigInt(p.address))).toEqual(want.map(BigInt));
    for (const p of all) expect(p.address).toMatch(/^0x[0-9a-f]{40}$/);
  });

  it("have no ML-DSA or SLH-DSA row on a chain with no settings for them, no 0x14 before its time and no 0x15 to 0x17 before theirs", () => {
    expect(precompilesFor([]).map((p) => BigInt(p.address))).toEqual([...Array.from({ length: 0x11 }, (_, i) => i + 1), 0x100].map(BigInt));
    expect(precompilesFor(BEFORE).map((p) => BigInt(p.address))).toEqual([...Array.from({ length: 0x13 }, (_, i) => i + 1), 0x100].map(BigInt));
    expect(precompilesFor(slhDsaAt(SLH, SLH.time - 1)).map((p) => BigInt(p.address))).toEqual([...Array.from({ length: 0x11 }, (_, i) => i + 1), 0x100].map(BigInt));
  });

  it("say what is quantum-safe: the hashes, ML-DSA and SLH-DSA yes; the curves, the pairings and P-256 no; the two that do no cryptography of their own, not applicable", () => {
    expect([0x02, 0x03, 0x09, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17].map((a) => at(a).quantumSafe)).toEqual(Array(9).fill(true));
    expect([0x01, 0x06, 0x07, 0x08, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10, 0x11, 0x100].map((a) => at(a).quantumSafe)).toEqual(Array(13).fill(false));
    expect([0x04, 0x05].map((a) => at(a).quantumSafe)).toEqual([null, null]);
    for (const p of all) expect(p.why.length).toBeGreaterThan(10);
  });

  it("have BN254 to be disabled in a future upgrade, and every other one live", () => {
    expect(all.filter((p) => p.status === "to be disabled").map((p) => p.address.slice(-2))).toEqual(["06", "07", "08"]);
    for (const a of [0x06, 0x07, 0x08]) expect(at(a).statusNote).toBe("The node still answers it, and a future upgrade will disable it.");
    for (const p of all.filter((x) => x.status === "live")) expect(p.statusNote === null || p.statusNote.startsWith("Live since")).toBe(true);
  });

  it("take the ML-DSA gas and the times from the chain's settings in force at the head, the gas by 32-byte words of the message", () => {
    expect(at(0x12).gas).toBe("24,057 + 6 per 32-byte word of the message");
    expect(at(0x13).gas).toBe("37,380 + 6 per 32-byte word of the message");
    expect(at(0x14).gas).toBe("56,743 + 6 per 32-byte word of the message");
    expect(at(0x13).statusNote).toBe("Live since 2026-12-07T13:42:00Z. This price since 2026-12-12T09:00:00Z.");
    expect(at(0x14).statusNote).toBe("Live since 2026-12-12T09:00:00Z. This price since 2026-12-12T09:00:00Z.");
    expect(at(0x13).name).toBe("ML-DSA-65");
    expect(at(0x14).name).toBe("ML-DSA-87");
  });

  it("take the SLH-DSA gas and the one start time from the chain's settings: the base of each set, the same price for a word, and no later price", () => {
    expect([0x15, 0x16, 0x17].map((a) => at(a).gas)).toEqual(["1,000 + 6 per 32-byte word of the message", "2,000 + 6 per 32-byte word of the message", "3,000 + 6 per 32-byte word of the message"]);
    for (const a of [0x15, 0x16, 0x17]) expect(at(a).statusNote).toBe("Live since 1970-01-01T00:01:40Z. This price since 1970-01-01T00:01:40Z.");
    expect([0x15, 0x16, 0x17].map((a) => at(a).name)).toEqual(["SLH-DSA-SHA2-128s", "SLH-DSA-SHA2-192s", "SLH-DSA-SHA2-256s"]);
  });

  it("name the standard and the family of their own scheme: FIPS 204 and ML-DSA for 0x12 to 0x14, FIPS 205 and SLH-DSA for 0x15 to 0x17, and never the other's", () => {
    for (const a of [0x12, 0x13, 0x14]) {
      expect(at(a).what, at(a).name).toContain("(FIPS 204)");
      expect(at(a).why).toBe("ML-DSA is a post-quantum signature scheme, built to resist a large quantum computer.");
      expect(at(a).what + at(a).why).not.toMatch(/SLH|FIPS 205/);
    }
    for (const a of [0x15, 0x16, 0x17]) {
      expect(at(a).what, at(a).name).toContain(`Checks an ${at(a).name} signature (FIPS 205) over a message`);
      expect(at(a).why).toBe("SLH-DSA is a post-quantum signature scheme, built to resist a large quantum computer.");
      expect(at(a).what + at(a).why).not.toMatch(/ML-DSA|FIPS 204/);
    }
  });

  it("before T keep the 12-07 prices and name the scheduled ones, as the chain's own settings say", () => {
    const before = precompilesFor(BEFORE), got = (a: number) => before.find((p) => BigInt(p.address) === BigInt(a))!;
    expect(got(0x12).gas).toBe("39,168 + 42 per 32-byte word of the message");
    expect(got(0x13).gas).toBe("65,720 + 42 per 32-byte word of the message");
    expect(got(0x13).statusNote).toBe("Live since 2026-12-07T13:42:00Z. This price since 2026-12-07T13:42:00Z. From 2026-12-12T09:00:00Z: 37,380 + 6 per 32-byte word of the message.");
  });

  it("point to the docs page", () => {
    expect(PRECOMPILE_DOCS).toBe("https://docs.rome.builders/canton-zk-evm/quantum-safety");
  });
});

describe("the known-answer vectors (test/fixtures/precompile-vectors.json)", () => {
  it("hold at least one for every precompile the node serves, and none for another address", () => {
    const served = new Set(precompilesFor(AFTER).map((p) => BigInt(p.address)));
    for (const a of served) expect(vectors.some((v) => BigInt(v.address) === a), `a vector for ${a.toString(16)}`).toBe(true);
    for (const v of vectors) expect(served.has(BigInt(v.address)), v.name).toBe(true);
  });

  it("are well formed: 0x hex inputs and outputs of whole bytes", () => {
    for (const v of vectors) {
      expect(v.input, v.name).toMatch(/^0x([0-9a-f]{2})*$/);
      expect(v.output, v.name).toMatch(/^0x([0-9a-f]{2})*$/);
    }
  });

  it("have the answers of the standard functions, recomputed here: SHA-256, identity, modexp, the BN254 doubling, BLAKE2b, the KZG versioned hash and ECDSA recovery", async () => {
    expect(of(2)[0]!.output).toBe("0x" + createHash("sha256").update(bytes(of(2)[0]!.input)).digest("hex"));
    expect(of(4)[0]!.output).toBe(of(4)[0]!.input);
    // modexp: 3^5 mod 7
    expect(of(5)[0]!.output).toBe("0x" + (3n ** 5n % 7n).toString(16).padStart(2, "0"));
    // BN254: (1,2) added to itself, and multiplied by 2, is the doubled point on y^2 = x^3 + 3 (mod p)
    const p = 21888242871839275222246405745257275088696311157297823662689037894645226208583n;
    const inv = (a: bigint): bigint => { let [r, m, x0, x1] = [a % p, p, 0n, 1n]; while (r > 1n) { const q = r / m; [r, m] = [m, r % m]; [x0, x1] = [x1 - q * x0, x0]; } return ((x1 % p) + p) % p; };
    const l = (3n * 1n * 1n * inv(4n)) % p, x3 = (((l * l - 2n) % p) + p) % p, y3 = (((l * (1n - x3) - 2n) % p) + p) % p;
    expect(of(6)[0]!.output).toBe(word(x3) + word(y3).slice(2));
    expect(of(7)[0]!.output).toBe(of(6)[0]!.output);
    // BLAKE2 F with 12 rounds, the initial state of a 64-byte digest and the message "abc" is BLAKE2b("abc")
    if (getHashes().includes("blake2b512")) expect(of(9)[0]!.output).toBe("0x" + createHash("blake2b512").update("abc").digest("hex"));
    // KZG: the versioned hash is 0x01 and the SHA-256 of the commitment without its first byte
    const k = of(0x0a)[0]!, commitment = k.input.slice(2 + 64 * 3, 2 + 64 * 3 + 96);
    expect(k.input.slice(2, 66)).toBe("01" + createHash("sha256").update(Buffer.from(commitment, "hex")).digest("hex").slice(2));
    // ecrecover: the classic vector recovers 0x7156…8c8a
    const e = of(1)[0]!, h = "0x" + e.input.slice(2, 66), v = parseInt(e.input.slice(66, 130), 16);
    const rec = await recoverAddress({ hash: h as `0x${string}`, signature: { r: ("0x" + e.input.slice(130, 194)) as `0x${string}`, s: ("0x" + e.input.slice(194, 258)) as `0x${string}`, yParity: v - 27 } });
    expect(e.output).toBe("0x000000000000000000000000" + rec.slice(2).toLowerCase());
  });

  it("have, for each of 0x15 to 0x17, a valid and an invalid vector of a 32-byte message, answering 1 and 0, at the gas of the release's prices in the head of guest/frames/vectors/claims-slh128s.json (settings.ostiaSlhDsa), for the fixed part of the set: a key and a signature of 7,888, 16,272 and 29,856 bytes", () => {
    const { base128s, base192s, base256s, perWord } = (JSON.parse(readFileSync(new URL("../../guest/frames/vectors/claims-slh128s.json", import.meta.url), "utf8")) as { settings: { ostiaSlhDsa: Record<"base128s" | "base192s" | "base256s" | "perWord", number> } }).settings.ostiaSlhDsa;
    for (const [addr, fixed, base] of [[0x15, 7888, base128s], [0x16, 16272, base192s], [0x17, 29856, base256s]] as const) {
      for (const v of of(addr)) {
        const message = bytes(v.input).length - fixed;
        expect(message, v.name).toBe(32);
        expect(v.gas, v.name).toBe(base + perWord * Math.ceil(message / 32));
      }
      expect(of(addr).map((v) => v.output)).toEqual([word(1n), word(0n)]);
    }
  });

  it("take the valid vector of each of 0x15 to 0x17 from guest/slhdsa/vectors/slhdsa.json, and the invalid one is it with one bit of the signature flipped", () => {
    const own = (JSON.parse(readFileSync(new URL("../../guest/slhdsa/vectors/slhdsa.json", import.meta.url), "utf8")) as { vectors: { addr: string; input: string; output: string }[] }).vectors;
    for (const [addr, key, signature] of [[0x15, 32, 7856], [0x16, 48, 16224], [0x17, 64, 29792]] as const) {
      const [valid, invalid] = of(addr).map((v) => bytes(v.input));
      expect(own.some((v) => BigInt(v.addr) === BigInt(addr) && v.output.endsWith("01") && v.input === valid!.toString("hex")), `0x${addr.toString(16)}`).toBe(true);
      const differ = [...valid!].flatMap((b, i) => (b === invalid![i] ? [] : [[i, b ^ invalid![i]!]]));
      expect(differ.length, `0x${addr.toString(16)}`).toBe(1);
      expect(differ[0]![0]).toBeGreaterThanOrEqual(key);
      expect(differ[0]![0]).toBeLessThan(key + signature);
      expect(differ[0]![1]).toSatisfy((x: number) => (x & (x - 1)) === 0);
    }
  });

  it("have the ML-DSA gas of the formula: the base, and the per-word price for each 32-byte word of the message after the key and the signature (0x12 and 0x13 as measured on 12-07, 0x14 at the release price)", () => {
    for (const [addr, key, sig, base, perWord] of [[0x12, 1312, 2420, 39168, 42], [0x13, 1952, 3309, 65720, 42], [0x14, 2592, 4627, 56743, 6]] as const) {
      for (const v of of(addr)) {
        const message = bytes(v.input).length - key - sig;
        expect(v.gas, v.name).toBe(base + perWord * Math.ceil(message / 32));
      }
      expect(of(addr).map((v) => v.output)).toEqual([word(1n), word(0n)]);
    }
  });

  it("answer nothing for a failed check where the precompile does that (P-256), and 0 or 1 for ML-DSA", () => {
    expect(of(0x100).map((v) => v.output)).toEqual([word(1n), "0x"]);
  });
});

// The live replay: `PRECOMPILE_RPC=https://ostia.testnet.romeprotocol.xyz/rpc npx vitest run server/precompiles.test.ts` calls every vector with eth_call and compares the answer. It is read-only and about
// a score of calls, so it is not part of the default run.
describe.skipIf(!process.env.PRECOMPILE_RPC)("the vectors on the live chain", () => {
  it("every vector gives its recorded answer", async () => {
    for (const v of vectors) {
      const res = await fetch(process.env.PRECOMPILE_RPC!, {
        method: "POST", headers: { "content-type": "application/json", "user-agent": "Rome Protocol" },
        body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "eth_call", params: [{ to: "0x" + v.address.slice(2).padStart(40, "0"), data: v.input }, "latest"] }),
      });
      const j = (await res.json()) as { result?: string; error?: { message: string } };
      expect(j.error, v.name).toBeUndefined();
      expect(j.result, v.name).toBe(v.output);
    }
  }, 120_000);
});
