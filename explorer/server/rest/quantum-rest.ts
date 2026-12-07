/**
 * The reads behind `GET /api/quantum`: how many post-quantum accounts the factory made and how many operations of those accounts the EntryPoint ran (and how many succeeded), with the newest of each and
 * the transaction it is in. Everything is read from what the indexer keeps (`pq_accounts`, `pq_ops`, counted from the logs by server/indexer/quantum.ts); no chain or ledger is read here, and nothing here writes.
 */
import { hex, hexOrNull } from "./chain-rest.ts";
import { STANDARD_BLOCK_KEY, STANDARD_COUNT_KEY, STANDARD_READY_KEY } from "../indexer/standard-accounts.ts";
import { txTotal } from "./tx-total.ts";

type Row = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
type Query = (sql: string, values?: unknown[]) => Promise<Row[]>;

/** How many of the newest accounts and of the newest operations are listed. */
export const QUANTUM_LIST_MAX = 10;

export interface QuantumAccount { account: string; owner: string; block: number; timestamp: number | null; txHash: string | null }
export interface QuantumOperation { userOpHash: string; sender: string; success: boolean; block: number; timestamp: number | null; txHash: string | null }
export interface QuantumActivity {
  /** The block the accounts and operations are counted to; null before the first pass. */
  through: number | null;
  /**
   * `count` is the Quantum Safe accounts (the factory's). `standard` is the standard accounts: the addresses that have sent at least one transaction (an ordinary account an ECDSA key controls; a contract never sends one),
   * a counter the indexer keeps from the first block (migration-free, in `meta`), counted to the block `standardThrough`; null until its first pass has reached the newest block, so a partial count is never shown.
   * `quantumShare` is the Quantum Safe share of both together (count / (count + standard)); null where `standard` is null or both are 0.
   */
  accounts: { count: number; items: QuantumAccount[]; standard: number | null; standardThrough: number | null; quantumShare: number | null };
  /** `last24h` counts the operations in blocks of the last 24 hours (by the block's time). */
  operations: { count: number; succeeded: number; last24h: number; items: QuantumOperation[] };
  /** The transactions that carry at least one operation of a Quantum Safe account (`withQuantum`), and the chain's transactions (`total`, and `share` as a fraction, null where the explorer cannot say the total). */
  transactions: { withQuantum: number; total: number | null; share: number | null };
}

/** The window of `operations.last24h`. */
export const DAY_MS = 86_400_000;

export function createQuantumRest(query: Query, now: () => number = Date.now) {
  async function activity(limit = QUANTUM_LIST_MAX): Promise<QuantumActivity> {
    const since = new Date(now() - DAY_MS).toISOString();
    const [[m], [a], [o], accounts, operations, [day], [carrying], total, standardRows] = await Promise.all([
      query("select value from meta where key = 'quantum_block'"),
      query("select count(*)::text as n from pq_accounts"),
      query("select count(*)::text as n, (count(*) filter (where success))::text as ok from pq_ops"),
      query(
        `select a.account, a.owner, a.block_number, extract(epoch from b.timestamp)::bigint as ts, t.hash
         from (select * from pq_accounts order by block_number desc, log_index desc limit $1) a
           left join blocks b on b.number = a.block_number left join transactions t on t.block_number = a.block_number and t.tx_index = a.tx_index
         order by a.block_number desc, a.log_index desc`,
        [limit],
      ),
      query(
        `select p.user_op_hash, p.sender, p.success, p.block_number, extract(epoch from b.timestamp)::bigint as ts, t.hash
         from (select * from pq_ops order by block_number desc, log_index desc limit $1) p
           left join blocks b on b.number = p.block_number left join transactions t on t.block_number = p.block_number and t.tx_index = p.tx_index
         order by p.block_number desc, p.log_index desc`,
        [limit],
      ),
      // The first block at or after the cut (the block time's index finds it), and the operations from there on (the key of pq_ops starts with the block).
      query("select count(*)::text as n from pq_ops where block_number >= coalesce((select number from blocks where timestamp >= $1 order by timestamp, number limit 1), 9223372036854775807)", [since]),
      query("select count(*)::text as n from (select distinct block_number, tx_index from pq_ops) d"),
      txTotal((sql) => query(sql)).catch(() => null),
      query("select key, value from meta where key = any($1::text[])", [[STANDARD_COUNT_KEY, STANDARD_BLOCK_KEY, STANDARD_READY_KEY]]),
    ]);
    const kept = new Map(standardRows.map((r) => [String(r.key), String(r.value)]));
    const standard = kept.has(STANDARD_READY_KEY) && kept.has(STANDARD_COUNT_KEY) ? Number(kept.get(STANDARD_COUNT_KEY)) : null;
    const quantum = Number(a?.n ?? 0);
    const withQuantum = Number(carrying?.n ?? 0);
    return {
      through: m?.value == null ? null : Number(m.value),
      accounts: {
        count: quantum, standard, standardThrough: standard === null || !kept.has(STANDARD_BLOCK_KEY) ? null : Number(kept.get(STANDARD_BLOCK_KEY)),
        quantumShare: standard === null || quantum + standard === 0 ? null : quantum / (quantum + standard),
        items: accounts.map((r): QuantumAccount => ({ account: hex(r.account), owner: hex(r.owner), block: Number(r.block_number), timestamp: r.ts == null ? null : Number(r.ts), txHash: hexOrNull(r.hash ?? null) })),
      },
      operations: {
        count: Number(o?.n ?? 0), succeeded: Number(o?.ok ?? 0), last24h: Number(day?.n ?? 0),
        items: operations.map((r): QuantumOperation => ({ userOpHash: hex(r.user_op_hash), sender: hex(r.sender), success: r.success === true, block: Number(r.block_number), timestamp: r.ts == null ? null : Number(r.ts), txHash: hexOrNull(r.hash ?? null) })),
      },
      transactions: { withQuantum, total: total ? total.total : null, share: total && total.total > 0 ? withQuantum / total.total : null },
    };
  }

  /**
   * Which of these addresses the factory made (the accounts counted so far), and the block the accounts are counted to. An account made after that block is not in the answer yet: the caller says "not counted
   * yet" for a transaction above it, and does not say "no".
   */
  async function accountsAmong(addresses: string[]): Promise<{ through: number | null; accounts: Set<string> }> {
    if (addresses.length === 0) return { through: null, accounts: new Set() };
    const [m, rows] = await Promise.all([
      query("select value from meta where key = 'quantum_block'"),
      query("select account from pq_accounts where account = any($1::bytea[])", [addresses.map((a) => Buffer.from(a.slice(2), "hex"))]),
    ]);
    return { through: m[0]?.value == null ? null : Number(m[0].value), accounts: new Set(rows.map((r) => hex(r.account))) };
  }
  return { activity, accountsAmong };
}

export type QuantumRest = ReturnType<typeof createQuantumRest>;
