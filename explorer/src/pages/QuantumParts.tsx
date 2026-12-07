import { useQuery } from "@tanstack/react-query";
import { getQuantum, type ApiStatus } from "../api.ts";

/** The one shared read of /api/quantum: the page reads through it. */
export const useQuantum = () => useQuery({ queryKey: ["quantum"], queryFn: getQuantum, refetchInterval: 30_000 });

export interface ProofFacts {
  /** True when the blocks are proven with the plain STARK, a hash-based proof (the key the pins give for the newest range). */
  stark: boolean;
  /** The first block of the run of STARK ranges the chain is on now: 0 when it has been on STARK from its start; null when it is not on STARK. */
  since: number | null;
}

/** What the block proofs are now, read from the pins' key ranges (`/api/status`): the kind of the newest range, and where the unbroken run of STARK ranges up to it begins. */
export function proofFacts(pins: ApiStatus["pins"] | undefined): ProofFacts | null {
  if (!pins) return null;
  const keys: { fromBlock: number; kind?: "plonk" | "stark" }[] = pins.keys ?? [];
  const last = keys[keys.length - 1];
  if (!last || (last.kind ?? "plonk") !== "stark") return { stark: false, since: null };
  let i = keys.length - 1;
  while (i > 0 && keys[i - 1]!.kind === "stark") i--;
  return { stark: true, since: keys[i]!.fromBlock };
}
