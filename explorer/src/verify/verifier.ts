// Loads the WebAssembly build of the sidecar's block check (explorer/verify/) and runs it. The page
// calls this only when the visitor presses Verify. The answer is the sidecar's own line: `ok ...`
// or `no <reason>`.
//
// A block's record holds the wrapped PLONK proof, or, for a block proven with the plain STARK, the proof's SHA-256 and no proof bytes. The PLONK check is as it always was.
// A STARK block's proof is downloaded by its hash (`/api/proof/<sha256>`), its SHA-256 is worked out here and compared with the record's, and the module checks it with the
// sidecar's own `verify3` under the keys of the block's range and its neighbours, which is also how a proof of the other kind is refused for a block (see `checkBlock`).

import type { KeyRangePin } from "../pins.ts";

/** A block record's fields, as lowercase hex without 0x, exactly as /api/block gives them. `proofHex` is empty for a STARK block, whose record holds `proofSha256`. */
export interface BlockFields { proofHex: string; headerHex: string; txsHex: string; proofSha256?: string | null }
/** The two pins, as /api/status gives them: 0x and 64 hex digits each. `zisk` is the ZisK release the proofs are made with, 1.3.1, 1.3.2 or 1.4.0; the proof is checked under that release's key. Without it the check refuses: no release is assumed. */
export interface Pins { programVK: string; rootC: string; zisk?: string; kind?: "plonk" | "stark" }
/**
 * Runs the PLONK check and returns the sidecar's answer line. `withKeys`, `stark` and `fold` are the STARK check and the check by key ranges (the sidecar's refusals by kind): they come
 * only with the STARK module (`zk_explorer_verify_stark.wasm`), which holds ZisK's STARK verifier and is most of that file's size. The PLONK module, the one a PLONK block downloads,
 * is the PLONK check alone and has none of the three.
 */
export type Verifier = ((block: BlockFields, pins: Pins) => string) & {
  /** `proof` is a STARK's bytes, or null for a PLONK block, whose proof is in `line` (`proofHex,headerHex,txsHex`); with a proof `line` is `headerHex,txsHex`. Only the STARK module has it; a stand-in for the PLONK check may not. */
  withKeys?(keys: KeyRangePin[], proof: Uint8Array | null, line: string): string;
  /** A block's STARK checked under one key valid for every block: `pins` has `kind: "stark"` (release byte 3 of the module's `verify_block`), the proof is passed apart from the line, and `line` is `headerHex,txsHex`. */
  stark?(pins: Pins, proof: Uint8Array, line: string): string;
  /** A fold of a window of blocks, under the leaf pins (`kind: "stark"`) and the fold circuit's root (64 hex digits) apart: the module's `verify_fold`, the sidecar's `verifyFold`. `line` is `first,count,hashes`: the window's first block, its block count and the `count` block hashes as 64 lowercase hex digits each, in order. */
  fold?(pins: Pins, foldRoot: string, proof: Uint8Array, line: string): string;
};

export type Answer =
  | { ok: true; programVK: string; rootC: string; blockHash: string; parentHash: string; number: string; stateRoot: string; timestamp: string; gasLimit: string; gasUsed: string; txCount: string }
  | { ok: false; reason: string };

interface Exports {
  memory: WebAssembly.Memory;
  alloc(len: number): number;
  dealloc(ptr: number, len: number): void;
  verify_block(pins: number, line: number, len: number, proof: number, proofLen: number): number;
  /** The STARK module only. */
  verify_fold?(pins: number, foldRoot: number, proof: number, proofLen: number, line: number, lineLen: number): number;
  /** The STARK module only. */
  verify_keys?(keys: number, keysLen: number, proof: number, proofLen: number, line: number, lineLen: number): number;
  answer_ptr(): number;
}

/** The byte the module takes for each ZisK release. */
const RELEASE_CODES: Record<string, number> = { "1.3.1": 0, "1.3.2": 1, "1.4.0": 2 };

