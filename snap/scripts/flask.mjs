// Builds the Flask version of the Snap into .flask (git-ignored): the same bundle, and the manifest of snap.manifest.json with one permission added, endowment:rpc for the Swap page's origin and no other.
// Regular MetaMask refuses a Snap that asks for that permission until MetaMask allowlists it, so the npm package 0.3.0 did not carry it, and 0.4.0 carries it for regular MetaMask once MetaMask allowlists it; Flask installs this build from a local address now.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const root = join(import.meta.dirname, "..");
const out = join(root, ".flask");
const manifest = JSON.parse(readFileSync(join(root, "snap.manifest.json"), "utf8"));
manifest.initialPermissions["endowment:rpc"] = { allowedOrigins: ["https://swap.ostia.testnet.romeprotocol.xyz"] };

mkdirSync(join(out, "images"), { recursive: true });
writeFileSync(join(out, "snap.manifest.json"), `${JSON.stringify(manifest, null, 2)}\n`);
copyFileSync(join(root, "package.json"), join(out, "package.json"));
copyFileSync(join(root, "images/icon.svg"), join(out, "images/icon.svg"));
execFileSync("npx", ["mm-snap", "build", "--config", "snap.flask.config.ts"], { cwd: root, stdio: "inherit" });
