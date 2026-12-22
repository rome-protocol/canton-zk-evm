/**
 * A frame transaction from a recorded node run (the public chain data only): a proof frame, a VERIFY frame, a SENDER frame that sends 7, one that reverts and one that runs;
 * its receipt has the statuses [1, 1, 1, 0, 1] and status 0. The node traces the frames that were dispatched as the children of an empty root, so the proof frame has no entry
 * and the entries are the VERIFY frame at [0], the value frame at [1], the revert at [2] and the last frame at [3].
 */
import type { Frame } from "../server/frame-tx.ts";
import type { TraceFrame as ApiFrame } from "../src/api.ts";
import type { FrameTxFacts } from "../src/pages/txFrames.ts";
import type { TraceFrame } from "../server/indexer/reads.ts";

export const SENDER = "0xe501000fb1000000000000000000000000000000";
export const ENTRY_POINT = "0x00000000000000000000000000000000000000aa";
export const SINK = "0xe503000005000000000000000000000000000000";
export const REVERTER = "0xe503000003000000000000000000000000000000";
export const COUNTER = "0xe503000001000000000000000000000000000000";
const ZERO = "0x" + "0".repeat(40);

const frame = (mode: number, flags: number, target: string | null, value: bigint): Frame => ({ mode, flags, target, execLimit: 100_000n, stateLimit: 0n, value, data: new Uint8Array(mode === 3 ? 64 : 0) });

/** The five frames, as a transaction holds them. */
export const wbFrames = (): Frame[] => [frame(3, 0, null, 0n), frame(1, 3, null, 0n), frame(2, 0, SINK, 7n), frame(2, 0, REVERTER, 0n), frame(2, 0, COUNTER, 0n)];
export const WB_STATUSES = [1, 1, 1, 0, 1];

/** What the rule reads of a transaction: its frames (with `flag` set on the named ones) and the statuses. */
export const facts = (frames: Frame[], statuses: number[], flagged: number[] = []): FrameTxFacts => ({
  sender: SENDER,
  frames: frames.map((f, i) => ({ mode: f.mode, flags: flagged.includes(i) ? f.flags | 4 : f.flags, target: f.target, value: f.value.toString() })),
  statuses,
});
export const WB = (): FrameTxFacts => facts(wbFrames(), WB_STATUSES);

/** An entry of the trace as the route serves it. */
export const entry = (path: number[], over: Partial<ApiFrame> = {}): ApiFrame => ({
  traceAddress: path, type: "call", callType: "call", from: SENDER, to: COUNTER, value: "0", gas: 100_000, gasUsed: 100, input: "0x", inputSize: 0, error: null, created: null, ...over,
});
/** A creation at `path` that made `address`. */
export const made = (path: number[], address: string, over: Partial<ApiFrame> = {}): ApiFrame =>
  entry(path, { type: "create", callType: "create", from: COUNTER, to: address, input: "0x6080", inputSize: 2, created: address, ...over });

/** The recorded trace without its empty root (the route's form): the four dispatched frames. */
export const wbEntries = (): ApiFrame[] => [
  entry([0], { callType: "staticcall", from: ENTRY_POINT, to: SENDER, gas: 0x9bdc, gasUsed: 0x21 }),
  entry([1], { to: SINK, value: "7", gas: 0x11ad0, gasUsed: 0 }),
  entry([2], { to: REVERTER, gas: 0x17c78, gasUsed: 6, error: "Reverted" }),
  entry([3], { to: COUNTER, gas: 0x17c78, gasUsed: 0x1394 }),
];

/** The empty root the node's traces hold above the frames (the indexer's form). */
export const root = (): ApiFrame => entry([], { from: ZERO, to: ZERO, gas: 0, gasUsed: 0 });

/** An entry as the indexer reads it from reth. */
export const asRead = (f: ApiFrame): TraceFrame => ({
  traceAddress: f.traceAddress, type: f.type, callType: f.callType, from: f.from, to: f.to, value: BigInt(f.value), gas: f.gas, gasUsed: f.gasUsed, input: f.input, error: f.error,
  created: f.created === null ? null : { address: f.created, code: "0x6001" },
});
