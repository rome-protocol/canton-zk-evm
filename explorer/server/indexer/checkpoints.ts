import type { Pool } from "pg";
import type { CheckpointRecord } from "../ledger.ts";

const bytes = (hex: string) => Buffer.from(hex.replace(/^0x/, ""), "hex");

/**
 * Keeps the checkpoint records the walk read, one row for each window (`first_number`). A window has one record, so a record read again (the cursor moves with the block records
 * and may stay behind a checkpoint) changes nothing. A record of another chain is not this chain's and is left out. The row names its window; the blocks of the window are the
 * indexed blocks', so a row may come before the last of them. Returns how many rows were added.
 */
export async function storeCheckpoints(pool: Pick<Pool, "query">, rows: CheckpointRecord[], chainId: number): Promise<number> {
  let added = 0;
  for (const r of rows) {
    if (r.chainId !== chainId) continue;
    const done = await pool.query(
      `insert into checkpoints (first_number, last_number, count, contract_id, update_id, record_time, start_hash_chain, end_hash_chain, program_vk, root_c, fold_root, proof)
       values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) on conflict (first_number) do nothing`,
      [r.firstNumber, r.lastNumber, r.count, r.contractId, r.updateId, r.recordTime, bytes(r.startHashChain), bytes(r.endHashChain), bytes(r.programVK), bytes(r.rootC), bytes(r.foldRoot), bytes(r.proofHex)],
    );
    added += done.rowCount ?? 0;
  }
  return added;
}
