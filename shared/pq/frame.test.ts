import { readFileSync } from "node:fs";
import { fromRlp, hexToBytes, keccak256, type Address, type Hex } from "viem";
import { describe, expect, it } from "vitest";
import { anchors as explorerAnchors, decodeFrameTx, sigHash as explorerSigHash, staticCheck, txHash as explorerTxHash } from "../../explorer/server/frame-tx.ts";
import DIRECT from "../../accounts/test/vectors/direct-account.json" with { type: "json" };
import { LEVELS, anchors, buildSend, directAddress, directKey, encodeFrameTx, sigHash, txHash, unsignedSend, type FrameTx, type Level } from "./frame.ts";
import { CHAIN_ID } from "./ostia.ts";
import { keyFromSeed } from "./signer.ts";

const read = (path: string) => JSON.parse(readFileSync(new URL(`../../${path}`, import.meta.url), "utf8"));
const HASH_VECTORS: { name: string; rawTransaction: Hex; sigHash: Hex; txHash: Hex }[] = read("guest/frames/vectors/eip8141-transaction-hash-vectors.json");
const FRAMES = read("guest/frames/vectors/frames.json");

/** The fields of a transaction from its bytes, read with viem's RLP reader: what a caller would have been given to make them. */
function fieldsOf(raw: Hex): FrameTx {
  const n = (x: unknown) => (x === "0x" ? 0n : BigInt(x as Hex));
  const [chainId, , nonce, sender, frames, fees, blobs] = fromRlp(`0x${raw.slice(4)}`, "hex") as [Hex, Hex[], Hex, Address, [Hex, Hex, Hex, [Hex, Hex], Hex, Hex][], [Hex, Hex], Hex[]];
  return {
    chainId: n(chainId), nonce: n(nonce), sender, maxFee: n(fees[0]), maxPriorityFee: n(fees[1]), blobs,
    frames: frames.map(([mode, flags, target, [exec, state], value, data]) => ({ mode: Number(n(mode)), flags: Number(n(flags)), target: target === "0x" ? null : (target as Address), execLimit: n(exec), stateLimit: n(state), value: n(value), data })),
  };
}

const LEVEL_NAMES = Object.keys(LEVELS) as Level[];
const A = "0x00000000000000000000000000000000000000aa" as Address, B = "0x00000000000000000000000000000000000000bb" as Address;
const GWEI = 10n ** 9n;
const approve = { to: A, value: 0n, data: "0x095ea7b3" as Hex, gas: 100_000n };
const swap = { to: B, value: 0n, data: "0x38ed1739" as Hex, gas: 300_000n };
const vectorKey = (level: Level) => directKey(hexToBytes(DIRECT.accounts.find((a) => a.level === level)!.seed as Hex), level);
const BASE_FEE = 7n, TIP = 100n * GWEI;
const send = (level: Level, nonce: bigint, calls = [approve, swap]) => buildSend({ level, key: vectorKey(level), nonce, calls, baseFee: BASE_FEE, tip: TIP });

describe("the bytes and the hashes are the frame crate's", () => {
  for (const v of HASH_VECTORS) {
    it(`${v.name}: the transaction vector file gives the same bytes, signature hash and transaction hash`, () => {
      const tx = fieldsOf(v.rawTransaction);
      expect(encodeFrameTx(tx)).toBe(v.rawTransaction);
      expect(sigHash(tx)).toBe(v.sigHash);
      expect(txHash(tx)).toBe(v.txHash);
    });
  }
  for (const v of FRAMES.hash) {
    it(`${v.name}: frames.json gives the same bytes, signature hash and transaction hash`, () => {
      const tx = fieldsOf(v.tx);
      expect(encodeFrameTx(tx)).toBe(v.tx);
      expect(sigHash(tx)).toBe(v.sigHash);
      expect(txHash(tx)).toBe(v.txHash);
    });
  }
});

describe("the gas anchors are the frame crate's", () => {
  for (const v of FRAMES.static.filter((s: { expect: { anchors?: unknown } }) => s.expect.anchors)) {
    it(`${v.name}: intrinsic, floor, standard and maxGas`, () => {
      const a = anchors(fieldsOf(v.tx)), e = v.expect.anchors;
      expect(a).toEqual({ intrinsic: BigInt(e.intrinsic), floor: BigInt(e.floor), standard: BigInt(e.standard), maxGas: BigInt(e.maxGas) });
    });
  }
});

describe("the levels", () => {
  it("each level's verifier gas is the setting the vectors carry for the chain", () => {
    expect(LEVELS.mldsa65.verifierGas).toBe(BigInt(FRAMES.settings.mldsa65Gas));
    expect(LEVELS.mldsa87.verifierGas).toBe(BigInt(FRAMES.settings.mldsa87Gas));
  });
});

describe("the key and the account address of a seed", () => {
  for (const v of DIRECT.accounts) {
    it(`${v.level}: the seed gives the vector's public key, its hash and its address`, () => {
      const key = directKey(hexToBytes(v.seed as Hex), v.level as Level);
      expect(`0x${Buffer.from(key.publicKey).toString("hex")}`).toBe(v.publicKey);
      expect(keccak256(key.publicKey)).toBe(v.keyHash);
      expect(directAddress(v.level as Level, key.publicKey)).toBe(v.address);
    });
  }
  it("the ML-DSA-65 key is the one signer.ts makes from the same seed", () => {
    const seed = hexToBytes(DIRECT.accounts[0]!.seed as Hex);
    expect(directKey(seed, "mldsa65").publicKey).toEqual(keyFromSeed(seed).publicKey);
  });
});

