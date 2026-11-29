/**
 * The ERC-3643 view's settings: `EXPLORER_RWA` (1 turns the view, the backing card and the ERC-3643 mark on; off by default) and `EXPLORER_RWA_ASSETS`, a JSON list of the
 * assets the view covers. A wrong setting stops the server at start, naming it; with the switch off the list is not read.
 */
export class RwaSettingError extends Error {}

/** Another chain the issuer's token lives on: where to read it, its token and its remote gate, and the route ids on each side of the gate-to-gate messages. */
export interface RwaChain { name: string; rpcUrl: string; token: string; gate: string; gateRoute: number; remoteRoute: number }
/** The KYC provider's name and the link where a holder starts its check; the link is optional. */
export interface RwaProvider { name: string; url: string | null }
/** An asset: the issuer's ERC-3643 token on this chain, its issuer gate, the provider its holders are approved by, and the chains it was sent to. */
export interface RwaAsset { token: string; gate: string; kycProvider: RwaProvider | null; chains: RwaChain[] }
export interface RwaConfig { on: boolean; assets: RwaAsset[] }

const ADDRESS = /^0x[0-9a-fA-F]{40}$/;
const NAME_MAX = 60;
const object = (v: unknown, at: string): Record<string, unknown> => {
  if (v === null || typeof v !== "object" || Array.isArray(v)) throw new RwaSettingError(`EXPLORER_RWA_ASSETS: ${at} must be an object`);
  return v as Record<string, unknown>;
};
const only = (o: Record<string, unknown>, allowed: readonly string[], at: string): void => {
  for (const k of Object.keys(o)) if (!allowed.includes(k)) throw new RwaSettingError(`EXPLORER_RWA_ASSETS: ${at} has a field it does not know, "${k.slice(0, 40)}"`);
};
const address = (v: unknown, at: string): string => {
  if (typeof v !== "string" || !ADDRESS.test(v)) throw new RwaSettingError(`EXPLORER_RWA_ASSETS: ${at} must be a 0x address`);
  return v.toLowerCase();
};
const name = (v: unknown, at: string): string => {
  if (typeof v !== "string" || v.trim() === "" || v.trim().length > NAME_MAX) throw new RwaSettingError(`EXPLORER_RWA_ASSETS: ${at} must be a name of 1 to ${NAME_MAX} characters`);
  return v.trim();
};
const route = (v: unknown, at: string): number => {
  if (typeof v !== "number" || !Number.isSafeInteger(v) || v < 1) throw new RwaSettingError(`EXPLORER_RWA_ASSETS: ${at} must be a whole number above 0`);
  return v;
};
const link = (v: unknown, at: string, schemes: readonly string[]): string => {
  try {
    const u = new URL(String(v));
    if (!schemes.includes(u.protocol) || u.username || u.password) throw new Error();
    return u.toString().replace(/\/+$/, "");
  } catch {
    throw new RwaSettingError(`EXPLORER_RWA_ASSETS: ${at} must be an ${schemes.map((s) => s.slice(0, -1)).join(" or ")} address with no login in it`);
  }
};

function provider(v: unknown, at: string): RwaProvider {
  const o = object(v, at);
  only(o, ["name", "url"], at);
  return { name: name(o.name, `${at}.name`), url: o.url === undefined || o.url === null ? null : link(o.url, `${at}.url`, ["https:"]) };
}

function chain(v: unknown, at: string): RwaChain {
  const o = object(v, at);
  only(o, ["name", "rpcUrl", "token", "gate", "gateRoute", "remoteRoute"], at);
  return {
    name: name(o.name, `${at}.name`), rpcUrl: link(o.rpcUrl, `${at}.rpcUrl`, ["https:", "http:"]), token: address(o.token, `${at}.token`), gate: address(o.gate, `${at}.gate`),
    gateRoute: route(o.gateRoute, `${at}.gateRoute`), remoteRoute: route(o.remoteRoute, `${at}.remoteRoute`),
  };
}

function asset(v: unknown, i: number): RwaAsset {
  const at = `entry ${i + 1}`, o = object(v, at);
  only(o, ["token", "gate", "kycProvider", "chains"], at);
  const chains = o.chains === undefined ? [] : Array.isArray(o.chains) ? o.chains : (() => { throw new RwaSettingError(`EXPLORER_RWA_ASSETS: ${at}.chains must be a list`); })();
  return {
    token: address(o.token, `${at}.token`), gate: address(o.gate, `${at}.gate`),
    kycProvider: o.kycProvider === undefined || o.kycProvider === null ? null : provider(o.kycProvider, `${at}.kycProvider`),
    chains: chains.map((c, j) => chain(c, `${at}.chains[${j + 1}]`)),
  };
}

/** Reads the two settings. The switch is 1 or 0 (unset is 0); with it off the list is never read. */
export function parseRwa(env: Record<string, string | undefined>): RwaConfig {
  const raw = env.EXPLORER_RWA;
  if (raw === undefined || raw === "" || raw === "0") return { on: false, assets: [] };
  if (raw !== "1") throw new RwaSettingError(`EXPLORER_RWA must be 1 or 0, not "${raw}"`);
  const text = (env.EXPLORER_RWA_ASSETS ?? "").trim();
  if (text === "") return { on: true, assets: [] };
  let list: unknown;
  try { list = JSON.parse(text); } catch { throw new RwaSettingError("EXPLORER_RWA_ASSETS is not JSON"); }
  if (!Array.isArray(list)) throw new RwaSettingError("EXPLORER_RWA_ASSETS must be a JSON list of assets");
  const assets = list.map(asset);
  const seen = new Set<string>();
  for (const a of assets) {
    if (seen.has(a.token)) throw new RwaSettingError(`EXPLORER_RWA_ASSETS names the token ${a.token} twice`);
    seen.add(a.token);
  }
  return { on: true, assets };
}
