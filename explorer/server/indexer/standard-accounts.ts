import type { Pool } from "pg";
import { REINDEX_KEY } from "./reindex.ts";

/** The most blocks one pass counts: a pass reads the senders of those blocks and probes the sender index once for each, never a scan of the transactions. */
export const STANDARD_BATCH_BLOCKS = 5000;

/** The meta keys: the count, the block it is counted to, and `ready` once a pass has reached the newest block (before that the count is partial and is not given). */
export const STANDARD_COUNT_KEY = "standard_accounts";
export const STANDARD_BLOCK_KEY = "standard_accounts_block";
export const STANDARD_READY_KEY = "standard_accounts_ready";

/**
 * Counts the standard accounts: the addresses that have sent at least one transaction other than a frame transaction (an ordinary account controlled by an ECDSA key; a contract, a Quantum Safe account included, never sends one itself, and the sender of a frame transaction holds no ECDSA key).
 * An address is counted once, in the pass whose blocks hold its first transaction (no earlier transaction of the sender exists), so the count is kept by adding each pass's new senders to `meta`
 * in the same database transaction as the cursor: a pass that stops anywhere is run again from the cursor, and nothing is counted twice. The first passes walk the chain from its first block in batches (the backfill), each bounded by `batch` blocks;
 * a later pass counts the blocks after the cursor up to the newest block. `reindexRange` forgets all of it (`resetQuantum`), and the next passes count it again. Returns the blocks passed over; 0 when there is nothing to count (or a reindex holds the index).
 */
export async function standardOnce(pool: Pick<Pool, "connect" | "query">, batch = STANDARD_BATCH_BLOCKS): Promise<{ blocks: number }> {
  const [state] = (await pool.query("select (select max(number) from blocks) as head, (select value from meta where key = $1) as done", [STANDARD_BLOCK_KEY])).rows;
  if (state.head === null) return { blocks: 0 };
  const head = Number(state.head);
  const from = state.done === null ? -1 : Number(state.done);
  const to = Math.min(head, from + batch);
  if (to <= from) return { blocks: 0 };
  const c = await pool.connect();
  try {
    await c.query("begin");
    if (!(await c.query("select pg_try_advisory_xact_lock_shared($1) as ok", [REINDEX_KEY])).rows[0].ok) {
      await c.query("rollback");
      return { blocks: 0 };
    }
    // Senders in the blocks of the pass that sent nothing in an earlier block: the probe is the (from_address, block_number) index, one seek for each distinct sender.
    const [added] = (await c.query(
      `select count(*)::text as n from (select distinct from_address from transactions where type <> 6 and block_number > $1 and block_number <= $2) s
       where not exists (select 1 from transactions t where t.type <> 6 and t.from_address = s.from_address and t.block_number <= $1)`,
      [from, to],
    )).rows;
    await c.query(
      "insert into meta (key, value) values ($1, $2::text) on conflict (key) do update set value = (meta.value::bigint + $3::bigint)::text",
      [STANDARD_COUNT_KEY, added.n, added.n],
    );
    await c.query("insert into meta (key, value) values ($1, $2) on conflict (key) do update set value = excluded.value", [STANDARD_BLOCK_KEY, String(to)]);
    if (to === head) await c.query("insert into meta (key, value) values ($1, '1') on conflict (key) do nothing", [STANDARD_READY_KEY]);
    await c.query("commit");
    return { blocks: to - from };
  } catch (e) {
    await c.query("rollback").catch(() => undefined);
    throw e;
  } finally {
    c.release();
  }
}
