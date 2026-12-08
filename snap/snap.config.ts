import type { SnapConfig } from "@metamask/snaps-cli";
import { resolve } from "node:path";

const config: SnapConfig = {
  input: resolve(import.meta.dirname, "src/index.tsx"),
  server: { port: 8080 },
  polyfills: false,
  // The Snap reuses ../shared/pq, which has no node_modules of its own: its imports resolve from this folder.
  customizeWebpackConfig: (config) => ({
    ...config,
    resolve: { ...config.resolve, modules: ["node_modules", resolve(import.meta.dirname, "node_modules")] },
  }),
};

export default config;
