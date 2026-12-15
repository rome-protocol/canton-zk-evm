// The install page's small pure helpers (tested in test/site.test.ts).
export const SNAP_ID = "npm:ostia-pq-snap";
export const CHAIN = {
  chainId: "0xbc035",
  chainName: "Ostia TestNet",
  rpcUrls: ["https://ostia.testnet.romeprotocol.xyz/rpc"],
  blockExplorerUrls: ["https://ostia.testnet.romeprotocol.xyz"],
  nativeCurrency: { name: "tROME", symbol: "tROME", decimals: 18 },
};

/** The Snap to install: the one on npm, or (for a developer running `npm run serve`) a local one given as ?snap=local:http://localhost:8080. Nothing else is accepted. */
export function snapIdFromQuery(search) {
  const wanted = new URLSearchParams(search).get("snap");
  return wanted && /^local:http:\/\/localhost:\d{2,5}$/.test(wanted) ? wanted : SNAP_ID;
}

/** The params of wallet_requestSnaps. MetaMask takes the highest npm version in the range, so the npm Snap stays on ^0.3.0 (open permissions only) until MetaMask allowlists 0.4.0; a local Snap carries no range. */
export const snapRequest = (id) => ({ [id]: id === SNAP_ID ? { version: "^0.3.0" } : {} });

/** Prefer MetaMask among the wallets that announce themselves (EIP-6963). */
export function pickProvider(announced, fallback) {
  const mm = announced.find((a) => a?.info?.rdns === "io.metamask") ?? announced.find((a) => /metamask/i.test(a?.info?.name ?? ""));
  return mm?.provider ?? fallback ?? null;
}

/** The Snap in the answer of wallet_getSnaps, or null. */
export const findSnap = (snaps, id) => Object.values(snaps ?? {}).find((s) => s?.id === id) ?? null;
