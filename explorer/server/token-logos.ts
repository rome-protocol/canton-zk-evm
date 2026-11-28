/**
 * Which token wears which logo. The files are in `public/logos/` (see its SOURCE.md); which address wears which is the `EXPLORER_TOKEN_LOGOS` setting, never the symbol: the explorer lists tokens
 * that carry the symbol of one of Rome's own and are not it, and a symbol would give them its logo. The chain's gas coin has no address: the key `native` names its logo.
 */
export const LOGO_IDS = ["cc", "eth", "sol", "ostia"] as const;
export type LogoId = (typeof LOGO_IDS)[number];

/** Where a logo is served from: this site, so the page loads it with no other host. */
export const logoPath = (id: LogoId): string => `/logos/${id}.png`;

/** `tokens` is the lowercase address to the logo's path; `coin` the gas coin's logo path, or null. */
export interface TokenLogos { tokens: Readonly<Record<string, string>>; coin: string | null }

const ADDRESS = /^0x[0-9a-f]{40}$/;
const isLogo = (v: unknown): v is LogoId => typeof v === "string" && (LOGO_IDS as readonly string[]).includes(v);

/**
 * Reads the setting: a JSON object of lowercase address (or `native`) to one of the logo ids. A setting that is not that is logged and ignored, an entry that is not an address (or `native`) with a known
 * logo id is logged and left out, and the server starts either way: a logo is never a reason for the explorer not to run. Unset or empty is no logos.
 */
export function parseTokenLogos(raw: string | undefined, log: (message: string) => void = console.error): TokenLogos {
  const none: TokenLogos = { tokens: {}, coin: null };
  const text = (raw ?? "").trim();
  if (text === "") return none;
  let value: unknown;
  try { value = JSON.parse(text); } catch { log("EXPLORER_TOKEN_LOGOS is not JSON: no token logos are shown"); return none; }
  if (value === null || typeof value !== "object" || Array.isArray(value)) { log("EXPLORER_TOKEN_LOGOS must be a JSON object of address to logo: no token logos are shown"); return none; }
  const tokens: Record<string, string> = {};
  let coin: string | null = null;
  for (const [key, id] of Object.entries(value)) {
    const k = key.trim().toLowerCase();
    if (!isLogo(id)) { log(`EXPLORER_TOKEN_LOGOS: "${key.slice(0, 60)}" names no known logo (one of ${LOGO_IDS.join(", ")}): left out`); continue; }
    if (k === "native") coin = logoPath(id);
    else if (ADDRESS.test(k)) tokens[k] = logoPath(id);
    else log(`EXPLORER_TOKEN_LOGOS: "${key.slice(0, 60)}" is not a 0x address or native: left out`);
  }
  return { tokens, coin };
}