describe("a first send, read back by the explorer's reader", () => {
  for (const level of LEVEL_NAMES) {
    it(`${level}: the frames, the sender, the hash, the static rules and the fee terms`, () => {
      const { raw, hash } = send(level, 0n);
      const tx = decodeFrameTx(hexToBytes(raw));
      const acct = DIRECT.accounts.find((a) => a.level === level)!, lv = DIRECT.levels[level];
      const d = (f: { data: Uint8Array }) => `0x${Buffer.from(f.data).toString("hex")}`;
      expect(tx.chainId).toBe(BigInt(CHAIN_ID));
      expect(tx.nonce).toBe(0n);
      expect(tx.sender).toBe(acct.address.toLowerCase());
      expect(tx.frames.map((f) => [f.mode, f.flags, f.target, f.execLimit, f.stateLimit, f.value])).toEqual([
        [3, 0, lv.verifier, LEVELS[level].verifierGas + 100n, 0n, 0n],
        [0, 0, DIRECT.deployer.address.toLowerCase(), BigInt(DIRECT.deployLimit), 0n, 0n],
        [1, 3, null, 40_000n, 0n, 0n],
        [2, 4, A, 100_000n, 0n, 0n],
        [2, 0, B, 300_000n, 0n, 0n],
      ]);
      expect(d(tx.frames[1]!)).toBe(`${DIRECT.deployer.salt}${acct.initcode.slice(2)}`);
      expect(d(tx.frames[0]!).startsWith(`${acct.keyHash}${"00".repeat(32)}${acct.publicKey.slice(2)}`)).toBe(true);
      expect(d(tx.frames[2]!)).toBe("0x");
      expect([d(tx.frames[3]!), d(tx.frames[4]!)]).toEqual([approve.data, swap.data]);
      expect(staticCheck(tx)).toBeNull();
      expect(explorerTxHash(tx)).toBe(hash);
      const maxGas = explorerAnchors(tx).maxGas;
      expect(tx.maxFee).toBe((2n * BASE_FEE + TIP) * maxGas);
      expect(tx.maxPriorityFeePerGas).toBe(TIP);
    });
  }
});

describe("the later sends", () => {
  it("a plain transfer is one SENDER frame with the value and no data", () => {
    const tx = decodeFrameTx(hexToBytes(send("mldsa65", 1n, [{ to: B, value: 10n ** 18n, data: "0x", gas: 50_000n }]).raw));
    const sender = tx.frames[2]!;
    expect([tx.frames.length, sender.mode, sender.target, sender.value, sender.data.length]).toEqual([3, 2, B, 10n ** 18n, 0]);
  });
  it("a nonce of 1 or more has no deploy frame", () => {
    const tx = decodeFrameTx(hexToBytes(send("mldsa65", 1n).raw));
    expect(tx.frames.map((f) => f.mode)).toEqual([3, 1, 2, 2]);
    expect(tx.nonce).toBe(1n);
  });
  it("one call is one SENDER frame with no flags; three calls carry the atomic flag on all but the last", () => {
    expect(decodeFrameTx(hexToBytes(send("mldsa87", 5n, [swap]).raw)).frames.map((f) => [f.mode, f.flags])).toEqual([[3, 0], [1, 3], [2, 0]]);
    expect(decodeFrameTx(hexToBytes(send("mldsa87", 5n, [approve, swap, approve]).raw)).frames.map((f) => [f.mode, f.flags])).toEqual([[3, 0], [1, 3], [2, 4], [2, 4], [2, 0]]);
  });
});

describe("the signature", () => {
  for (const level of LEVEL_NAMES) {
    it(`${level}: it verifies over the signature hash with the library's own check; two builds differ in the signature only`, () => {
      const key = vectorKey(level), alg = LEVELS[level].alg;
      const sigOf = (raw: Hex) => {
        const tx = decodeFrameTx(hexToBytes(raw));
        return { sig: tx.frames[0]!.data.subarray(64 + key.publicKey.length), hash: explorerSigHash(tx) };
      };
      const one = sigOf(send(level, 0n).raw), two = sigOf(send(level, 0n).raw);
      expect(one.hash).toBe(two.hash);
      expect(one.sig).not.toEqual(two.sig);
      expect(alg.verify(one.sig, hexToBytes(one.hash), key.publicKey)).toBe(true);
    });
  }
  it("the unsigned send is the signed one but for the signature bytes, at both levels", () => {
    for (const level of LEVEL_NAMES) {
      const key = vectorKey(level), n = 2 * LEVELS[level].alg.lengths.signature!;
      const unsigned = unsignedSend({ level, publicKey: key.publicKey, nonce: 0n, calls: [approve, swap], baseFee: BASE_FEE, tip: TIP });
      const signed = fieldsOf(send(level, 0n).raw);
      const cut = (t: FrameTx) => ({ ...t, sender: t.sender.toLowerCase(), frames: t.frames.map((f, i) => ({ ...f, target: f.target?.toLowerCase() ?? null, data: i === 0 ? f.data.slice(0, -n) : f.data })) });
      expect(cut(signed)).toEqual(cut(unsigned));
      expect(unsigned.frames[0]!.data.slice(-n)).toBe("0".repeat(n));
      expect(signed.frames[0]!.data.slice(-n)).not.toBe("0".repeat(n));
    }
  });
});
