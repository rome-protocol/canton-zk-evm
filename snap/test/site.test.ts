import { expect, test } from "vitest";
// @ts-expect-error plain JavaScript module of the page
import { CHAIN, SNAP_ID, findSnap, pickProvider, snapIdFromQuery, snapRequest } from "../site/lib.js";
import { CHAIN_ID, CHAIN_ID_HEX, NETWORK } from "../src/config.ts";
import { readFileSync } from "node:fs";

test("the page installs the npm Snap, and names the same chain and RPC as the Snap", () => {
  const pkg = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8")) as { name: string };
  expect(SNAP_ID).toBe(`npm:${pkg.name}`);
  expect(CHAIN.chainId).toBe(CHAIN_ID_HEX);
  expect(parseInt(CHAIN.chainId, 16)).toBe(CHAIN_ID);
  expect(CHAIN.rpcUrls[0]).toBe(NETWORK.rpc);
  expect(CHAIN.blockExplorerUrls[0]).toBe(NETWORK.explorer);
  expect(CHAIN.nativeCurrency.symbol).toBe("tROME");
});

test("a developer can point the page at a local Snap, and at nothing else", () => {
  expect(snapIdFromQuery("")).toBe(SNAP_ID);
  expect(snapIdFromQuery("?snap=local:http://localhost:8080")).toBe("local:http://localhost:8080");
  for (const bad of ["?snap=npm:evil-snap", "?snap=local:http://evil.example", `?snap=local:http://localhost:8080${String.fromCharCode(64)}evil.example`, "?snap=https://evil.example"]) expect(snapIdFromQuery(bad)).toBe(SNAP_ID);
});

test("the npm Snap is requested in the range ^0.3.0, which MetaMask keeps on 0.3.0 until it allowlists 0.4.0; a local Snap is requested with no range", () => {
  expect(snapRequest(SNAP_ID)).toEqual({ [SNAP_ID]: { version: "^0.3.0" } });
  expect(snapRequest("local:http://localhost:8080")).toEqual({ "local:http://localhost:8080": {} });
});

test("prefers MetaMask among the wallets that announce themselves, and finds the installed Snap", () => {
  const mm = { info: { rdns: "io.metamask", name: "MetaMask" }, provider: "mm" };
  const other = { info: { rdns: "app.other", name: "Other" }, provider: "other" };
  expect(pickProvider([other, mm], null)).toBe("mm");
  expect(pickProvider([other], "window")).toBe("window");
  expect(pickProvider([], null)).toBeNull();
  expect(findSnap({ a: { id: "npm:ostia-pq-snap", version: "0.2.0" } }, SNAP_ID)?.version).toBe("0.2.0");
  expect(findSnap({}, SNAP_ID)).toBeNull();
  expect(findSnap(undefined, SNAP_ID)).toBeNull();
});
