import { readFileSync, readdirSync } from "node:fs";
import { describe, expect, it } from "vitest";

const read = (rel: string) => readFileSync(new URL(rel, import.meta.url), "utf8");
const manifest = JSON.parse(read("../snap.manifest.json")) as { version: string; initialPermissions: Record<string, unknown>; platformVersion: string; source: { location: { npm: { packageName: string; filePath: string; iconPath: string } } } };
const pkg = JSON.parse(read("../package.json")) as { name: string; version: string; private?: boolean; files: string[]; dependencies: Record<string, string>; scripts: Record<string, string>; publishConfig?: { access?: string } };

// MetaMask lets a Snap install from npm on regular MetaMask, with no allowlisting, only if every permission is in this list (ALLOWED_PERMISSIONS of @metamask/snaps-controllers, checked at MetaMask v13.60.0).
const ALLOWED = ["endowment:ethereum-provider", "endowment:cronjob", "endowment:page-home", "endowment:lifecycle-hooks", "snap_dialog", "snap_manageState", "snap_notify", "snap_getLocale", "tx-insight", "signature-insight"];
const PROTECTED = ["endowment:rpc", "endowment:keyring", "snap_manageAccounts", "snap_getEntropy", "endowment:network-access"];

describe("the manifest", () => {
  it("asks only for permissions a Snap may have on regular MetaMask without allowlisting, and for endowment:rpc, which MetaMask allowlists", () => {
    for (const p of Object.keys(manifest.initialPermissions)) expect([...ALLOWED, "endowment:rpc"], p).toContain(p);
  });
  it("asks for no other protected permission, so no audit is required", () => {
    for (const p of PROTECTED.filter((x) => x !== "endowment:rpc")) expect(Object.keys(manifest.initialPermissions)).not.toContain(p);
  });
  it("asks for the provider, the home page, windows, state, notifications and the Swap page's RPC, which the Snap uses", () => {
    expect(Object.keys(manifest.initialPermissions).sort()).toEqual(["endowment:ethereum-provider", "endowment:page-home", "endowment:rpc", "snap_dialog", "snap_manageState", "snap_notify"]);
  });
  it("lets only the Swap page's origin call the Snap: no dapps, no snaps", () => {
    expect(manifest.initialPermissions["endowment:rpc"]).toEqual({ allowedOrigins: ["https://swap.ostia.testnet.romeprotocol.xyz"] });
  });
  it("names the npm package and files that the package publishes", () => {
    expect(manifest.source.location.npm.packageName).toBe(pkg.name);
    expect(pkg.name).toBe("ostia-pq-snap");
    for (const f of [manifest.source.location.npm.filePath, manifest.source.location.npm.iconPath]) expect(pkg.files.some((p) => f.startsWith(p))).toBe(true);
    expect(pkg.files).toContain("snap.manifest.json");
  });
  it("has the package's version, which MetaMask requires", () => {
    expect(manifest.version).toBe(pkg.version);
    expect(pkg.version).toBe("0.4.0");
  });
  it("is built for Snaps platform 13.0.0, not newer: MetaMask 13.59 ships platform 13.0.0, and a newer platformVersion cannot install there", () => {
    expect(manifest.platformVersion).toBe("13.0.0");
    expect(pkg.dependencies["@metamask/snaps-sdk"]).toBe("13.0.0");
  });
});

describe("the package", () => {
  it("is public, and carries no keyring or network code", () => {
    expect(pkg.private).toBeUndefined();
    expect(pkg.publishConfig?.access).toBe("public");
    expect(Object.keys(pkg.dependencies)).not.toContain("@metamask/keyring-api");
    expect(Object.keys(pkg.dependencies)).not.toContain("@metamask/keyring-snap-sdk");
  });
  it("ships the bundle, the icon and the manifest only", () => {
    expect([...pkg.files].sort()).toEqual(["dist/", "images/", "snap.manifest.json"]);
  });
});

describe("the source", () => {
  const files = readdirSync(new URL("../src/", import.meta.url));
  it("never reaches for the network itself: no fetch, no XMLHttpRequest, no WebSocket in src/", () => {
    expect(files.length).toBeGreaterThan(15);
    for (const f of files) expect(read(`../src/${f}`), f).not.toMatch(/\bfetch\s*\(|XMLHttpRequest|WebSocket/);
  });
  it("has no text SES would reject in a bundle (an import expression, or 'import.')", () => {
    for (const f of files) expect(read(`../src/${f}`), f).not.toMatch(/\bimport\s*(\(|\.|\/\*|\/\/)/);
  });
  it("has no console call and no to-do comment", () => {
    for (const f of files) { expect(read(`../src/${f}`), f).not.toMatch(/\bconsole\./); expect(read(`../src/${f}`), f).not.toMatch(/\b(TODO|FIXME|XXX)\b/); }
  });
});
