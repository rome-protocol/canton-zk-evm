/** The post-quantum accounts and operations, counted from the logs the indexer wrote. On the pinned PostgreSQL. */
import { describe, expect, it } from "vitest";
import { encodeAbiParameters } from "viem";
import type { Pool } from "pg";
import { TEST_URL, checkRequired, withDatabase } from "../db/testing.ts";
import { migrate } from "../db/migrate.ts";
import { CHAIN_ID, GATEWAY, PINS, makeChain, type BlockShape } from "../../test/synthetic-chain.ts";
import { ACCOUNT_CREATED, USER_OPERATION_EVENT, type QuantumDeployment } from "../quantum.ts";
import { createAccountRest } from "../rest/account-rest.ts";
import { createQuantumRest } from "../rest/quantum-rest.ts";
import { createIndexer, type Indexer } from "./indexer.ts";
import { quantumOnce } from "./quantum.ts";
import { standardOnce } from "./standard-accounts.ts";
import { reindexRange } from "./reindex.ts";

const FACTORY = "0x" + "f1".repeat(20), ENTRY = "0x" + "e1".repeat(20), VALIDATOR = "0x" + "c1".repeat(20);
const A = "0x" + "a1".repeat(20), B = "0x" + "a2".repeat(20), OTHER = "0x" + "a3".repeat(20), OWNER = "0x" + "b1".repeat(20);
const DEPLOYMENT: QuantumDeployment = {
  entryPoint: ENTRY, factory: FACTORY, validator: VALIDATOR, bundlerUrl: "https://bundler.example/", precompiles: [], precompilesLiveSince: "2026-12-07T13:42:00Z", docsUrl: "https://docs.example/", makeUrl: "https://swap.example/",
};
const word = (a: string) => "0x" + "00".repeat(12) + a.slice(2);
const created = (account: string) => ({ address: FACTORY, topics: [ACCOUNT_CREATED, word(account), word(OWNER)], data: "0x" + "77".repeat(32) });
const op = (sender: string, success: boolean, n: number) => ({
  address: ENTRY, topics: [USER_OPERATION_EVENT, "0x" + n.toString(16).padStart(64, "0"), word(sender), word("0x" + "00".repeat(20))],
  data: encodeAbiParameters([{ type: "uint256" }, { type: "bool" }, { type: "uint256" }, { type: "uint256" }], [BigInt(n), success, 1000n, 90000n]),
});
const opened: Indexer[] = [];
// The indexer holds a connection of the pool: it is closed before the database is dropped.
const inDb = (fn: (pool: Pool) => Promise<void>) => withDatabase(async (pool) => {
  try { await fn(pool); } finally { for (const i of opened.splice(0)) await i.close().catch(() => undefined); }
});

async function setUp(pool: Pool, shapes: BlockShape[]) {
  await migrate(pool);
  const chain = makeChain(shapes);
  chain.reads.rethHead = shapes.length;
  chain.ledger.ledgerHead = shapes.length;
  const indexer = createIndexer({ pool, reads: chain.reads, ledger: chain.ledger, pins: PINS, chainId: CHAIN_ID, gateway: GATEWAY, derive: "inline" });
  opened.push(indexer);
  await indexer.open();
  await indexer.runOnce();
  return chain;
}
const query = (pool: Pool) => async (sql: string, values?: unknown[]) => (await pool.query(sql, values)).rows;
const accountsOf = async (pool: Pool) => (await pool.query("select encode(account, 'hex') as a, block_number::int as b from pq_accounts order by block_number, log_index")).rows.map((r) => [r.a, r.b]);
const opsOf = async (pool: Pool) => (await pool.query("select encode(sender, 'hex') as s, success, block_number::int as b from pq_ops order by block_number, log_index")).rows.map((r) => [r.s, r.success, r.b]);
const cursor = async (pool: Pool) => (await pool.query("select value from meta where key = 'quantum_block'")).rows[0]?.value ?? null;

/** Block 1 has an operation before any account exists, block 2 makes A, block 3 runs A's operation and a stranger's, block 4 a failed one of A, block 5 makes B and runs B's first operation, block 6 is empty. */
const SHAPES: BlockShape[] = [
  { txs: 1, extraLogs: [op(A, true, 1)] },
  { txs: 1, extraLogs: [created(A)] },
  { txs: 1, extraLogs: [op(A, true, 2), op(OTHER, true, 3)] },
  { txs: 1, extraLogs: [op(A, false, 4)] },
  { txs: 1, extraLogs: [created(B), op(B, true, 5)] },
  { txs: 1 },
];

