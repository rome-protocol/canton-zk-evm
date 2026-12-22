import type { TraceFrame } from "../api.ts";

/** What a call says when it did not fail itself but a call above it did (or the transaction failed): its effects were undone with the parent's. */
export const PARENT_FAILED = "parent call failed";

const key = (path: number[]) => path.join(",");

/** What the rule reads of a frame transaction: its sender, the frames' mode, flags, target (null is the sender) and value, and each frame's receipt status (1 ran, 0 failed, 2 skipped). */
export interface FrameTxFacts { sender: string; frames: { mode: number; flags: number; target: string | null; value: string }[]; statuses: number[] }

type Entry = Pick<TraceFrame, "traceAddress" | "callType" | "to" | "error"> & { value: string | bigint };

const ATOMIC_BATCH = 0x4;

/** Whether each frame was undone: it did not run, or a frame of its batch failed. A batch is a run of frames with the atomic flag and the first frame after the run; any other frame is a batch of one. */
function undoneFrames({ frames, statuses }: FrameTxFacts): boolean[] {
  const undone = statuses.map((s) => s !== 1);
  for (let start = 0; start < frames.length; ) {
    let end = start;
    while (end < frames.length - 1 && (frames[end]!.flags & ATOMIC_BATCH) !== 0) end++;
    if (statuses.slice(start, end + 1).includes(0)) undone.fill(true, start, end + 1);
    start = end + 1;
  }
  return undone;
}

/**
 * The paths of the root's children whose frame was undone. A child with no error took the next frame, after the one the previous such child took, that ran, is not a proof frame (its verifier runs in an EVM of its own and leaves no entry) and made the same call
 * (type, target and value; neither the caller nor the input is compared); the frames that left no entry (skipped, a VERIFY frame of default code) are passed over. A child that matches no frame is not listed.
 */
function undoneChildren(entries: readonly Entry[], tx: FrameTxFacts): Set<string> {
  const undone = undoneFrames(tx), out = new Set<string>();
  let next = 0;
  for (const c of entries) {
    if (c.traceAddress.length !== 1 || c.error !== null) continue;
    const j = tx.frames.findIndex((f, i) => i >= next && tx.statuses[i] === 1 && c.callType === (f.mode === 1 ? "staticcall" : "call") && f.mode !== 3 && c.to === (f.target ?? tx.sender) && BigInt(c.value) === BigInt(f.value));
    if (j < 0) continue;
    next = j + 1;
    if (undone[j]) out.add(key(c.traceAddress));
  }
  return out;
}

/**
 * For each entry of a trace, whether its effects were undone. Without `frameTx`: the transaction failed, or the entry itself or an entry above it failed. For a frame transaction (type 0x06,
 * whose receipt status is 0 when any frame failed) `succeeded` is not read: the entry or one above it failed, or its frame (the root's child above it) was undone by its own failure or its batch's.
 * This is the rule the server applies when it derives the internal-call rows, so the tab and the address pages agree.
 */
export function voidedFrames(entries: readonly Entry[], succeeded: boolean, frameTx?: FrameTxFacts): boolean[] {
  const failed = new Set<string>();
  for (const f of entries) if (f.error !== null) failed.add(key(f.traceAddress));
  const undone = frameTx ? undoneChildren(entries, frameTx) : new Set<string>();
  return entries.map((f) => {
    if (!frameTx && !succeeded) return true;
    for (let len = f.traceAddress.length; len >= 0; len--) if (failed.has(key(f.traceAddress.slice(0, len)))) return true;
    return undone.has(key(f.traceAddress.slice(0, 1)));
  });
}

/**
 * Whether a frame moved coin: a plain call (a delegatecall, callcode or staticcall shows its caller's value), a creation or a self-destruct (its value is
 * the balance sent to the refund address), with a value, that took effect. The same split the server makes when it derives the internal-call rows.
 */
export const movesCoin = (f: TraceFrame, voided: boolean): boolean =>
  !voided && f.value !== "0" && (f.type === "call" ? f.callType === "call" : true);