/** The 65 bytes the module takes: the program key, then the ZisK release root, then the release byte (0 to 2 the PLONK releases, 3 the plain STARK on 1.4.0, which `kind: "stark"` asks for). */
export function pinBytes(pins: Pins): Uint8Array {
  if (pins.kind === "stark") {
    if (pins.zisk !== "1.4.0") throw new Error(`ZisK ${pins.zisk ?? "(none)"} has no STARK check (only 1.4.0 does).`);
    return pinBytesWithCode(pins, 3);
  }
  if (pins.zisk === undefined) throw new Error("These pins name no ZisK release, and the check does not guess one (1.3.1, 1.3.2 or 1.4.0).");
  const code = RELEASE_CODES[pins.zisk];
  if (code === undefined) throw new Error(`ZisK ${pins.zisk} is not a release this check knows (1.3.1, 1.3.2 or 1.4.0).`);
  return pinBytesWithCode(pins, code);
}

function pinBytesWithCode(pins: Pins, code: number): Uint8Array {
  const bytes = new Uint8Array(65);
  bytes[64] = code;
  [pins.programVK, pins.rootC].forEach((pin, i) => {
    const m = /^(?:0x)?([0-9a-f]{64})$/i.exec(pin);
    if (!m) throw new Error("A pin must be 64 hex digits, with or without 0x.");
    for (let b = 0; b < 32; b++) bytes[i * 32 + b] = parseInt(m[1]!.slice(2 * b, 2 * b + 2), 16);
  });
  return bytes;
}

/** The bytes of one key in the list the module takes (`KEY_BYTES` in explorer/verify/src/lib.rs): the program key, the release root, the kind (0 to 2 PLONK on ZisK 1.3.1, 1.3.2, 1.4.0; 3 the plain STARK on 1.4.0), the first block and the block it ends before, 8 bytes little-endian each. */
export const KEY_BYTES = 81;

/** The key list for the module. A key with no release, or a STARK on another release than 1.4.0, is refused: the check does not guess. */
export function keyBytes(keys: KeyRangePin[]): Uint8Array {
  const out = new Uint8Array(keys.length * KEY_BYTES);
  const view = new DataView(out.buffer);
  keys.forEach((k, i) => {
    if (k.zisk === undefined) throw new Error("These pins name no ZisK release for the block, and the check does not guess one (1.3.1, 1.3.2 or 1.4.0).");
    const code = k.kind === "stark" ? (k.zisk === "1.4.0" ? 3 : undefined) : RELEASE_CODES[k.zisk];
    if (code === undefined) throw new Error(k.kind === "stark" ? `ZisK ${k.zisk} has no STARK check (only 1.4.0 does).` : `ZisK ${k.zisk} is not a release this check knows (1.3.1, 1.3.2 or 1.4.0).`);
    const at = i * KEY_BYTES;
    [k.programVK, k.rootC].forEach((pin, j) => {
      const m = /^(?:0x)?([0-9a-f]{64})$/i.exec(pin);
      if (!m) throw new Error("A pin must be 64 hex digits, with or without 0x.");
      for (let b = 0; b < 32; b++) out[at + j * 32 + b] = parseInt(m[1]!.slice(2 * b, 2 * b + 2), 16);
    });
    out[at + 64] = code;
    view.setBigUint64(at + 65, BigInt(k.fromBlock), true);
    view.setBigUint64(at + 73, k.untilBlock === null ? 0xffff_ffff_ffff_ffffn : BigInt(k.untilBlock), true);
  });
  return out;
}

