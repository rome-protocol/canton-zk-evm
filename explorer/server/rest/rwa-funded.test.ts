/** The funded claims the backing card nets, on the pinned PostgreSQL: only the ones not yet redeemed. */
import { describe, expect, it } from "vitest";
import type { Pool } from "pg";
import { TEST_URL, checkRequired, withDatabase } from "../db/testing.ts";
import { migrate } from "../db/migrate.ts";
import { A, fakeChain } from "../rwa/fake-chain.ts";
import { createRwaRest } from "./rwa-rest.ts";

const token = A(1), GATE = A(2), WRAPPED = A(10), OTHER_WRAPPED = A(11);
const buf = (a: string) => Buffer.from(a.slice(2), "hex");
const id = (n: number) => Buffer.alloc(32, n);
const R = (n: number) => Buffer.alloc(20, n);

async function insertClaim(pool: Pool, claim: number, recipient: number, amount: number, gatewayToken: string): Promise<void> {
  await pool.query("insert into canton_funded_claims (claim_id, recipient, amount, gateway_token, funded_update_id) values ($1, $2, $3, $4, 'u')", [id(claim), R(recipient), amount, gatewayToken]);
}
let leg = 0;
async function insertLeg(pool: Pool, kind: number, claim: number, account: number, amount: number, token: string): Promise<void> {
  leg += 1;
  await pool.query("insert into gateway_legs (block_number, leg_index, tx_index, log_index, kind, leg_id, token, account, amount) values ($1, 0, 0, 0, $2, $3, $4, $5, $6)", [leg, kind, id(claim), buf(token), R(account), amount]);
}

describe.skipIf(!TEST_URL)("the funded claims of the backing card", () => {
  checkRequired();

  it("leave out a claim once a deposit of its id, recipient, amount and token has redeemed it, and nothing else", async () => {
    await withDatabase(async (pool) => {
      await migrate(pool);
      await pool.query("insert into canton_gateway_tokens (contract_id, evm_token, instrument_admin, instrument_id) values ('tok1', $1, 'admin', 'I'), ('tok2', $2, 'admin', 'J')", [buf(WRAPPED), buf(OTHER_WRAPPED)]);
      await pool.query(
        "insert into gateway_tokens (evm_token, instrument_admin, instrument_id, custody, holdings, supply, supply_block, ledger_offset, read_at) values ($1, 'admin', 'I', 0, 0, 0, 1, 1, now())", [buf(WRAPPED)],
      );
      await insertClaim(pool, 1, 1, 100, "tok1"); // redeemed below
      await insertClaim(pool, 2, 2, 50, "tok1"); // open
      await insertClaim(pool, 3, 3, 7, "tok1"); // a deposit of its id for somebody else
      await insertClaim(pool, 4, 4, 5, "tok1"); // a deposit of its id for another amount
      await insertClaim(pool, 5, 5, 3, "tok1"); // a deposit of its id in another token
      await insertClaim(pool, 6, 6, 1000, "tok2"); // another wrapped token's
      await insertClaim(pool, 7, 7, 11, "tok1"); // a payment leg of its id, not a deposit
      await insertLeg(pool, 1, 3, 9, 7, WRAPPED);
      await insertLeg(pool, 1, 4, 4, 6, WRAPPED);
      await insertLeg(pool, 1, 5, 5, 3, OTHER_WRAPPED);
      await insertLeg(pool, 3, 7, 7, 11, WRAPPED);
      const rest = createRwaRest({
        rwa: { on: true, assets: [{ token, gate: GATE, kycProvider: null, chains: [] }] }, chainName: "Ostia",
        query: async (sql, values) => (/from blocks order by number/.test(sql) ? [{ number: 100 }] : (await pool.query(sql, values)).rows),
        ostia: () => fakeChain({ [GATE]: { wrappedToken: () => WRAPPED }, [WRAPPED]: { decimals: () => 10, totalSupply: () => 0n, balanceOf: () => 0n } }),
        remote: () => async () => "0x",
      });
      expect((await rest.backing(token))!.canton!.fundedClaims).toBe("176");
      await insertLeg(pool, 1, 1, 1, 100, WRAPPED);
      expect((await rest.backing(token))!.canton!.fundedClaims).toBe("76");
    });
  });
});
