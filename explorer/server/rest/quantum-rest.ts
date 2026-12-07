/**
 * The reads behind `GET /api/quantum`: how many post-quantum accounts the factory made and how many operations of those accounts the EntryPoint ran (and how many succeeded), with the newest of each and
 * the transaction it is in. Everything is read from what the indexer keeps (`pq_accounts`, `pq_ops`, counted from the logs by server/indexer/quantum.ts); no chain or ledger is read here, and nothing here writes.
 */
import { hex, hexOrNull } from "./chain-rest.ts";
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
  accounts: { count: number; items: QuantumAccount[] };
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
    const [[m], [a], [o], accounts, operations, [day], [carrying], total] = await Promise.all([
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
    ]);
    const withQuantum = Number(carrying?.n ?? 0);
    return {
      through: m?.value == null ? null : Number(m.value),
      accounts: {
        count: Number(a?.n ?? 0),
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
