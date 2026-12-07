import { defineConfig } from "vitest/config";

// The sandbox tests (`npm run test:snap`): the built bundle in the Snap sandbox. Slower, one file at a time.
export default defineConfig({
  resolve: { dedupe: ["@noble/post-quantum", "@scure/bip39", "viem"] },
  test: { include: ["test/sandbox/*.sandbox.ts"], environment: "node", testTimeout: 60000, hookTimeout: 60000, fileParallelism: false },
});
