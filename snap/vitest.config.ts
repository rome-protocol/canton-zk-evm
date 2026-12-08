import { defineConfig } from "vitest/config";

// Logic tests run in Node. ../shared/pq has no node_modules of its own: its imports resolve from this folder.
export default defineConfig({
  resolve: { dedupe: ["@noble/post-quantum", "@scure/bip39", "viem"] },
  test: { include: ["test/**/*.test.ts", "test/**/*.test.tsx", "../shared/pq/*.test.ts"], environment: "node" },
});
