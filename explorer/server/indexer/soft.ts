/**
 * What to watch once a page tells a person "Done" for a step that is in a block and not yet confirmed. Three things can go wrong after that, and each has a number:
 * a block with transactions that was built and then undone (Canton refused it, or the producer died; not one dropped for a held deposit that its sender took back, and not one undone because Canton did not answer in time, which is
 * information and is named in the row's detail), a block that takes long to be confirmed, and a transaction that ran
 * more than once and ended failed (a step that ran again after another sender's transaction moved the state). The row is written by the indexer, from the lifecycle tables.
 */
import type { Pool } from "pg";
import type { HealthRow } from "./health.ts";

/**
 * The limits the row is held to. Settings of the indexer (`SOFT_UNDONE_BLOCKS_PER_DAY`, `SOFT_CONFIRM_P99_MS`, `SOFT_RERUN_FAILED_PER_DAY`, `SOFT_UNDO_EVENTS_PER_HOUR`); a count up to the limit is ok,
 * except `undoEventsPerHour`, which is the number of undo events within one hour from which the row is degraded.
 */
export interface SoftLimits { undonePerDay: number; confirmP99Ms: number; rerunFailedPerDay: number; undoEventsPerHour: number }
export const SOFT_DEFAULTS: SoftLimits = { undonePerDay: 0, confirmP99Ms: 60_000, rerunFailedPerDay: 0, undoEventsPerHour: 3 };

/** The window of the two counts, and of the two times. */
export const SOFT_DAY_MS = 86_400_000, SOFT_HOUR_MS = 3_600_000;
/** A block this young that has no answer yet is still in flight, not undone. */
export const SOFT_SETTLE_MS = 600_000;

/** One undo event: a failed Advance whose answer Canton never gave, and the blocks it undid (the block itself and the blocks cancelled because it did not commit). */
export interface UndoEvent {
  /** When the Advance was sent (ms since the epoch), or the block was cut when no send was recorded. */
  at: number;
  /** The blocks with transactions of the event that were undone, so re-run. */
  blocks: number;
  /** From the Advance being sent to Canton's last word on it, in seconds; null when either is not recorded. */
  answerSeconds: number | null;
  /** Of the transactions in those blocks, how many are still waiting: not final, not replaced by their sender and not lost. */
  notFinal: number;
  /** Of the transactions in those blocks, how many the builder said were lost (reth would not take them back) and that are not final. */
  lost: number;
}

/**
 * What the About page lists of the undone blocks of the last day: the attempts of one block (and the blocks cancelled behind it) that were undone for one cause. History, not a problem: it is counted against the limit
 * only while a transaction of it is not final or lost.
 */
export interface UndoEntry {
  /** The earliest time an attempt of the entry was sent, or cut when no send was recorded (ms since the epoch). */
  at: number;
  /** The first and the last block number of the entry. */
  first: number;
  last: number;
  /** The undone attempts with transactions. */
  attempts: number;
  /** The distinct transactions they included. */
  transactions: number;
  /** "planned stop", "held deposit taken back", "Canton did not answer", "proof failed", "Canton refused the block", "Canton did not take the block"; null when not known. */
  cause: string | null;
  /** Of those transactions, how many are still waiting, and how many the builder said were lost (as for an `UndoEvent`). */
  notFinal: number;
  lost: number;
}

/** The newest events, and the newest history entries, the row's value lists. */
export const SOFT_EVENTS_LISTED = 10;

export interface SoftMeasures {
  /**
   * Blocks with transactions that were built in the last day and never confirmed as built, and the first of them; of those, how many were dropped when the producer stopped cleanly
   * (a deploy, a restart, a reclaim: planned, nothing to fix), how many of the rest were undone because a held deposit in them was taken back by its sender (or the block was cancelled
   * because an earlier one was: normal behaviour of a held deposit, nothing to fix), and the first of what is left that is not resolved. `resolved`: of the rest (the unplanned ones), how many have every transaction final
   * or replaced by its sender: history, not counted against the limit; absent means none is known to be.
   */
  undone: { count: number; first: number | null; atStop: number; takenBack: number; firstUnplanned: number | null; resolved?: number };
  /** From "in a block" to "confirmed", for the transactions that became final in the last hour. */
  confirm: { count: number; p50Ms: number | null; p99Ms: number | null };
  /** From the public RPC taking a send to "in a block", for the same transactions. */
  sent: { p99Ms: number | null };
  /** Transactions that became final in the last day after more than one run and with a failed result, and the first of them. */
  rerunFailed: { count: number; first: string | null };
  /**
   * Of the undone blocks (and not of those counted as dropped at a planned stop or for a take-back): the ones undone because Canton did not answer an Advance in time (the attempt's outcome `unknown`, then settled
   * `not committed`) or because they were cancelled for that block, by event, oldest first. They are information, never counted in `firstUnplanned`.
   */
  cantonSide: { blocks: number; events: UndoEvent[] };
  /** The undone blocks of the last day, whatever the cause, by entry, for the value's `undoHistory`. */
  history?: UndoEntry[];
}

