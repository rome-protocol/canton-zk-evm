// The direct-signing frame builder: a type 0x06 (EIP-8141) transaction from a post-quantum key, as the node's frame crate (guest/frames/src/tx.rs) reads it.
// The bytes, the signature hash and the transaction hash are a port of load/mixed/scripts/frame-tx.mjs; the account's deploy constants are accounts/direct/template.json.
// It reads nothing and sends nothing: the caller gives the nonce and the fees, and sends the bytes.
import { ml_dsa65, ml_dsa87 } from "@noble/post-quantum/ml-dsa.js";
import { bytesToHex, concat, getCreate2Address, hexToBytes, keccak256, toHex, toRlp, type Address, type Hex } from "viem";
import DIRECT from "../../accounts/direct/template.json" with { type: "json" };
import { CHAIN_ID } from "./ostia.ts";
import type { PqKey } from "./signer.ts";

export interface Frame { mode: number; flags: number; target: Address | null; execLimit: bigint; stateLimit: bigint; value: bigint; data: Hex }
export interface FrameTx { chainId: bigint; nonce: bigint; sender: Address; frames: Frame[]; maxFee: bigint; maxPriorityFee: bigint; blobs: Hex[] }
export interface Call { to: Address; value: bigint; data: Hex; gas: bigint }

const PROOF = 3, DEFAULT = 0, VERIFY = 1, SENDER = 2;
const VERIFY_LIMIT = 40_000n, VERIFY_FLAGS = 0x3, ATOMIC = 0x4;

/** The levels. The verifier gas is the chain's setting (frames.json `settings`, `ostiaFrames` in the chain config); the verifier address and the init code come from the account's template file. */
export const LEVELS = {
  mldsa65: { alg: ml_dsa65, verifierGas: 37_800n },
  mldsa87: { alg: ml_dsa87, verifierGas: 57_300n },
};
export type Level = keyof typeof LEVELS;

const num = (v: bigint | number): Hex => (BigInt(v) === 0n ? "0x" : toHex(v));
const len = (h: Hex): number => (h.length - 2) / 2;
const split = (data: Hex): [Hex, Hex] => [`0x${data.slice(2, 130)}`, `0x${data.slice(130)}`];

const frameItem = (f: Frame, elide: boolean) => [
  num(f.mode), num(f.flags), f.target ?? "0x", [num(f.execLimit), num(f.stateLimit)], num(f.value),
  elide && f.mode === PROOF ? [split(f.data)[0], num(len(split(f.data)[1]))] : f.data,
];
const body = (tx: FrameTx, elide: boolean) => toRlp([num(tx.chainId), [], num(tx.nonce), tx.sender, tx.frames.map((f) => frameItem(f, elide)), [num(tx.maxFee), num(tx.maxPriorityFee)], tx.blobs]);

/** `0x06 || rlp(tx)`. */
export const encodeFrameTx = (tx: FrameTx): Hex => concat(["0x06", body(tx, false)]);

/** `keccak(0x06 || rlp(tx'))`, `tx'` with each proof frame's data replaced by [its first 64 bytes, the length of the rest]. */
export const sigHash = (tx: FrameTx): Hex => keccak256(concat(["0x06", body(tx, true)]));

/** `keccak(0x06 || rlp([sig_hash, witness_hash]))`: what JSON-RPC calls the transaction's hash. The witness hash covers each proof's bytes after its first 64. */
export function txHash(tx: FrameTx): Hex {
  const digests = tx.frames.filter((f) => f.mode === PROOF).map((f) => keccak256(split(f.data)[1]));
  return keccak256(concat(["0x06", toRlp([sigHash(tx), keccak256(concat(digests))])]));
}

