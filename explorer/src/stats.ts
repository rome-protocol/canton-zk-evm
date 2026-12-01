import { useQuery } from "@tanstack/react-query";
import { getBlocks, getFaucetAddress, getInFlight, getStatsSeries, getStatsSummary, type ApiStatus, type BlockListItem, type InFlight, type StatsSeries, type StatsSummary } from "./api.ts";

/** What the home page's number cards take from the status and the in-flight route; the rest comes from the stats routes. */
export interface Summary {
  /** The newest final block, and the block being proven. */
  height: number | null;
  proving: number | null;
  /** Transactions that are not final: in a block being made or proven, and pending (accepted, in no block yet). Null when the in-flight route has not answered; `waiting` is the pending count, null when the stats have not given it. */
  notFinal: { inBlocks: number; waiting: number | null } | null;
}

/** The middle and the 95th percentile of some times, and how many blocks they come from. */
export interface Spread { medianMs: number; p95Ms: number; blocks: number }

/** The time to final of the blocks given, from the producer's cut to Canton's record time, over those the producer's log has a time for; null when none has. Used by the lists that read the newest blocks. */
export const finalSpread = (blocks: BlockListItem[]): Spread | null => {
  const ms = blocks.flatMap((b) => (b.finalSeconds === null ? [] : [Math.max(0, b.finalSeconds * 1000)])).sort((a, b) => a - b);
  return ms.length ? { medianMs: Math.round(percentile(ms, 0.5)), p95Ms: Math.round(percentile(ms, 0.95)), blocks: ms.length } : null;
};

const percentile = (sorted: number[], p: number) => sorted[Math.min(sorted.length - 1, Math.ceil(p * sorted.length) - 1)]!;

/**
 * The transactions that are not final yet, counted: those in blocks being proven (the attempts' counts) and the pending ones, which the stats count from the same
 * journal as the rows (`acceptedNotFinal.waiting`), so the count and the rows agree; reth's pool count leaves out a transaction that waits for an earlier nonce.
 * `pending` is null when the stats have not given it. The in-flight route's list is capped, so its length is not a count.
 */
export const notFinalCounts = (flight: InFlight, pending: number | null) => ({ inBlocks: flight.attempts.reduce((n, a) => n + (a.txCount ?? 0), 0), waiting: pending });

export const summarize = (status: ApiStatus, flight: InFlight | null, pending: number | null): Summary => ({
  height: status.final?.number ?? null,
  proving: status.proving?.number ?? null,
  notFinal: flight ? notFinalCounts(flight, pending) : null,
});

/** The pending count of a stats summary: the transactions accepted and in no block yet, from the journal. Null when the summary has none. */
export const pendingOf = (s: StatsSummary | null | undefined): number | null => s?.acceptedNotFinal?.waiting ?? null;

/**
 * How the hour's stats (which hold the pending count) are asked for: every few seconds like the rows when the stream is not up, so the count and the rows agree.
 * With the stream up, a block or an in-flight event reads them again together with the rows, and 30 s is only a backstop.
 */
export const pendingPoll = (live: boolean) => (live ? 30_000 : 5000);

/** The last hour of the stats, whose pending count is read on the same schedule as the rows it is shown with. */
export const useHour = (live: boolean) => useQuery({ queryKey: ["stats-summary", "1h"], queryFn: () => getStatsSummary("1h"), refetchInterval: pendingPoll(live) });

/** The pending count and when it was read; null until the stats answer. Shares the hour's read with the cards. */
export const usePending = (live: boolean): { count: number; readAt: number } | null => {
  const q = useHour(live);
  const count = pendingOf(q.data);
  return count === null ? null : { count, readAt: q.dataUpdatedAt };
};

/** The proof time a block usually takes: the 10th to the 90th percentile of the served proof times, so one slow proof does not stretch it. Null under three blocks with a time. */
export const usualProof = (blocks: BlockListItem[]): { lowMs: number; highMs: number } | null => {
  const ms = blocks.flatMap((b) => (b.proofSeconds === null ? [] : [Math.max(0, b.proofSeconds * 1000)])).sort((a, b) => a - b);
  return ms.length >= 3 ? { lowMs: Math.round(percentile(ms, 0.1)), highMs: Math.round(percentile(ms, 0.9)) } : null;
};

/** What a page knows of a route it reads: not answered yet, failed, or answered. */
export type Read = "loading" | "error" | "ok";
export const readOf = (q: { isError: boolean; data: unknown }): Read => (q.isError ? "error" : q.data ? "ok" : "loading");

/** How the lists are asked for: every few seconds, and not at all while the live stream is up (it says when to ask again). */
export const listPoll = (live: boolean) => (live ? false : 5000);

export const useBlocks = (limit: number, live: boolean, enabled = true) => useQuery({ queryKey: ["blocks", limit], queryFn: () => getBlocks(limit), refetchInterval: listPoll(live), enabled });
export const useInFlight = (live: boolean, enabled = true) => useQuery({ queryKey: ["in-flight"], queryFn: getInFlight, refetchInterval: listPoll(live), enabled });

/** The faucet's address, the one address the explorer knows by name; null when it has none or cannot be asked. */
export const useFaucetAddress = (enabled = true) => useQuery({ queryKey: ["faucet-address"], queryFn: getFaucetAddress, staleTime: 60_000, retry: false, enabled }).data ?? null;

/** The hour and the day of the stats the home page's cards show, and the median time to final by the hour of the last 72 of them (the series route's 7-day window, cut). */
export const useHomeStats = (painted = true, live = false) => {
  const hour = useHour(live);
  const day = useQuery({ queryKey: ["stats-summary", "24h"], queryFn: () => getStatsSummary("24h"), refetchInterval: 30_000, enabled: painted });
  const spark = useQuery({ queryKey: ["stats-series", "time_to_final_p50", "7d", "1h"], queryFn: () => getStatsSeries("time_to_final_p50", "7d", "1h"), refetchInterval: 60_000, enabled: painted });
  return { hour: fetched<StatsSummary>(hour), day: fetched<StatsSummary>(day), spark: fetched<StatsSeries>(spark) };
};
/** An answer and how it stands: the data is there when read, and kept while a later read fails or is under way. */
export interface Fetched<T> { data: T | null; read: Read }
const fetched = <T,>(q: { isError: boolean; data: T | undefined }): Fetched<T> => ({ data: q.data ?? null, read: readOf(q) });
