// The companion page's small pure helpers (tested in test/site.test.ts).
export const SNAP_ID = "local:http://localhost:8080";
export const CHAIN = {
  chainId: "0xbc035",
  chainName: "Ostia TestNet",
  rpcUrls: ["https://ostia.testnet.romeprotocol.xyz/rpc"],
  blockExplorerUrls: ["https://ostia.testnet.romeprotocol.xyz"],
  nativeCurrency: { name: "tROME", symbol: "tROME", decimals: 18 },
};
export const FAUCET_URL = "https://ostia.testnet.romeprotocol.xyz";

/** wei (a bigint or a hex string) as tROME with at most `places` decimals, trailing zeros cut. */
export function formatTrome(wei, places = 6) {
  const v = typeof wei === "bigint" ? wei : BigInt(wei);
  const base = 10n ** 18n;
  const whole = v / base;
  const frac = (v % base).toString().padStart(18, "0").slice(0, places).replace(/0+$/, "");
  return frac ? `${whole}.${frac}` : `${whole}`;
}

/** The JSON-RPC request the page sends MetaMask to call the Snap's keyring (wallet_invokeKeyring). */
export const keyringRequest = (method, params) => ({ method: "wallet_invokeKeyring", params: { snapId: SNAP_ID, request: params === undefined ? { method } : { method, params } } });

/** One plain sentence for an account's state. */
export function accountState({ balance, hasCode }) {
  if (balance === 0n) return "Needs tROME for gas: send some to this address (faucet below). The account is created on the chain by its first operation.";
  return hasCode ? "Ready: it holds tROME and exists on the chain." : "Funded. The account is created on the chain by its first operation (no transaction from your own address).";
}

/** Prefer MetaMask Flask when several wallets announce themselves (EIP-6963). */
export function pickProvider(announced, fallback) {
  const flask = announced.find((a) => a?.info?.rdns === "io.metamask.flask");
  return (flask ?? announced.find((a) => /metamask/i.test(a?.info?.name ?? "")))?.provider ?? fallback ?? null;
}

/** The Flask build the send path is tested on: the last one that routes ERC-4337 accounts to MetaMask's UserOperationController. */
export const FLASK_PINNED = "13.58.0-flask.0";

/** "ok" up to Flask 13.58, "removed" from 13.59 (metamask-extension #43871 removed the UserOperationController), "unknown" when the version string has no number. `clientVersion` is web3_clientVersion. */
export function flaskSendSupport(clientVersion) {
  const m = /(\d+)\.(\d+)\.\d+/.exec(typeof clientVersion === "string" ? clientVersion : "");
  if (!m) return "unknown";
  const major = Number(m[1]), minor = Number(m[2]);
  return major > 13 || (major === 13 && minor >= 59) ? "removed" : "ok";
}