/** Loads either build of the module from its bytes, or from a fetch of the .wasm file. The PLONK check is in both, and is all the PLONK module has: a module without `verify_keys` and `verify_fold` (the PLONK module, or an older file a browser still holds) still runs it. */
export async function loadVerifier(source: BufferSource | Response | Promise<Response>): Promise<Verifier> {
  const wasm = source instanceof Response || source instanceof Promise
    ? await WebAssembly.instantiateStreaming(source, {})
    : await WebAssembly.instantiate(source, {});
  const x = wasm.instance.exports as unknown as Exports;
  if (!(x.memory instanceof WebAssembly.Memory) || typeof x.verify_block !== "function" || typeof x.alloc !== "function" || typeof x.dealloc !== "function" || typeof x.answer_ptr !== "function") throw new Error("This is not the verify module.");
  const verifyKeys = typeof x.verify_keys === "function" ? x.verify_keys.bind(x) : undefined;
  const verifyFold = typeof x.verify_fold === "function" ? x.verify_fold.bind(x) : undefined;
  // Release byte 3 of `verify_block` (the plain STARK) is answered by the STARK module; the PLONK module refuses it by name.
  const hasStark = verifyKeys !== undefined && verifyFold !== undefined;

  const withKeys = (keys: KeyRangePin[], proof: Uint8Array | null, text: string): string => {
    const [k, p, l] = [keyBytes(keys), proof ?? new Uint8Array(0), new TextEncoder().encode(text)];
    // An empty input still gets a pointer: the module reads no byte of it.
    const at = [x.alloc(k.length), x.alloc(p.length), x.alloc(l.length)];
    try {
      // Take the view after all the allocations: the module's memory may have grown, which makes an older view useless.
      const memory = new Uint8Array(x.memory.buffer);
      memory.set(k, at[0]!);
      memory.set(p, at[1]!);
      memory.set(l, at[2]!);
      const len = verifyKeys!(at[0]!, k.length, at[1]!, p.length, at[2]!, l.length);
      return new TextDecoder().decode(new Uint8Array(x.memory.buffer, x.answer_ptr(), len));
    } finally {
      x.dealloc(at[0]!, k.length);
      x.dealloc(at[1]!, p.length);
      x.dealloc(at[2]!, l.length);
    }
  };

  const plonk = (block: BlockFields, pins: Pins): string => {
    const line = new TextEncoder().encode(`${block.proofHex},${block.headerHex},${block.txsHex}`);
    const p = x.alloc(65);
    const l = x.alloc(line.length);
    try {
      // Take the view after both allocations: the module's memory may have grown, which makes an older view useless.
      const memory = new Uint8Array(x.memory.buffer);
      memory.set(pinBytes(pins), p);
      memory.set(line, l);
      const len = x.verify_block(p, l, line.length, 0, 0);
      return new TextDecoder().decode(new Uint8Array(x.memory.buffer, x.answer_ptr(), len));
    } finally {
      x.dealloc(p, 65);
      x.dealloc(l, line.length);
    }
  };

  const stark = (pins: Pins, proof: Uint8Array, text: string): string => {
    const [pb, l] = [pinBytes({ ...pins, kind: "stark" }), new TextEncoder().encode(text)];
    const at = [x.alloc(65), x.alloc(l.length), x.alloc(proof.length)];
    try {
      const memory = new Uint8Array(x.memory.buffer);
      memory.set(pb, at[0]!);
      memory.set(l, at[1]!);
      memory.set(proof, at[2]!);
      const len = x.verify_block(at[0]!, at[1]!, l.length, at[2]!, proof.length);
      return new TextDecoder().decode(new Uint8Array(x.memory.buffer, x.answer_ptr(), len));
    } finally {
      x.dealloc(at[0]!, 65);
      x.dealloc(at[1]!, l.length);
      x.dealloc(at[2]!, proof.length);
    }
  };

  const fold = (pins: Pins, foldRoot: string, proof: Uint8Array, text: string): string => {
    const m = /^(?:0x)?([0-9a-f]{64})$/i.exec(foldRoot);
    if (!m) throw new Error("The fold root must be 64 hex digits, with or without 0x.");
    const [pb, l] = [pinBytes({ ...pins, kind: "stark" }), new TextEncoder().encode(text)];
    const root = Uint8Array.from({ length: 32 }, (_, b) => parseInt(m[1]!.slice(2 * b, 2 * b + 2), 16));
    const at = [x.alloc(65), x.alloc(32), x.alloc(proof.length), x.alloc(l.length)];
    try {
      const memory = new Uint8Array(x.memory.buffer);
      memory.set(pb, at[0]!);
      memory.set(root, at[1]!);
      memory.set(proof, at[2]!);
      memory.set(l, at[3]!);
      const len = verifyFold!(at[0]!, at[1]!, at[2]!, proof.length, at[3]!, l.length);
      return new TextDecoder().decode(new Uint8Array(x.memory.buffer, x.answer_ptr(), len));
    } finally {
      x.dealloc(at[0]!, 65);
      x.dealloc(at[1]!, 32);
      x.dealloc(at[2]!, proof.length);
      x.dealloc(at[3]!, l.length);
    }
  };
  return hasStark ? Object.assign(plonk, { withKeys, stark, fold }) : plonk;
}

