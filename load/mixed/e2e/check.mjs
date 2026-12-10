// Sends ML-DSA frame transactions to a scratch chain and reads every receipt (see mldsa-e2e.sh). The wallets are seeded as `load.mjs seed` seeds them and each send is the one the load makes.
//   node e2e/check.mjs address     prints the distributor's address (keys/distributor.key in RUN_DIR)
//   node e2e/check.mjs send        seeds CHECK_WALLETS (default 4) wallets of each kind, sends CHECK_SENDS (default 20) of each kind, checks every receipt, writes frames.ndjson to RUN_DIR
import { writeFileSync } from "node:fs";
import { ethers } from "ethers";
import { cfg, state, provider, distributor, log, RUN } from "../scripts/lib.mjs";
import { createFeeSource } from "../scripts/fee.mjs";
import { KINDS, accountOf, frameSend } from "../scripts/mldsa.mjs";
import { mldsaKeysOf, seedMldsa } from "../scripts/mldsa-seed.mjs";

const rpc = (m, p = []) => provider.send(m, p);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
if (process.argv[2] === "address") { console.log(distributor().address); process.exit(0); }

const M = cfg.mix, SENDS = Number(process.env.CHECK_SENDS ?? 20);
M.mldsa.walletsPerKind = Number(process.env.CHECK_WALLETS ?? 4);
await seedMldsa(distributor(), M);
const keys = Object.values(mldsaKeysOf(M));
const fees = createFeeSource({ rpc });
await fees.refresh();
const to = Array.from({ length: 3 }, () => ethers.Wallet.createRandom().address); // the recipients: other wallets of the test
const nonces = new Map(await Promise.all(keys.map(async (k) => [k.name, Number(await rpc("eth_getTransactionCount", [accountOf(state.mldsa.factory, k), "pending"]))])));

const sent = [];
for (const kind of KINDS) {
  const mine = keys.filter((k) => k.kind === kind);
  for (let i = 0; i < SENDS; i++) {
    const key = mine[i % mine.length], nonce = nonces.get(key.name);
    nonces.set(key.name, nonce + 1);
    const s = frameSend({ chainId: cfg.chainId, nonce, key, from: accountOf(state.mldsa.factory, key), to: to[i % to.length], value: 1n, fees: fees.fees(), proofLimit: M.mldsa.proofLimit[kind] });
    await rpc("eth_sendRawTransaction", [s.raw]);
    sent.push({ kind, hash: s.hash, raw: s.raw, from: accountOf(state.mldsa.factory, key) });
  }
  log(`${SENDS} ${kind} sends accepted`);
}
writeFileSync(`${RUN}/frames.ndjson`, sent.map((s) => JSON.stringify(s)).join("\n") + "\n");

let bad = 0;
for (const s of sent) {
  let r = null;
  for (let i = 0; i < 120 && !r; i++) { r = await rpc("eth_getTransactionReceipt", [s.hash]); if (!r) await sleep(1000); }
  const frames = (r?.frameReceipts ?? []).map((f) => Number(f.status));
  const ok = r && Number(r.status) === 1 && frames.length === 3 && frames.every((x) => x === 1) && r.payer?.toLowerCase() === s.from.toLowerCase();
  if (!ok) { bad++; log("FAIL", s.kind, s.hash, JSON.stringify(r)?.slice(0, 300)); } else s.gasUsed = Number(r.gasUsed);
}
for (const kind of KINDS) { const g = sent.filter((s) => s.kind === kind && s.gasUsed).map((s) => s.gasUsed); log(`${kind}: ${g.length} of ${SENDS} receipts succeeded, gas used ${Math.min(...g)}..${Math.max(...g)}`); }
const recipients = await Promise.all(to.map((a) => rpc("eth_getBalance", [a, "latest"])));
log(`recipients hold ${recipients.map((b) => BigInt(b)).reduce((a, b) => a + b, 0n)} wei in all; expected ${BigInt(SENDS * KINDS.length)}`);
process.exit(bad ? 1 : 0);