const seconds = (ms: number): number => Math.round(ms / 1000);
const plural = (n: number, one: string, many: string): string => `${n} ${n === 1 ? one : many}`;
/** A time of day in UTC, as the row says it: 06:01Z. */
const clock = (ms: number): string => `${new Date(ms).toISOString().slice(11, 16)}Z`;

/** The first run of undo events that has `limit` or more of them within one hour (an hour apart counts), as its first time and its size; null when there is none. */
function burst(events: UndoEvent[], limit: number): { first: number; count: number } | null {
  const at = events.map((e) => e.at).sort((a, b) => a - b);
  for (let i = 0; i + limit - 1 < at.length; i++) {
    if (at[i + limit - 1]! - at[i]! > SOFT_HOUR_MS) continue;
    let n = limit;
    while (i + n < at.length && at[i + n]! - at[i]! <= SOFT_HOUR_MS) n++;
    return { first: at[i]!, count: n };
  }
  return null;
}

/** What the row says of the Canton-side undo events: the only one, or the newest of several, and what became of its blocks. */
function eventText(events: UndoEvent[]): string {
  const e = events.reduce((a, b) => (b.at >= a.at ? b : a));
  const when = events.length === 1 ? `1 event at ${clock(e.at)}` : `${events.length} events in the last day, the latest at ${clock(e.at)}`;
  const cause = e.answerSeconds === null ? "Canton did not answer" : `Canton did not answer in ${Math.round(e.answerSeconds)} s`;
  const parts = [e.notFinal > 0 ? `${plural(e.notFinal, "transaction", "transactions")} not final yet` : null, e.lost > 0 ? `${plural(e.lost, "transaction", "transactions")} lost` : null].filter((x): x is string => x !== null);
  const after = parts.length ? parts.join(", ") : "all final";
  return `${when}: ${cause}; ${plural(e.blocks, "block", "blocks")} re-run, ${after}`;
}