/** Reads the answer line: `ok` and ten facts, or `no` and the reason. */
export function parseAnswer(line: string): Answer {
  const [word, ...rest] = line.split(" ");
  if (word === "no" && rest.length > 0) return { ok: false, reason: rest.join(" ") };
  if (word === "ok" && rest.length === 10) {
    const [programVK, rootC, blockHash, parentHash, number, stateRoot, timestamp, gasLimit, gasUsed, txCount] = rest as [string, string, string, string, string, string, string, string, string, string];
    return { ok: true, programVK, rootC, blockHash, parentHash, number, stateRoot, timestamp, gasLimit, gasUsed, txCount };
  }
  throw new Error(`The check gave an answer that is not in its form: ${line}`);
}

/** The loaded check, and the size of the file it came from. */
export interface LoadedVerifier { verify: Verifier; bytes: number }

/** Downloads the .wasm file and loads it. `bytes` is the size of the file, for the panel to show. */
export async function fetchVerifier(url: string, fetcher: typeof fetch = fetch): Promise<LoadedVerifier> {
  const res = await fetcher(url);
  if (!res.ok) throw new Error(`The check could not be downloaded (${res.status}).`);
  const file = new Uint8Array(await res.arrayBuffer());
  return { verify: await loadVerifier(file), bytes: file.length };
}

/** Where a block's STARK proof is fetched by its hash. */
export const PROOF_ROUTE = (sha256: string): string => `/api/proof/${sha256}`;
/** The most bytes a proof may have: the sidecar's own cap, and the proof route's. A proof is about 413,000. */
export const MAX_PROOF_BYTES = 1 << 20;

/** The sidecar's own reasons for a proof of the other kind than its block's range, and for bytes that are not the proof their hash names, in its words. */
export const PLONK_IN_STARK = "a PLONK proof is not accepted for a block in a STARK range";
export const PLAIN_IN_PLONK = "a plain proof is not accepted for a block in a PLONK range";
export const HASH_MISMATCH = "the proof does not match its hash";

/** The SHA-256 of `bytes` as 64 lowercase hex digits, from the browser's own cryptography. */
export async function sha256Hex(bytes: Uint8Array): Promise<string> {
  const subtle = globalThis.crypto?.subtle;
  if (!subtle) throw new Error("This browser cannot work out a SHA-256 here, so the proof cannot be checked against its hash.");
  const digest = new Uint8Array(await subtle.digest("SHA-256", bytes as BufferSource));
  return Array.from(digest, (b) => b.toString(16).padStart(2, "0")).join("");
}

/** The route answered 404: the archive holds no proof for the hash (yet, or at all). Its message is the one the page always showed. */
export class ProofNotHeld extends Error {
  constructor() { super("The explorer does not hold this block's proof."); this.name = "ProofNotHeld"; }
}

/** How long after a block is final its proof is still taken to be on its way to the archive. Proofs reach it a few minutes after the block is final; past an hour a missing proof is a gap in the archive. */
export const PROOF_GAP_AFTER_MS = 60 * 60 * 1000;
/** What a page says for a proof the archive does not hold: `soon` is true when the block is recent (or its time is not known), so that trying again is worth it. `finalAt` is the time the block became final (an ISO time), `nowMs` the clock. */
export function missingProofNote(finalAt: string | null | undefined, nowMs: number): { soon: boolean; text: string } {
  const at = finalAt ? Date.parse(finalAt) : NaN;
  if (Number.isNaN(at)) return { soon: true, text: "This block's proof is not in the public archive yet. Proofs reach it a few minutes after a block is final, so if this block is new, try again shortly." };
  if (nowMs - at < PROOF_GAP_AFTER_MS) return { soon: true, text: "This block's proof is not in the public archive yet. Proofs reach it a few minutes after the block is final, so try again shortly." };
  return { soon: false, text: "The public archive does not hold this block's proof. This block has been final for over an hour, so this is a gap in the archive, not a delay." };
}

