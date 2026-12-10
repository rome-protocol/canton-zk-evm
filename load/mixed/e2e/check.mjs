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

// the node's pool holds one pending frame transaction per sender: each round sends one from every account, then waits for those receipts
const sent = [], receipt = async (hash) => { for (let i = 0; i < 120; i++) { const r = await rpc("eth_getTransactionReceipt", [hash]); if (r) return r; await sleep(1000); } return null; };
const receipts = new Map();
for (let round = 0; round * (keys.length / KINDS.length) < SENDS; round++) {
  const batch = [];
  for (const key of keys) {
    const kind = key.kind, count = sent.filter((s) => s.kind === kind).length;
    if (count >= SENDS) continue;
    const from = accountOf(state.mldsa.factory, key), nonce = nonces.get(key.name);
    nonces.set(key.name, nonce + 1);
    const s = frameSend({ chainId: cfg.chainId, nonce, key, from, to: to[count % to.length], value: 1n, fees: fees.fees(), proofLimit: M.mldsa.proofLimit[kind] });
    await rpc("eth_sendRawTransaction", [s.raw]);
    sent.push({ kind, hash: s.hash, raw: s.raw, from });
    batch.push(s.hash);
  }
  for (const h of batch) receipts.set(h, await receipt(h));
  log(`round ${round + 1}: ${batch.length} sends accepted and in a block`);
}
writeFileSync(`${RUN}/frames.ndjson`, sent.map((s) => JSON.stringify(s)).join("\n") + "\n");

let bad = 0;
for (const s of sent) {
  const r = receipts.get(s.hash);
  const frames = (r?.frameReceipts ?? []).map((f) => Number(f.status));
  const ok = r && Number(r.status) === 1 && frames.length === 3 && frames.every((x) => x === 1) && r.payer?.toLowerCase() === s.from.toLowerCase();
  if (!ok) { bad++; log("FAIL", s.kind, s.hash, JSON.stringify(r)?.slice(0, 300)); } else s.gasUsed = Number(r.gasUsed);
}
for (const kind of KINDS) { const g = sent.filter((s) => s.kind === kind && s.gasUsed).map((s) => s.gasUsed); log(`${kind}: ${g.length} of ${SENDS} receipts succeeded, gas used ${Math.min(...g)}..${Math.max(...g)}`); }
const recipients = await Promise.all(to.map((a) => rpc("eth_getBalance", [a, "latest"])));
log(`recipients hold ${recipients.map((b) => BigInt(b)).reduce((a, b) => a + b, 0n)} wei in all; expected ${BigInt(SENDS * KINDS.length)}`);
process.exit(bad ? 1 : 0);
