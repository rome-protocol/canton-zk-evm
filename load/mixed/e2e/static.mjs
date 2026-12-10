// The explorer's own reader and static rules on every transaction check.mjs sent (see mldsa-e2e.sh): each must decode, break no static rule and have the hash and sender it was sent with.
//   node load/mixed/e2e/static.mjs FRAMES_NDJSON     (run in a checkout whose explorer has its packages: npm ci --omit=dev in explorer/)
import { readFileSync } from "node:fs";
import { decodeFrameTx, staticCheck, txHash } from "../../../explorer/server/frame-tx.ts";

const rows = readFileSync(process.argv[2], "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
let bad = 0;
for (const r of rows) {
  const tx = decodeFrameTx(Uint8Array.from(Buffer.from(r.raw.slice(2), "hex")));
  const why = staticCheck(tx) ?? (txHash(tx) !== r.hash ? "hash differs" : null) ?? (tx.sender !== r.from.toLowerCase() ? "sender differs" : null);
  if (why) { bad++; console.log("FAIL", r.kind, r.hash, why); }
}
console.log(`explorer static check: ${rows.length - bad} of ${rows.length} accepted`);
process.exit(bad ? 1 : 0);