/** Downloads a proof by its hash from this explorer's own route, up to the proof's size limit. It is not checked against the hash here: `checkBlock` does that. */
export async function downloadProof(sha256: string, fetcher: typeof fetch = (...args) => fetch(...args)): Promise<Uint8Array> {
  const res = await fetcher(PROOF_ROUTE(sha256));
  if (res.status === 404) throw new ProofNotHeld();
  if (!res.ok) throw new Error(`The proof could not be downloaded (${res.status}).`);
  const declared = res.headers.get("content-length");
  if (declared !== null && /^\d+$/.test(declared) && Number(declared) > MAX_PROOF_BYTES) throw new Error("The proof is longer than a proof may be, so it was not downloaded.");
  const bytes = new Uint8Array(await res.arrayBuffer());
  if (bytes.length > MAX_PROOF_BYTES) throw new Error("The proof is longer than a proof may be.");
  return bytes;
}

/** What `checkBlock` needs of the block's key range: the key the block is checked under, with its kind, and the ranges around it. */
export interface BlockPins extends Pins { keys?: KeyRangePin[] }

export interface CheckHooks {
  /** Where the proof is fetched from; the default is `downloadProof`. */
  fetchProof?: (sha256: string) => Promise<Uint8Array>;
  /** The SHA-256 of the downloaded bytes; the default is the browser's. */
  sha256?: (bytes: Uint8Array) => Promise<string>;
  /** The clock the module's own run is timed by, in milliseconds. */
  now?: () => number;
  /** Called after the proof is in and before the module runs: the page lets the browser draw "Checking…" first. */
  beforeCheck?: () => Promise<void>;
  /** Called when a step starts: `proof` is the download. */
  step?: (step: "proof" | "check") => void;
}

/**
 * Checks a block's record by the kind of proof its key range has, and returns the sidecar's answer line and how long the module ran.
 *
 *  - A PLONK block in a PLONK range (the block's record holds the proof bytes): the check as it always was, `verify`, untouched.
 *  - A STARK block in a STARK range: the proof is downloaded by the hash the record names, its SHA-256 is worked out here and has to be that hash (`no the proof does not match its hash`
 *    otherwise), and the module checks it with the sidecar's `verify3` under the block's range and its neighbours.
 *  - A PLONK proof for a block in a STARK range, or a STARK's hash for a block in a PLONK range: refused with the sidecar's own words, whatever the program key and root say (the two kinds
 *    can carry the same pair, so the kind is what keeps one from standing for the other). The first is refused by the module itself, the second before the download.
 */
export async function checkBlock(verify: Verifier, block: BlockFields, pins: BlockPins, hooks: CheckHooks = {}): Promise<{ line: string; ms: number }> {
  const { now = () => performance.now(), beforeCheck = async () => undefined, step = () => undefined } = hooks;
  const kind = pins.kind ?? "plonk";
  const sha = block.proofSha256 ?? null;
  const timed = async (run: () => string): Promise<{ line: string; ms: number }> => {
    await beforeCheck();
    const t0 = now();
    const line = run();
    return { line, ms: now() - t0 };
  };
  if (sha === null && kind === "plonk") return timed(() => verify(block, { programVK: pins.programVK, rootC: pins.rootC, zisk: pins.zisk }));
  if (sha !== null && kind === "plonk") return { line: `no ${PLAIN_IN_PLONK}`, ms: 0 };
  const withKeys = verify.withKeys?.bind(verify);
  if (!withKeys) throw new Error("This check has no STARK check in it, so it cannot run a block that is proven with a STARK or one in a STARK range.");
  const keys = pins.keys && pins.keys.length > 0 ? pins.keys : [{ programVK: pins.programVK, rootC: pins.rootC, zisk: pins.zisk, kind, fromBlock: 0, untilBlock: null }];
  if (sha === null) return timed(() => withKeys(keys, null, `${block.proofHex},${block.headerHex},${block.txsHex}`));
  step("proof");
  const bytes = await (hooks.fetchProof ?? ((h) => downloadProof(h)))(sha);
  if ((await (hooks.sha256 ?? sha256Hex)(bytes)) !== sha) return { line: `no ${HASH_MISMATCH}`, ms: 0 };
  step("check");
  return timed(() => withKeys(keys, bytes, `${block.headerHex},${block.txsHex}`));
}

