// The fee fields of a load transaction.
// The tip is the one the chain quotes (eth_maxPriorityFeePerGas): a node refuses a lower tip, and under load the quote rises.
// The max fee is twice the latest base fee plus the tip, so it still covers the base fee if it rises while the transaction waits.
// LOAD_TIP_WEI (a whole number of wei) replaces the chain's quote.
const FALLBACK_BASE_FEE = 1_000_000_000n; // used only until the first successful read
const FALLBACK_TIP = 1_000_000_000n;
export const TIP_REFRESH_MS = 60_000;

export function fees(baseFee, tip) {
  return { maxPriorityFeePerGas: tip, maxFeePerGas: baseFee * 2n + tip };
}

/** The LOAD_TIP_WEI value: a whole number of wei, or undefined when it is not set. Anything else is an error. */
export function parseTipOverride(text) {
  if (text === undefined || text === "") return undefined;
  if (!/^[0-9]+$/.test(String(text).trim())) throw new Error(`LOAD_TIP_WEI must be a whole number of wei, got "${text}"`);
  return BigInt(String(text).trim());
}

/**
 * Keeps the base fee and the tip current. `rpc(method, params)` is the chain call. The base fee is read on every refresh; the tip at most every
 * `tipRefreshMs` (never, when `override` is set). A read that fails keeps the last value.
 */
export function createFeeSource({ rpc, override, now = Date.now, tipRefreshMs = TIP_REFRESH_MS }) {
  let baseFee = FALLBACK_BASE_FEE;
  let tip = override ?? FALLBACK_TIP;
  let tipAt = override === undefined ? -Infinity : now();
  return {
    async refresh() {
      try {
        const b = await rpc("eth_getBlockByNumber", ["latest", false]);
        if (b?.baseFeePerGas != null) baseFee = BigInt(b.baseFeePerGas);
      } catch {}
      if (override === undefined && now() - tipAt >= tipRefreshMs) {
        try { tip = BigInt(await rpc("eth_maxPriorityFeePerGas")); tipAt = now(); } catch {}
      }
    },
    fees: () => fees(baseFee, tip),
    /** What one unit of gas costs now, for the books of a wallet's balance. */
    price: () => baseFee + tip,
    state: () => ({ baseFee, tip }),
  };
}
