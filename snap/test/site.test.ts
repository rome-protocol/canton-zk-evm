import { expect, test } from "vitest";
// @ts-expect-error plain JavaScript module of the page
import { CHAIN, FLASK_PINNED, SNAP_ID, accountState, flaskSendSupport, formatTrome, keyringRequest, pickProvider } from "../site/lib.js";
import { CHAIN_ID, NETWORK } from "../src/config.ts";

test("formats wei as tROME", () => {
  expect(formatTrome(0n)).toBe("0");
  expect(formatTrome(1_500_000_000_000_000_000n)).toBe("1.5");
  expect(formatTrome("0xde0b6b3a7640000")).toBe("1");
  expect(formatTrome(1n)).toBe("0");
  expect(formatTrome(123_456_789_000_000_000n, 3)).toBe("0.123");
});

test("asks MetaMask to call the Snap's keyring", () => {
  expect(keyringRequest("keyring_listAccounts")).toEqual({ method: "wallet_invokeKeyring", params: { snapId: SNAP_ID, request: { method: "keyring_listAccounts" } } });
  expect(keyringRequest("keyring_createAccount", { options: { mode: "import" } }).params.request.params).toEqual({ options: { mode: "import" } });
  expect(SNAP_ID).toBe("local:http://localhost:8080");
});

test("the page and the Snap name the same chain and RPC", () => {
  expect(parseInt(CHAIN.chainId, 16)).toBe(CHAIN_ID);
  expect(CHAIN.rpcUrls[0]).toBe(NETWORK.rpc);
});

test("says plainly that the account needs tROME for gas", () => {
  expect(accountState({ balance: 0n, hasCode: false })).toMatch(/Needs tROME for gas/);
  expect(accountState({ balance: 5n, hasCode: false })).toMatch(/no transaction from your own address/);
  expect(accountState({ balance: 5n, hasCode: true })).toMatch(/Ready/);
});

test("prefers Flask among the wallets that announce themselves", () => {
  const stable = { info: { rdns: "io.metamask", name: "MetaMask" }, provider: "stable" };
  const flask = { info: { rdns: "io.metamask.flask", name: "MetaMask Flask" }, provider: "flask" };
  expect(pickProvider([stable, flask], null)).toBe("flask");
  expect(pickProvider([stable], null)).toBe("stable");
  expect(pickProvider([], "window")).toBe("window");
});

// MetaMask removed UserOperationController in metamask-extension #43871 (merged 2026-11-19); v13.58.0 is the last build that routes ERC-4337 accounts to it.
test("tells which Flask builds still send UserOperations", () => {
  expect(FLASK_PINNED).toBe("13.58.0-flask.0");
  for (const v of ["MetaMask/v13.58.0-flask.0", "MetaMask/v13.58.0", "MetaMask/v13.57.2-flask.0", "MetaMask/v12.9.0"]) expect(flaskSendSupport(v)).toBe("ok");
  for (const v of ["MetaMask/v13.59.0-flask.0", "MetaMask/v13.60.0-flask.0", "MetaMask/v14.0.0", "v13.59.1"]) expect(flaskSendSupport(v)).toBe("removed");
  for (const v of ["", "Geth/1.0", undefined, null]) expect(flaskSendSupport(v)).toBe("unknown");
});
