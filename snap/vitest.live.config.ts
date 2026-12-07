import { defineConfig } from "vitest/config";

// The read-only live check against the public RPC (`LIVE=1 npm run live-check`). Not part of the tests CI runs.
export default defineConfig({
  resolve: { dedupe: ["@noble/post-quantum", "@scure/bip39", "viem"] },
  test: { include: ["test/live/*.live.ts"], environment: "node", testTimeout: 120000 },
});