export function softRow(m: SoftMeasures, limits: SoftLimits): HealthRow {
  const why: string[] = [];
  const unplanned = m.undone.count - m.undone.atStop - m.undone.takenBack - m.cantonSide.blocks - (m.undone.resolved ?? 0);
  if (unplanned > limits.undonePerDay) why.push(`${unplanned} block${unplanned === 1 ? "" : "s"} with transactions ${unplanned === 1 ? "was" : "were"} undone in the last day, not at a planned stop (the first is block ${m.undone.firstUnplanned})`);
  if (m.confirm.p99Ms !== null && m.confirm.p99Ms > limits.confirmP99Ms) why.push(`a block takes ${seconds(m.confirm.p99Ms)} s to be confirmed at the 99th percentile of the last hour, over the limit of ${seconds(limits.confirmP99Ms)} s`);
  if (m.rerunFailed.count > limits.rerunFailedPerDay) why.push(`${m.rerunFailed.count} transaction${m.rerunFailed.count === 1 ? "" : "s"} that ran more than once ended failed in the last day (the first is ${m.rerunFailed.first})`);
  for (const e of [...m.cantonSide.events].sort((a, b) => a.at - b.at)) {
    if (e.lost > 0) why.push(`${plural(e.lost, "transaction", "transactions")} of the undo at ${clock(e.at)} ${e.lost === 1 ? "was" : "were"} lost`);
  }
  const repeated = m.cantonSide.events.length >= limits.undoEventsPerHour ? burst(m.cantonSide.events, limits.undoEventsPerHour) : null;
  if (repeated) why.push(`${repeated.count} undo events within one hour, the first at ${clock(repeated.first)} (the row is degraded from ${limits.undoEventsPerHour})`);
  const events = [...m.cantonSide.events].sort((a, b) => a.at - b.at);
  const note = events.length ? eventText(events) : null;
  const history = (m.history ?? []).slice(-SOFT_EVENTS_LISTED);
  return {
    id: "soft_confirmation", status: why.length ? "degraded" : "ok",
    value: {
      undoneBlocksLastDay: m.undone.count, undoneAtPlannedStopLastDay: m.undone.atStop, undoneTakenBackLastDay: m.undone.takenBack, firstUndoneBlock: m.undone.first,
      inBlockToConfirmedMs: { p50: m.confirm.p50Ms, p99: m.confirm.p99Ms, transactions: m.confirm.count }, sentToInBlockP99Ms: m.sent.p99Ms,
      rerunFailedLastDay: m.rerunFailed.count, firstRerunFailed: m.rerunFailed.first,
      undoneCantonSideLastDay: m.cantonSide.blocks, undoEventsLastDay: events.length, undoLostTransactionsLastDay: events.reduce((n, e) => n + e.lost, 0),
      undoEvents: events.slice(-SOFT_EVENTS_LISTED).map((e) => ({ at: new Date(e.at).toISOString(), blocks: e.blocks, answerSeconds: e.answerSeconds === null ? null : Math.round(e.answerSeconds), notFinal: e.notFinal, lost: e.lost })),
      ...(history.length ? { undoHistory: history.map((e) => ({ ...e, at: new Date(e.at).toISOString() })) } : {}),
    },
    threshold: { undoneBlocksPerDay: limits.undonePerDay, confirmP99Ms: limits.confirmP99Ms, rerunFailedPerDay: limits.rerunFailedPerDay, undoEventsPerHour: limits.undoEventsPerHour },
    detail: [...why, ...(note ? [note] : [])].join("; ") || null,
  };
}

const AT_STOP = "coalesce(r.stop_state, '') = 'stopped' and (a.outcome is null or a.resolved_outcome is not distinct from 'restarted')";
/** The builder said a held deposit in the block was taken back, or the block was cancelled because the earlier block it was built on (`depends_on_seq`) was dropped for that. */
const TAKEN_BACK = "(a.held_taken_back or coalesce(d.held_taken_back, false))";
/**
 * The Canton-side cause: Canton gave no answer to the Advance (the attempt's outcome is `unknown`) and the command was then settled as `not committed` (`resolved_outcome`), or the attempt was cancelled
 * (`outcome` `cancelled`, "an earlier block did not commit") for an attempt (`depends_on_seq`, `d`) that was undone so. The attempt that was the cause: `a` itself, or `d`.
 */
const CANTON_ROOT = "(case when a.outcome = 'unknown' and a.resolved_outcome = 'not committed' then a.attempt_id when a.outcome = 'cancelled' and d.outcome = 'unknown' and d.resolved_outcome = 'not committed' then d.attempt_id end)";
const CANTON_SIDE = `(${CANTON_ROOT} is not null and not (${AT_STOP}) and not ${TAKEN_BACK})`;
/** The same filter as the undone count's: neither at a planned stop, nor taken back, nor Canton-side. */
const UNPLANNED = `(not (${AT_STOP}) and not ${TAKEN_BACK} and ${CANTON_ROOT} is null)`;
/** Every one of the attempt's `tx_count` included transactions is recorded and final, or replaced by its sender: nothing of the undo is open. An attempt whose transactions the journal never recorded is not. */
const RESOLVED = "(select count(*) from attempt_transactions x join tx_lifecycle l on l.tx_hash = x.tx_hash where x.attempt_id = a.attempt_id and x.left_out_reason is null and l.state in ('final', 'replaced')) = a.tx_count";
/** The attempt an undone attempt was undone for: itself, or the one a cancelled attempt depended on (`d`). */
const ROOT = (col: string) => `(case when a.outcome = 'cancelled' and d.attempt_id is not null then d.${col} else a.${col} end)`;
const CAUSE = `(case when ${AT_STOP} then 'planned stop' when ${TAKEN_BACK} then 'held deposit taken back' when ${CANTON_ROOT} is not null then 'Canton did not answer'
  when ${ROOT("proof_outcome")} is not null and ${ROOT("proof_outcome")} <> 'ok' then 'proof failed' when ${ROOT("outcome")} = 'refused' then 'Canton refused the block' when ${ROOT("outcome")} = 'not_taken' then 'Canton did not take the block' end)`;
