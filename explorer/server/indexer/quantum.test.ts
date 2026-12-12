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
import { frameOnce, quantumOnce } from "./quantum.ts";
import { standardOnce } from "./standard-accounts.ts";
import { REINDEX_KEY, reindexRange } from "./reindex.ts";

const FACTORY = "0x" + "f1".repeat(20), ENTRY = "0x" + "e1".repeat(20), VALIDATOR = "0x" + "c1".repeat(20);
const A = "0x" + "a1".repeat(20), B = "0x" + "a2".repeat(20), OTHER = "0x" + "a3".repeat(20), OWNER = "0x" + "b1".repeat(20);
const DEPLOYMENT: QuantumDeployment = {
  entryPoint: ENTRY, factory: FACTORY, validator: VALIDATOR, bundlerUrl: "https://bundler.example/", docsUrl: "https://docs.example/", makeUrl: "https://swap.example/",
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

async function setUp(pool: Pool, shapes: BlockShape[], more: Partial<Parameters<typeof createIndexer>[0]> = {}) {
  await migrate(pool);
  const chain = makeChain(shapes);
  chain.reads.rethHead = shapes.length;
  chain.ledger.ledgerHead = shapes.length;
  const indexer = createIndexer({ pool, reads: chain.reads, ledger: chain.ledger, pins: PINS, chainId: CHAIN_ID, gateway: GATEWAY, derive: "inline", ...more });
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

/** Block 1 has a valid ML-DSA-65 frame transaction, block 2 a valid ML-DSA-87 one and a failed ML-DSA-65 one, block 3 a proof frame to a contract (no ML-DSA verifier) and a valid ML-DSA-65 proof over an explicit message, not the transaction's own hash, block 4 only an ordinary transaction. Each block also has one ordinary transaction first. */
const FRAMES: BlockShape[] = [
  { txs: 1, frameVariants: ["claim65"] },
  { txs: 1, frameVariants: ["claim87", "claim65-failed"] },
  { txs: 1, frameVariants: ["claim65-contract", "claim65-explicit"] },
  { txs: 1 },
];
const S65 = "11".repeat(20), S87 = "22".repeat(20), SCONTRACT = "33".repeat(20), SFAILED = "44".repeat(20), SEXPLICIT = "55".repeat(20);
const framesOf = async (pool: Pool) => (await pool.query("select block_number::int as b, tx_index::int as i, encode(sender, 'hex') as s, scheme from pq_frame_txs order by block_number, tx_index")).rows.map((r) => [r.b, r.i, r.s, r.scheme]);
const frameCursor = async (pool: Pool) => (await pool.query("select value from meta where key = 'frame_block'")).rows[0]?.value ?? null;

describe.skipIf(!TEST_URL)("the ML-DSA frame transactions", () => {
  checkRequired();

  it("records exactly the successful frame transactions that carry an ML-DSA proof frame over their own hash, with the sender and the scheme, and not a failed one, one with no ML-DSA proof, or one whose proof is over another message", async () => {
    await inDb(async (pool) => {
      await setUp(pool, FRAMES);
      expect(await frameOnce(pool)).toEqual({ blocks: 4 + 1 });
      expect(await framesOf(pool)).toEqual([[1, 1, S65, "ML-DSA-65"], [2, 1, S87, "ML-DSA-87"]]);
      expect(await frameCursor(pool)).toBe("4");
      // the failed transaction and the one with a proof frame to a contract are on the chain, as frame transactions
      expect((await pool.query("select encode(from_address, 'hex') as s from transactions where type = 6 order by block_number, tx_index")).rows.map((r) => r.s)).toEqual([S65, S87, SFAILED, SCONTRACT, SEXPLICIT]);
    });
  });

  it("is recorded by the running indexer itself, on its post-quantum timer, from the chain's frame transactions", async () => {
    await inDb(async (pool) => {
      await setUp(pool, FRAMES, { quantum: DEPLOYMENT, quantumMs: 50, pollMs: 20 });
      const halt = opened.at(-1)!.start();
      try {
        for (let i = 0; i < 100 && !(await framesOf(pool)).length; i++) await new Promise((ok) => setTimeout(ok, 50));
        expect(await framesOf(pool)).toEqual([[1, 1, S65, "ML-DSA-65"], [2, 1, S87, "ML-DSA-87"]]);
      } finally {
        await halt();
      }
    });
  });

  it("goes on from its cursor, in batches, and records nothing twice", async () => {
    await inDb(async (pool) => {
      await setUp(pool, FRAMES);
      const sizes: number[] = [];
      for (;;) {
        const { blocks } = await frameOnce(pool, 2);
        if (blocks === 0) break;
        sizes.push(blocks);
      }
      expect(sizes).toEqual([2, 2, 1]);
      expect(await framesOf(pool)).toHaveLength(2);
      expect(await frameOnce(pool)).toEqual({ blocks: 0 });
      expect(await framesOf(pool)).toHaveLength(2);
    });
  });

  it("records nothing while a reindex holds the index, and records the frame transactions once the reindex lets go", async () => {
    await inDb(async (pool) => {
      await setUp(pool, FRAMES);
      const reindexing = await pool.connect();
      try {
        await reindexing.query("select pg_advisory_lock($1)", [REINDEX_KEY]);
        expect(await frameOnce(pool)).toEqual({ blocks: 0 });
        expect(await framesOf(pool)).toEqual([]);
        expect(await frameCursor(pool)).toBeNull();
      } finally {
        await reindexing.query("select pg_advisory_unlock($1)", [REINDEX_KEY]);
        reindexing.release();
      }
      expect(await frameOnce(pool)).toEqual({ blocks: 4 + 1 });
      expect(await framesOf(pool)).toEqual([[1, 1, S65, "ML-DSA-65"], [2, 1, S87, "ML-DSA-87"]]);
      expect(await frameCursor(pool)).toBe("4");
    });
  });

  it("forgets what it recorded when a block is indexed again, and records it again", async () => {
    await inDb(async (pool) => {
      const chain = await setUp(pool, FRAMES);
      await frameOnce(pool);
      await reindexRange({ pool, reads: chain.reads, gateway: GATEWAY }, 2, 3);
      expect(await framesOf(pool)).toEqual([]);
      expect(await frameCursor(pool)).toBeNull();
      await frameOnce(pool);
      expect(await framesOf(pool)).toHaveLength(2);
    });
  });

  it("leaves the sender of a frame transaction out of the standard accounts, which count the senders of every other transaction", async () => {
    await inDb(async (pool) => {
      await setUp(pool, FRAMES);
      const ordinary = Number((await pool.query("select count(distinct from_address)::int as n from transactions where type <> 6")).rows[0].n);
      const everyone = Number((await pool.query("select count(distinct from_address)::int as n from transactions")).rows[0].n);
      expect(everyone).toBe(ordinary + 5);
      while ((await standardOnce(pool, 3)).blocks > 0) { /* the next batch */ }
      expect((await pool.query("select value from meta where key = 'standard_accounts'")).rows[0].value).toBe(String(ordinary));
    });
  });

  it("counts an address that sends a frame transaction in one block and an ordinary transaction in a later block once, as a standard account, in the pass of the ordinary one", async () => {
    await inDb(async (pool) => {
      await setUp(pool, [{ txs: 1, frameVariants: ["claim65"] }, { txs: 1, hot: "0x" + S65 }]);
      const count = async () => Number((await pool.query("select value from meta where key = 'standard_accounts'")).rows[0].value);
      const ordinary = Number((await pool.query("select count(distinct from_address)::int as n from transactions where type <> 6")).rows[0].n);
      expect((await pool.query("select count(*)::int as n from transactions where type = 6 and from_address = $1", [Buffer.from(S65, "hex")])).rows[0].n).toBe(1);
      expect((await pool.query("select count(*)::int as n from transactions where type <> 6 and from_address = $1 and block_number = 2", [Buffer.from(S65, "hex")])).rows[0].n).toBe(1);
      // one block in each pass of the count, so the frame transaction (block 1) is in an earlier pass than the ordinary one (block 2)
      await standardOnce(pool, 2);
      expect(await count()).toBe(1);
      await standardOnce(pool, 1);
      expect(await count()).toBe(2);
      expect(ordinary).toBe(2);
    });
  });

  it("gives the frame accounts, their first transaction, the frame transactions, and the total and the share of quantum-safe accounts, each address once", async () => {
    await inDb(async (pool) => {
      const chain = await setUp(pool, FRAMES);
      await frameOnce(pool);
      while ((await standardOnce(pool)).blocks > 0) { /* the next batch */ }
      // a second frame transaction of the first account would not make a second account; an account of the factory that is also a frame sender is counted once, and another is a second
      await pool.query("insert into pq_frame_txs (block_number, tx_index, sender, scheme) values (4, 5, $1, 'ML-DSA-65')", [Buffer.from(S65, "hex")]);
      for (const [account, block] of [[S65, 1], [A, 2]] as const) await pool.query("insert into pq_accounts (account, owner, key_hash, block_number, tx_index, log_index) values ($1, $2, $3, $4, 0, 0)", [Buffer.from(account.replace("0x", ""), "hex"), Buffer.from(OWNER.slice(2), "hex"), Buffer.alloc(32), block]);
      const standard = Number((await pool.query("select value from meta where key = 'standard_accounts'")).rows[0].value);
      const a = await createQuantumRest(query(pool)).activity(1);
      expect(a.frames).toEqual({
        accounts: { count: 2, items: [{ account: "0x" + S87, scheme: "ML-DSA-87", block: 2, txHash: chain.blocks[1]!.block.transactions[1]!.hash }] },
        transactions: { count: 3 },
      });
      expect(a.accounts).toMatchObject({ count: 2, total: 3, standard });
      expect(a.accounts.quantumShare).toBe(3 / (3 + standard));
      const both = await createQuantumRest(query(pool)).activity();
      expect(both.frames.accounts.items.map((x) => [x.account, x.scheme, x.block])).toEqual([["0x" + S87, "ML-DSA-87", 2], ["0x" + S65, "ML-DSA-65", 1]]);
      expect(both.frames.accounts.items[1]!.txHash).toBe(chain.blocks[0]!.block.transactions[1]!.hash);
    });
  });
});
