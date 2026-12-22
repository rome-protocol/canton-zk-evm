/** Stage 2 writes a frame transaction's internal calls from each frame's own result, on the pinned PostgreSQL. */
import { describe, expect, it } from "vitest";
import type { Pool } from "pg";
import { migrate } from "../db/migrate.ts";
import { TEST_URL, checkRequired, withDatabase } from "../db/testing.ts";
import { CHAIN_ID, GATEWAY, PINS, makeChain } from "../../test/synthetic-chain.ts";
import { asRead, entry, root, wbEntries } from "../../test/frame-results.ts";
import { createIndexer } from "./indexer.ts";

describe.skipIf(!TEST_URL)("stage 2's internal calls of a frame transaction, on the pinned PostgreSQL", () => {
  checkRequired();

  it("T7: derives a frame transaction's rows from its frames and statuses, a failed transaction of another type as before, and reads the receipts again only for a block with a frame transaction", async () => {
    await withDatabase(async (pool: Pool) => {
      await migrate(pool);
      // Block 1 holds only type 2 transactions; block 2 holds five of them (the fifth failed) and the frame transaction.
      const chain = makeChain([{ txs: 5 }, { txs: 5, frameVariants: ["results"] }]);
      const set = (k: number, frames: ReturnType<typeof entry>[]) => {
        const t = chain.blocks[1]!.traces[k]!;
        t.frames = frames.map(asRead);
        t.calls = frames.length;
      };
      set(4, [entry([], { error: "Reverted" }), entry([0], { value: "3" })]);
      set(5, [root(), ...wbEntries()]);
      const indexer = createIndexer({ pool, reads: chain.reads, ledger: chain.ledger, pins: PINS, chainId: CHAIN_ID, gateway: GATEWAY, derive: "inline" });
      try {
        await indexer.open();
        expect(await indexer.runOnce()).toEqual({ state: "caught-up", indexed: 2 });
      } finally {
        await indexer.close();
      }
      const rows = (await pool.query("select tx_index, trace_address::text as path, value::text, error from internal_calls where block_number = 2 order by tx_index, trace_address")).rows;
      expect(rows.map((r) => [r.tx_index, r.path, r.value, r.error])).toEqual([[4, "{0}", "3", "parent call failed"], [5, "{1}", "7", null]]);
      // The receipts were read once for each block by stage 1, and once more by stage 2 for the block with the frame transaction.
      expect(chain.reads.calls.receipts).toBe(3);
    });
  });
});
