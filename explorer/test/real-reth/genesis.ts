/**
 * Makes what the estimate test needs before reth starts: a key for the caller, written to <state>/caller.key (mode 0600, made for this run), and
 * a key for the faucet, written to <state>/faucet.key (same way), and <state>/genesis.json, which is network/genesis.json plus the caller and the faucet with a balance, the contract of
 * estimate-fixture.ts and a Quantum Safe account's real code. Run by estimate.sh.
 *
 *   node test/real-reth/genesis.ts <state>
 */
import { randomBytes } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { privateKeyToAddress } from "viem/accounts";
import { ACCOUNT, ACCOUNT_CODE, BALANCE, CONTRACT, RUNTIME } from "./estimate-fixture.ts";

const state = process.argv[2];
if (!state) throw new Error("usage: node test/real-reth/genesis.ts <state folder>");
const key = randomBytes(32).toString("hex");
writeFileSync(join(state, "caller.key"), key, { mode: 0o600, flag: "wx" });
const genesis = JSON.parse(readFileSync(join(import.meta.dirname, "..", "..", "..", "network", "genesis.json"), "utf8")) as { alloc: Record<string, unknown> };
genesis.alloc[privateKeyToAddress(`0x${key}`).toLowerCase()] = { balance: BALANCE };
const faucetKey = randomBytes(32).toString("hex");
writeFileSync(join(state, "faucet.key"), faucetKey, { mode: 0o600, flag: "wx" });
genesis.alloc[privateKeyToAddress(`0x${faucetKey}`).toLowerCase()] = { balance: BALANCE };
genesis.alloc[ACCOUNT] = { balance: "0x0", nonce: "0x1", code: ACCOUNT_CODE };
genesis.alloc[CONTRACT] = { balance: "0x0", nonce: "0x1", code: RUNTIME };
writeFileSync(join(state, "genesis.json"), JSON.stringify(genesis, null, 2));