/** A checkpoint as `/api/checkpoints/{first}` gives it, in the fields the check reads: its window, the keys it was folded under (0x), the folded proof as hex and the window's block hashes (0x), in order. */
export interface CheckpointFields { first: number; last: number; count: number; programVK: string; rootC: string; foldRoot: string; proof: string; hashes: string[] }

/** The reason a checkpoint is refused when its record names other keys than this explorer's pins: the record does not choose the keys a fold is checked under. */
export const FOLD_KEYS_NOT_PINS = "the checkpoint was folded under keys that are not this explorer's pins";

const bare = (h: string) => h.replace(/^0x/i, "").toLowerCase();

/** The fold's answer line: `ok <programVK> <rootC> <foldRoot> <first> <count>`, or `no` and the reason. */
export type FoldAnswer = { ok: true; programVK: string; rootC: string; foldRoot: string; first: number; count: number } | { ok: false; reason: string };

export function parseFoldAnswer(line: string): FoldAnswer {
  const [word, ...rest] = line.split(" ");
  if (word === "no" && rest.length > 0) return { ok: false, reason: rest.join(" ") };
  if (word === "ok" && rest.length === 5 && /^\d+$/.test(rest[3]!) && /^\d+$/.test(rest[4]!)) {
    return { ok: true, programVK: rest[0]!, rootC: rest[1]!, foldRoot: rest[2]!, first: Number(rest[3]), count: Number(rest[4]) };
  }
  throw new Error(`The check gave an answer that is not in its form: ${line}`);
}

/**
 * Checks a checkpoint with the module's fold check, and returns the sidecar's answer line and how long the module ran. The keys are the pins' (`leaf`: the leaf pins of the STARK range
 * the window lies in, `foldRoot`: the fold key the pins name for it); a record that names other keys is refused with `FOLD_KEYS_NOT_PINS` before the module runs, since the record
 * is what is being checked. The window's hashes are the explorer's indexed blocks', which the folded proof has to commit to.
 */
export async function checkCheckpoint(verify: Verifier, cp: CheckpointFields, leaf: Pins, foldRoot: string, hooks: CheckHooks = {}): Promise<{ line: string; ms: number }> {
  const { now = () => performance.now(), beforeCheck = async () => undefined } = hooks;
  if (!verify.fold) throw new Error("This check has no fold check in it, so it cannot run a checkpoint.");
  const whole = cp.count === cp.last - cp.first + 1 && cp.hashes.length === cp.count && cp.hashes.every((h) => /^[0-9a-f]{64}$/.test(bare(h)));
  if (!whole) throw new Error("This checkpoint's window is not whole: its count, its last block and its hashes do not agree.");
  const hexProof = cp.proof;
  if (hexProof === "" || hexProof.length % 2 !== 0 || !/^[0-9a-f]+$/.test(hexProof)) throw new Error("This checkpoint's folded proof is not whole bytes of hex.");
  if (hexProof.length / 2 > MAX_PROOF_BYTES) throw new Error("This checkpoint's folded proof is longer than a proof may be.");
  if (bare(cp.programVK) !== bare(leaf.programVK) || bare(cp.rootC) !== bare(leaf.rootC) || bare(cp.foldRoot) !== bare(foldRoot)) return { line: `no ${FOLD_KEYS_NOT_PINS}`, ms: 0 };
  const proof = Uint8Array.from(hexProof.match(/../g)!, (b) => parseInt(b, 16));
  const line = `${cp.first},${cp.count},${cp.hashes.map(bare).join("")}`;
  await beforeCheck();
  const t0 = now();
  const answer = verify.fold(leaf, foldRoot, proof, line);
  return { line: answer, ms: now() - t0 };
}
