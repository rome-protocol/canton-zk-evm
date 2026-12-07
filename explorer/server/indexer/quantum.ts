import type { Pool, PoolClient } from "pg";
import { ACCOUNT_CREATED, USER_OPERATION_EVENT, type QuantumDeployment } from "../quantum.ts";
import { REINDEX_KEY } from "./reindex.ts";
import { STANDARD_BLOCK_KEY, STANDARD_COUNT_KEY, STANDARD_READY_KEY } from "./standard-accounts.ts";

const bytea = (h: string): Buffer => Buffer.from(h.replace(/^0x/, ""), "hex");

/** The most blocks one pass counts: a pass is two reads of the logs by (address, event, block) and never a scan. */
export const QUANTUM_BATCH_BLOCKS = 5000;

/**
 * Counts the post-quantum accounts and their operations out of `logs` (which stage 1 writes for every contract) into `pq_accounts` and `pq_ops`: an account is one `AccountCreated` event of the account
 * factory; an operation is one `UserOperationEvent` of the EntryPoint whose sender is one of those accounts (an account made in the same bundle counts too, as the pass writes the accounts first).
 * A pass counts the blocks after `meta.quantum_block` up to the newest indexed block, at most `batch` of them, in one transaction with the cursor, so a pass that stops anywhere is run again from the
 * cursor. The first pass starts at the block of the factory's first event, so nothing before the accounts existed is read; with no event of the factory yet it only moves the cursor to the head.
 * `reindexRange` forgets all of it (`resetQuantum`), and the next passes count it again. Returns the blocks passed over; 0 when there is nothing to count (or a reindex holds the index).
 */
export async function quantumOnce(pool: Pick<Pool, "connect" | "query">, d: QuantumDeployment, batch = QUANTUM_BATCH_BLOCKS): Promise<{ blocks: number }> {
  const [state] = (await pool.query("select (select coalesce(max(number), 0) from blocks) as head, (select value from meta where key = 'quantum_block') as done")).rows;
  const head = Number(state.head);
  // Only the first pass looks for the factory's first event; every later pass starts at its cursor.
  const first = state.done === null ? (await pool.query("select min(block_number) as first from logs where address = $1", [bytea(d.factory)])).rows[0].first : null;
  let from: number;
  if (state.done !== null) from = Number(state.done);
  else if (first !== null) from = Number(first) - 1;
  else from = head;
  const to = Math.min(head, from + batch);
  const startsFirst = state.done === null && first === null;
  if (to <= from && !startsFirst) return { blocks: 0 };
  const c = await pool.connect();
  try {
    await c.query("begin");
    if (!(await c.query("select pg_try_advisory_xact_lock_shared($1) as ok", [REINDEX_KEY])).rows[0].ok) {
      await c.query("rollback");
      return { blocks: 0 };
    }
    if (to > from) {
      await c.query(
        `insert into pq_accounts (account, owner, key_hash, block_number, tx_index, log_index)
         select substring(topic1 from 13), substring(topic2 from 13), substring(data from 1 for 32), block_number, tx_index, log_index
           from logs where address = $1 and topic0 = $2 and block_number > $3 and block_number <= $4 and topic1 is not null and topic2 is not null and length(data) >= 32
         order by block_number, log_index
         on conflict (account) do nothing`,
        [bytea(d.factory), bytea(ACCOUNT_CREATED), from, to],
      );
      // `success` is the second word of the event's data.
      await c.query(
        `insert into pq_ops (block_number, log_index, tx_index, user_op_hash, sender, success)
         select l.block_number, l.log_index, l.tx_index, l.topic1, substring(l.topic2 from 13), get_byte(l.data, 63) <> 0
           from logs l where l.address = $1 and l.topic0 = $2 and l.block_number > $3 and l.block_number <= $4 and l.topic1 is not null and l.topic2 is not null and length(l.data) >= 64
             and exists (select 1 from pq_accounts a where a.account = substring(l.topic2 from 13))
         order by l.block_number, l.log_index
         on conflict (block_number, log_index) do nothing`,
        [bytea(d.entryPoint), bytea(USER_OPERATION_EVENT), from, to],
      );
    }
    await c.query("insert into meta (key, value) values ('quantum_block', $1) on conflict (key) do update set value = excluded.value", [String(to)]);
    await c.query("commit");
    return { blocks: Math.max(0, to - from) };
  } catch (e) {
    await c.query("rollback").catch(() => undefined);
    throw e;
  } finally {
    c.release();
  }
}

/** Forgets the accounts and operations, the standard accounts' count (standard-accounts.ts) and the blocks they are counted to, so that they are counted again from the factory's first event (the next pass of `quantumOnce`). */
export async function resetQuantum(c: Pick<PoolClient, "query">): Promise<void> {
  // One statement: a reindex asks for this once for every block it writes.
  await c.query("with a as (delete from pq_ops), b as (delete from pq_accounts) delete from meta where key = any($1::text[])", [["quantum_block", STANDARD_COUNT_KEY, STANDARD_BLOCK_KEY, STANDARD_READY_KEY]]);
}