/** The gas anchors of a transaction (the frame crate's `anchors`); `maxGas` is what its fee budget is made from. */
export function anchors(tx: FrameTx): { intrinsic: bigint; floor: bigint; standard: bigint; maxGas: bigint } {
  let calldataUnits = 0n, bytes = 0n, values = 0n, exec = 0n;
  const count = (h: Hex) => { for (const b of hexToBytes(h)) calldataUnits += b === 0 ? 1n : 4n; };
  for (const f of tx.frames) {
    const [claim, proof] = f.mode === PROOF ? split(f.data) : [f.data, "0x" as Hex];
    count(claim);
    calldataUnits += 4n * BigInt(len(proof));
    bytes += BigInt(len(f.data));
    if (f.target !== null && f.value !== 0n && f.target.toLowerCase() !== tx.sender.toLowerCase()) values += 6_000n;
    exec += f.execLimit;
  }
  const base = 12_000n + 475n * BigInt(tx.frames.length) + values;
  const intrinsic = base + 4n * calldataUnits, floor = base + 40n * bytes, standard = intrinsic + exec;
  return { intrinsic, floor, standard, maxGas: standard > floor ? standard : floor };
}

/** The key of a level from a 32-byte seed (FIPS 204 key generation). */
export const directKey = (seed: Uint8Array, level: Level): PqKey => {
  const { publicKey, secretKey } = LEVELS[level].alg.keygen(seed);
  return { publicKey, signingKey: secretKey };
};

/** The account of a key: CREATE2 of the standard deployer, salt 0, the level's init code and the key's hash. */
export const directAddress = (level: Level, publicKey: Uint8Array): Address =>
  getCreate2Address({ from: DIRECT.deployer.address as Address, salt: DIRECT.deployer.salt as Hex, bytecode: concat([DIRECT.levels[level].initcode as Hex, keccak256(publicKey)]) });

type SendInput = { level: Level; nonce: bigint; calls: Call[]; baseFee: bigint; tip: bigint };

/**
 * One send from the account of a key, as a type 0x06 transaction with a zero signature and its final `maxFee`: the proof frame, the deploy frame while the nonce is 0, the VERIFY frame and one SENDER frame
 * for each call (all but the last carry the atomic flag, so the calls are one batch). `maxFee` is (2 x baseFee + tip) x the transaction's gas; `tip` is the priority fee. A caller that shows the send before it signs reads it here.
 */
export function unsignedSend(a: SendInput & { publicKey: Uint8Array }): FrameTx {
  const { alg, verifierGas } = LEVELS[a.level], lv = DIRECT.levels[a.level];
  const keyHash = keccak256(a.publicKey), key = bytesToHex(a.publicKey);
  const frame = (mode: number, flags: number, target: Address | null, execLimit: bigint, data: Hex, value = 0n): Frame => ({ mode, flags, target, execLimit, stateLimit: 0n, value, data });
  const proof = frame(PROOF, 0, lv.verifier as Address, verifierGas + 100n, concat([keyHash, `0x${"00".repeat(32)}`, key, `0x${"00".repeat(alg.lengths.signature!)}`]));
  const rest: Frame[] = [
    ...(a.nonce === 0n ? [frame(DEFAULT, 0, DIRECT.deployer.address as Address, BigInt(DIRECT.deployLimit), concat([DIRECT.deployer.salt as Hex, lv.initcode as Hex, keyHash]))] : []),
    frame(VERIFY, VERIFY_FLAGS, null, VERIFY_LIMIT, "0x"),
    ...a.calls.map((c, i) => frame(SENDER, i < a.calls.length - 1 ? ATOMIC : 0, c.to, c.gas, c.data, c.value)),
  ];
  const tx = (maxFee: bigint): FrameTx => ({ chainId: BigInt(CHAIN_ID), nonce: a.nonce, sender: directAddress(a.level, a.publicKey), frames: [proof, ...rest], maxFee, maxPriorityFee: a.tip, blobs: [] });
  return tx((2n * a.baseFee + a.tip) * anchors(tx(0n)).maxGas);
}

/** One signed send from the account of `key`: `unsignedSend` with the ML-DSA signature over its signature hash put into the proof frame. */
export function buildSend(a: SendInput & { key: PqKey }): { raw: Hex; hash: Hex } {
  const tx = unsignedSend({ ...a, publicKey: a.key.publicKey }), [proof, ...rest] = tx.frames, alg = LEVELS[a.level].alg;
  const signature = bytesToHex(alg.sign(hexToBytes(sigHash(tx)), a.key.signingKey));
  const signed = { ...tx, frames: [{ ...proof!, data: concat([proof!.data.slice(0, -2 * alg.lengths.signature!) as Hex, signature]) }, ...rest] };
  return { raw: encodeFrameTx(signed), hash: txHash(signed) };
}
