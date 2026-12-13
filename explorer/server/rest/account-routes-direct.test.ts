import { describe, expect, it } from "vitest";
import { keccak256, stringToHex } from "viem";
import { runtimeOf, SCHEME, VECTORS } from "../../test/direct-account.ts";
import type { Answer } from "../api.ts";
import { accountRoutes } from "./account-routes.ts";
import { REST_FIELDS as F } from "./fields.ts";

const ADDRESS = "0x" + "ab".repeat(20);
const KEY = keccak256(stringToHex("a key"));

/** The address route over stub accounts and a stub reth: no database. Only the code of the address changes. */
async function detail(code: string): Promise<Record<string, any>> { // eslint-disable-line @typescript-eslint/no-explicit-any
  const accounts = { derivedThrough: async () => ({ head: 7, cursor: 7 }), address: async () => null } as never;
  const reth = { balanceAt: async () => 5n, code: async () => code } as never;
  const routes = accountRoutes({ accounts, reth, search: async (): Promise<Answer> => ({ status: 404, body: {} }) });
  const a = await routes(["api", "addresses", ADDRESS], new URLSearchParams())!();
  expect(a.status).toBe(200);
  return a.body as Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
}

describe("GET /api/addresses/{address} for a direct-signing account", () => {
  for (const level of Object.keys(VECTORS.levels)) {
    it(`${level}: its code makes it a quantum account that signs directly, at its level`, async () => {
      const b = await detail(runtimeOf(level, KEY));
      expect(b).toMatchObject({ quantumSafe: true, accountType: "quantum-safe", directSigning: SCHEME[level], address: ADDRESS, balance: "5", balanceBlock: 7 });
      expect(Object.keys(b).sort()).toEqual([...F.addressDetail].sort());
    });
  }

  it("leaves every other address as it was: other code, or none, says no direct signing and the same fields as before", async () => {
    for (const code of ["0x6080", "0x"]) {
      const b = await detail(code);
      expect(b, code).toMatchObject({ quantumSafe: false, accountType: null, directSigning: null, kind: "account" });
      expect(Object.keys(b).sort(), code).toEqual([...F.addressDetail].sort());
    }
  });
});
