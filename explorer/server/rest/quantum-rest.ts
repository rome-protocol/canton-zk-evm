/**
 * The reads behind `GET /api/quantum`: how many post-quantum accounts the factory made and how many operations of those accounts the EntryPoint ran (and how many succeeded), with the newest of each and
 * the transaction it is in. Everything is read from what the indexer keeps (`pq_accounts`, `pq_ops`, counted from the logs by server/indexer/quantum.ts); no chain or ledger is read here, and nothing here writes.
 */
import { hex, hexOrNull } from "./chain-rest.ts";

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
  operations: { count: number; succeeded: number; items: QuantumOperation[] };
}

export function createQuantumRest(query: Query) {
  async function activity(limit = QUANTUM_LIST_MAX): Promise<QuantumActivity> {
    const [[m], [a], [o], accounts, operations] = await Promise.all([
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
    ]);
    return {
      through: m?.value == null ? null : Number(m.value),
      accounts: {
        count: Number(a?.n ?? 0),
        items: accounts.map((r): QuantumAccount => ({ account: hex(r.account), owner: hex(r.owner), block: Number(r.block_number), timestamp: r.ts == null ? null : Number(r.ts), txHash: hexOrNull(r.hash ?? null) })),
      },
      operations: {
        count: Number(o?.n ?? 0), succeeded: Number(o?.ok ?? 0),
        items: operations.map((r): QuantumOperation => ({ userOpHash: hex(r.user_op_hash), sender: hex(r.sender), success: r.success === true, block: Number(r.block_number), timestamp: r.ts == null ? null : Number(r.ts), txHash: hexOrNull(r.hash ?? null) })),
      },
    };
  }
  return { activity };
}

export type QuantumRest = ReturnType<typeof createQuantumRest>;