/** Of the transactions of the attempts `e.ids`: how many are still waiting (not final, not replaced by their sender and not lost), how many the builder said were lost, and how many there are. */
const NOT_FINAL = "(select count(distinct x.tx_hash) from attempt_transactions x left join tx_lifecycle l on l.tx_hash = x.tx_hash where x.attempt_id = any(e.ids) and x.left_out_reason is null and coalesce(l.state, '') not in ('final', 'replaced', 'lost'))";
const LOST = "(select count(distinct x.tx_hash) from attempt_transactions x join tx_lifecycle l on l.tx_hash = x.tx_hash where x.attempt_id = any(e.ids) and x.left_out_reason is null and l.state = 'lost')";
const TRANSACTIONS = "(select count(distinct x.tx_hash) from attempt_transactions x where x.attempt_id = any(e.ids) and x.left_out_reason is null)";
const whole = (v: unknown): number | null => (v === null || v === undefined ? null : Math.round(Number(v)));

/** Reads the four measures from the lifecycle tables, against the clock `nowMs`. */
export async function measureSoft(pool: Pool, nowMs: number): Promise<SoftMeasures> {
  const at = "to_timestamp($1 / 1000.0)";
  // Built (it has a hash), with transactions, and neither answered as committed, nor settled as committed, nor seen final: a block still in flight is left out until it has had time to settle.
  const undoneFrom = `from block_attempts a left join producer_runs r on r.run_id = a.run_id left join block_attempts d on d.run_id = a.run_id and d.attempt_seq = a.depends_on_seq
        where a.tx_count > 0 and a.block_hash is not null and a.cut_at > ${at} - $2 * interval '1 millisecond' and a.cut_at < ${at} - $3 * interval '1 millisecond'
          and a.outcome is distinct from 'committed' and a.resolved_outcome is distinct from 'committed' and a.final_seen_at is null`;
  const [undone, events, history, times, rerun] = await Promise.all([
    // One dropped when its producer run stopped cleanly (no answer, or settled as restarted, in a run that ended 'stopped') is counted apart: a deploy or a reclaim does it, and nothing is wrong.
    // So is one dropped for a held deposit its sender took back before the block's Advance (hold mode lets the depositor do that), which the builder's own line says; a block at a stop is counted once.
    // And so is one undone because Canton gave no answer to the Advance (outcome unknown, settled as not committed), or cancelled for such a block: information, with its event named by the next query.
    // Of the rest, one whose transactions are all final (or replaced) is resolved: history, with its entry named by the query after next.
    pool.query(
      `select count(*) as n, min(a.number) as first,
              count(*) filter (where ${AT_STOP}) as at_stop, count(*) filter (where ${TAKEN_BACK} and not (${AT_STOP})) as taken_back, count(*) filter (where ${CANTON_SIDE}) as canton_side,
              count(*) filter (where ${UNPLANNED} and ${RESOLVED}) as resolved, min(a.number) filter (where ${UNPLANNED} and not (${RESOLVED})) as first_unplanned
         ${undoneFrom}`, [nowMs, SOFT_DAY_MS, SOFT_SETTLE_MS]),
    // The events of those blocks: one per attempt that was the cause (a failed Advance), with the blocks it undid, when it was sent, how long Canton took to give up on it, and how many of the transactions of
    // those blocks are not final yet (a transaction its sender replaced is not waited for), and how many the builder said were lost.
    pool.query(
      `select ro.attempt_id as root, e.blocks, coalesce(ro.submitted_at, ro.cut_at) as event_at, extract(epoch from (ro.answered_at - ro.submitted_at)) as answer_seconds,
              ${NOT_FINAL} as not_final, ${LOST} as lost
         from (select c.root, count(*) as blocks, array_agg(c.id) as ids
                 from (select ${CANTON_ROOT} as root, a.attempt_id as id ${undoneFrom} and ${CANTON_SIDE}) c group by c.root) e
         join block_attempts ro on ro.attempt_id = e.root
        order by event_at, root`, [nowMs, SOFT_DAY_MS, SOFT_SETTLE_MS]),
    // The history: the same attempts, of every cause, one entry for the attempts of one cause at one block (the block itself, or the one a cancelled attempt depended on), with the transactions counted over the whole entry.
    pool.query(
      `select e.cause, e.at, e.first, e.last, e.attempts, ${TRANSACTIONS} as transactions, ${NOT_FINAL} as not_final, ${LOST} as lost
         from (select c.cause, min(c.at) as at, min(c.number) as first, max(c.number) as last, count(*) as attempts, array_agg(c.id) as ids
                 from (select ${CAUSE} as cause, ${ROOT("number")} as root_number, coalesce(a.submitted_at, a.cut_at) as at, a.number, a.attempt_id as id ${undoneFrom}) c
                group by c.cause, c.root_number) e
        order by e.at, e.first`, [nowMs, SOFT_DAY_MS, SOFT_SETTLE_MS]),
    // The time of the attempt that committed the transaction, as the transaction's lifecycle shows it (committedAt - includedAt), for what became final in the last hour.
    pool.query(
      `select count(*) as n,
              percentile_cont(0.5) within group (order by s.confirm_ms) as p50, percentile_cont(0.99) within group (order by s.confirm_ms) as p99,
              percentile_cont(0.99) within group (order by s.sent_ms) filter (where s.sent_ms is not null) as sent_p99
         from (select extract(epoch from (case when a.outcome = 'committed' then a.answered_at else coalesce(a.resolved_at, a.answered_at) end - l.first_included_at)) * 1000 as confirm_ms,
                      extract(epoch from (l.first_included_at - l.accepted_at)) * 1000 as sent_ms
                 from tx_lifecycle l
                 join lateral (select ba.outcome, ba.answered_at, ba.resolved_at from attempt_transactions x join block_attempts ba on ba.attempt_id = x.attempt_id
                                where x.tx_hash = l.tx_hash and x.left_out_reason is null and (ba.outcome = 'committed' or ba.resolved_outcome = 'committed') order by ba.attempt_id desc limit 1) a on true
                where l.final_at > ${at} - $2 * interval '1 millisecond' and l.final_at <= ${at} and l.first_included_at is not null) s
        where s.confirm_ms is not null and s.confirm_ms >= 0`, [nowMs, SOFT_HOUR_MS]),
    pool.query(
      `select count(*) as n, (array_agg(l.tx_hash order by l.final_at))[1] as first
         from tx_lifecycle l join tx_hashes h on h.hash = l.tx_hash join transactions t on t.block_number = h.block_number and t.tx_index = h.tx_index
        where l.attempts > 1 and t.status = 0 and l.final_at > ${at} - $2 * interval '1 millisecond' and l.final_at <= ${at}`, [nowMs, SOFT_DAY_MS]),
  ]);
  const u = undone.rows[0], t = times.rows[0], r = rerun.rows[0];
  const undoEvents = events.rows.map((e) => ({ at: (e.event_at as Date).getTime(), blocks: Number(e.blocks), answerSeconds: e.answer_seconds === null ? null : Number(e.answer_seconds), notFinal: Number(e.not_final), lost: Number(e.lost) }));
  return {
    undone: { count: Number(u.n), first: u.first === null ? null : Number(u.first), atStop: Number(u.at_stop), takenBack: Number(u.taken_back), firstUnplanned: u.first_unplanned === null ? null : Number(u.first_unplanned), resolved: Number(u.resolved) },
    confirm: { count: Number(t.n), p50Ms: whole(t.p50), p99Ms: whole(t.p99) },
    sent: { p99Ms: whole(t.sent_p99) },
    rerunFailed: { count: Number(r.n), first: r.first === null ? null : `0x${(r.first as Buffer).toString("hex")}` },
    cantonSide: { blocks: Number(u.canton_side), events: undoEvents },
    history: history.rows.map((h) => ({ at: (h.at as Date).getTime(), first: Number(h.first), last: Number(h.last), attempts: Number(h.attempts), transactions: Number(h.transactions), cause: h.cause as string | null, notFinal: Number(h.not_final), lost: Number(h.lost) })),
  };
}
