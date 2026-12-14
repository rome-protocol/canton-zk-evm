import type { SnapConfig } from "@metamask/snaps-cli";
import base from "./snap.config.ts";

// The Flask build: the same entry, built into .flask (git-ignored) beside the manifest scripts/flask.mjs derives. `npm run build:flask` makes the folder, `npm run serve:flask` serves it on port 8081.
const config: SnapConfig = {
  ...base,
  output: { path: ".flask/dist" },
  manifest: { path: ".flask/snap.manifest.json" },
  server: { root: ".flask", port: 8081 },
};

export default config;