describe.skipIf(!TEST_URL)("the post-quantum accounts and operations", () => {
  checkRequired();

  it("counts the accounts the factory made and the operations of those accounts, from the first event of the factory", async () => {
    await inDb(async (pool) => {
      await setUp(pool, SHAPES);
      expect(await quantumOnce(pool, DEPLOYMENT)).toEqual({ blocks: 6 - 1 });
      expect(await accountsOf(pool)).toEqual([["a1".repeat(20), 2], ["a2".repeat(20), 5]]);
      // the operation before the factory's first event and the stranger's are not counted; a failed one is, with its result
      expect(await opsOf(pool)).toEqual([["a1".repeat(20), true, 3], ["a1".repeat(20), false, 4], ["a2".repeat(20), true, 5]]);
      expect(await cursor(pool)).toBe("6");
      const owner = (await pool.query("select encode(owner, 'hex') as o, encode(key_hash, 'hex') as k from pq_accounts where account = $1", [Buffer.from(A.slice(2), "hex")])).rows[0];
      expect(owner).toEqual({ o: "b1".repeat(20), k: "77".repeat(32) });
    });
  });

  it("goes on from its cursor, in batches, and counts nothing twice", async () => {
    await inDb(async (pool) => {
      await setUp(pool, SHAPES);
      const sizes: number[] = [];
      for (;;) {
        const { blocks } = await quantumOnce(pool, DEPLOYMENT, 2);
        if (blocks === 0) break;
        sizes.push(blocks);
      }
      expect(sizes).toEqual([2, 2, 1]);
      expect(await accountsOf(pool)).toHaveLength(2);
      expect(await opsOf(pool)).toHaveLength(3);
      expect(await quantumOnce(pool, DEPLOYMENT)).toEqual({ blocks: 0 });
      expect(await opsOf(pool)).toHaveLength(3);
    });
  });

  it("reads nothing while the factory has made no account, and starts at the head", async () => {
    await inDb(async (pool) => {
      await setUp(pool, [{ txs: 1, extraLogs: [op(A, true, 1)] }, { txs: 1 }, { txs: 1 }]);
      expect(await quantumOnce(pool, DEPLOYMENT)).toEqual({ blocks: 0 });
      expect(await accountsOf(pool)).toEqual([]);
      expect(await opsOf(pool)).toEqual([]);
      expect(await cursor(pool)).toBe("3");
    });
  });

  it("serves the counts, the newest of each with its transaction, and marks the account on its address", async () => {
    await inDb(async (pool) => {
      const chain = await setUp(pool, SHAPES);
      await quantumOnce(pool, DEPLOYMENT);
      const a = await createQuantumRest(query(pool)).activity(2);
      expect(a.through).toBe(6);
      expect(a.accounts.count).toBe(2);
      expect(a.accounts.items.map((x) => [x.account, x.block, x.owner])).toEqual([[B, 5, OWNER], [A, 2, OWNER]]);
      expect(a.accounts.items[0]!.txHash).toBe(chain.blocks[4]!.block.transactions[0]!.hash);
      expect(a.accounts.items[0]!.timestamp).toEqual(expect.any(Number));
      expect(a.operations).toMatchObject({ count: 3, succeeded: 2 });
      expect(a.operations.items.map((x) => [x.sender, x.success, x.block])).toEqual([[B, true, 5], [A, false, 4]]);
      expect(a.operations.items[1]).toMatchObject({ userOpHash: "0x" + "4".padStart(64, "0"), txHash: chain.blocks[3]!.block.transactions[0]!.hash });
      // the address route says so for an account the factory made, and for no other address
      for (const [addr, safe] of [[A, true], [OTHER, false]] as const) await pool.query("insert into addresses (address, first_seen_block, last_active_block) values ($1, 2, 2)", [Buffer.from(addr.slice(2), "hex")]);
      const accounts = createAccountRest(pool);
      expect((await accounts.address(A))?.quantumSafe).toBe(true);
      expect((await accounts.address(OTHER))?.quantumSafe).toBe(false);
    });
  });

  it("counts the standard accounts (the addresses that have sent a transaction) once each, in batches from the first block, and gives a count only once it has reached the newest block", async () => {
    await inDb(async (pool) => {
      await setUp(pool, SHAPES);
      const meta = async (key: string) => (await pool.query("select value from meta where key = $1", [key])).rows[0]?.value ?? null;
      const senders = Number((await pool.query("select count(distinct from_address)::int as n from transactions")).rows[0].n);
      expect(senders).toBeGreaterThan(0);
      expect(await meta("standard_accounts")).toBeNull();
      const sizes: number[] = [];
      for (;;) {
        const { blocks } = await standardOnce(pool, 4);
        if (blocks === 0) break;
        sizes.push(blocks);
        // Not ready until the pass that reaches the newest block (the cursor starts at -1).
        expect(await meta("standard_accounts_ready")).toBe(sizes.reduce((x, y) => x + y, -1) === 6 ? "1" : null);
      }
      // From the cursor -1: the first pass reads blocks 0 to 3, the next 4 to 6 (the chain's head is block 6).
      expect(sizes.reduce((x, y) => x + y, 0)).toBe(7);
      expect(await meta("standard_accounts")).toBe(String(senders));
      expect(await meta("standard_accounts_block")).toBe("6");
      // Nothing more to count, and nothing counted twice.
      expect(await standardOnce(pool)).toEqual({ blocks: 0 });
      expect(await meta("standard_accounts")).toBe(String(senders));
      const asked = await createQuantumRest(query(pool)).activity();
      expect(asked.accounts).toMatchObject({ standard: senders, standardThrough: 6 });
    });
  });

  it("counts a sender once, in the pass of its first transaction, and adds only the new senders of a later pass", async () => {
    await inDb(async (pool) => {
      await setUp(pool, SHAPES);
      const one = Buffer.from("aa".repeat(20), "hex"), two = Buffer.from("bb".repeat(20), "hex");
      await pool.query("delete from transactions");
      const add = (block: number, from: Buffer, idx: number) => pool.query(
        `insert into transactions (block_number, tx_index, hash, type, from_address, nonce, value, gas_limit, effective_gas_price, gas_used, cumulative_gas_used, status, input, log_count)
         values ($1, $2, $3, 2, $4, 0, 0, 21000, 1, 21000, 21000, 1, '\\x', 0)`,
        [block, idx, Buffer.alloc(32, block * 16 + idx), from],
      );
      await add(1, one, 0); await add(2, one, 0); await add(2, two, 1); await add(4, one, 0); await add(5, two, 0);
      await standardOnce(pool, 3);
      expect((await pool.query("select value from meta where key = 'standard_accounts'")).rows[0].value).toBe("2");
      await standardOnce(pool, 3);
      expect((await pool.query("select value from meta where key = 'standard_accounts'")).rows[0].value).toBe("2");
    });
  });

  it("forgets the standard accounts' count when a block is indexed again, and counts it again", async () => {
    await inDb(async (pool) => {
      const chain = await setUp(pool, SHAPES);
      await quantumOnce(pool, DEPLOYMENT);
      await standardOnce(pool);
      const before = (await pool.query("select value from meta where key = 'standard_accounts'")).rows[0].value;
      await reindexRange({ pool, reads: chain.reads, gateway: GATEWAY }, 2, 3);
      expect((await pool.query("select key from meta where key like 'standard_accounts%'")).rows).toEqual([]);
      await standardOnce(pool);
      expect((await pool.query("select value from meta where key = 'standard_accounts'")).rows[0].value).toBe(before);
    });
  });

  it("forgets what it counted when a block is indexed again, and counts it again", async () => {
    await inDb(async (pool) => {
      const chain = await setUp(pool, SHAPES);
      await quantumOnce(pool, DEPLOYMENT);
      await reindexRange({ pool, reads: chain.reads, gateway: GATEWAY }, 2, 3);
      expect(await accountsOf(pool)).toEqual([]);
      expect(await opsOf(pool)).toEqual([]);
      expect(await cursor(pool)).toBeNull();
      await quantumOnce(pool, DEPLOYMENT);
      expect(await accountsOf(pool)).toHaveLength(2);
      expect(await opsOf(pool)).toHaveLength(3);
    });
  });
});
