import type { SnapConfig } from "@metamask/snaps-cli";
import { resolve } from "node:path";

// OSTIA_RPC_URL and OSTIA_BUNDLER_URL are built into the bundle: the Snap's tests set the first to their fake node; a normal build leaves both at the public addresses (src/config.ts).
const config: SnapConfig = {
  input: resolve(import.meta.dirname, "src/index.tsx"),
  server: { port: 8080 },
  polyfills: false,
  environment: {
    OSTIA_RPC_URL: process.env.OSTIA_RPC_URL ?? "",
    OSTIA_BUNDLER_URL: process.env.OSTIA_BUNDLER_URL ?? "",
  },
  // The Snap reuses ../shared/pq, which has no node_modules of its own: its imports resolve from this folder.
  customizeWebpackConfig: (config) => ({
    ...config,
    resolve: { ...config.resolve, modules: ["node_modules", resolve(import.meta.dirname, "node_modules")] },
  }),
};

export default config;
