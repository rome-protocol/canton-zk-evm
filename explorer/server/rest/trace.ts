/** A transaction's call tree from reth (`trace_transaction`, the parity format), as flat frames: a frame's `traceAddress` places it in the tree. */
import { frame } from "../indexer/reads.ts";
import type { Reth } from "../reth.ts";
import { RethError } from "../reth.ts";

/** The most frames served for one transaction; the answer says when it is cut. */
export const MAX_FRAMES = 5000;
const ZERO = "0x" + "0".repeat(40);

export interface CallFrame {
  traceAddress: number[]; type: "call" | "create" | "suicide"; callType: string; from: string; to: string | null; value: string; gas: number | null; gasUsed: number | null; input: string; error: string | null;
  /** The address a creation made. */
  created: string | null;
}

export type Trace = { frames: CallFrame[]; truncated: boolean };

/** The server keeps no copy of a trace: the answer for a final transaction carries immutable cache headers, so browsers and the CDN hold it. */
export async function traceOf(reth: Pick<Reth, "rpc">, hash: string): Promise<Trace | null> {
  const result = await reth.rpc("trace_transaction", [hash]);
  if (result === null) return null;
  if (!Array.isArray(result)) throw new RethError("trace_transaction: reth sent something that is not a list");
  let parsed;
  try {
    parsed = result.flatMap((x) => { const f = frame(x); return f ? [f] : []; });
  } catch (e) {
    throw new RethError(`trace_transaction: ${(e as Error).message}`);
  }
  // A frame transaction's frames run below an empty parent (from and to both 0x0, no input): no signed transaction comes from 0x0, so that entry is left out.
  const kept = parsed.filter((f) => !(f.traceAddress.length === 0 && f.from === ZERO && f.to === ZERO && f.input === "0x"));
  return {
    frames: kept.slice(0, MAX_FRAMES).map((f) => ({
      traceAddress: f.traceAddress, type: f.type, callType: f.callType, from: f.from, to: f.to, value: f.value.toString(), gas: f.gas, gasUsed: f.gasUsed, input: f.input, error: f.error, created: f.created?.address ?? null,
    })),
    truncated: kept.length > MAX_FRAMES,
  };
}
