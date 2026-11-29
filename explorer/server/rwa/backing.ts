/**
 * The backing card's sums (design 1.1 and 1.5). The issuer's token on every chain is backed by the wrapped token held in the issuer gate on Ostia, which the gateway minted against the
 * Canton lock. Each sum below must hold; one that does not is red, and one that could not be read is unknown, never red. All amounts are in the token's own units except the Canton ones
 * (10 decimals) and the wrapped token's (its own decimals).
 */
import { CUSTODY_DECIMALS } from "../rest/chain-rest.ts";

/** The cap a chain's token has: the module bound to its compliance with a feed, the feed's channels and its answer. Null fields: not bound, or not read. */
export interface CapRead { module: string | null; feed: string | null; channels: string[] | null; answer: bigint | null }
/** What a gate counted on one of its routes: sent out and received in, in the token's units. */
export interface RouteRead { out: bigint; in: bigint }
/** One channel of the token into a chain: the issuer gate or a remote gate, or one of the issuer's CCIP pools, with what it says came in net of what went out (null if it could not be read). */
export interface Channel { address: string; kind: "gate" | "pool"; net: bigint | null }
/**
 * One chain's reads: the token's supply, the channels the chain is listed with, the cap, and the gate's routes by id (null with no gate). `error` is why the chain could not be read.
 */
export interface ChainRead {
  name: string; ostia: boolean;
  decimals: number | null; supply: bigint | null; channels: Channel[]; cap: CapRead | null; routes: Record<number, RouteRead> | null; error: string | null;
}
/** A route between the Ostia gate (`gateRoute`) and a chain's remote gate (`remoteRoute`). */
export interface Link { chain: string; gateRoute: number; remoteRoute: number }
export interface BackingInput {
  /** The gateway's lock on Canton (10 decimals), what is in transit on Canton (receipts not claimed, payouts not paid, funded claims not redeemed), and the wrapped token's supply read at the same block as the lock. */
  canton: { custody: bigint; openReceipts: bigint; openPayouts: bigint; fundedClaims: bigint; supply: bigint | null } | null;
  /** The wrapped token, with its decimals, its supply and what the issuer gate holds of it, at the newest final block. */
  wrapped: { decimals: number; totalSupply: bigint; inGate: bigint } | null;
  /** Ostia first, then the other chains. */
  chains: ChainRead[];
  links: Link[];
}
export interface Check { id: string; ok: boolean | null; text: string }
export interface Backing {
  status: "ok" | "red" | "unknown";
  checks: Check[];
  /** The Canton lock net of what is in transit, in Canton's decimals; null with no Canton read. */
  canton: { net: bigint } | null;
  /** What is on the way over each route: out is burnt on Ostia and not yet minted there, back the other way, in the token's units; null where a side could not be read. */
  flights: { chain: string; out: bigint | null; back: bigint | null }[];
  /** What is on the way over CCIP, burnt by one pool and not yet minted by another, in the token's units (null if a pool could not be read); null when no chain lists a pool. */
  ccip: { inFlight: bigint | null } | null;
}

/** What a chain's channels say came in, net of what went out, in the token's units; null if one could not be read. */
export function netOf(c: ChainRead): bigint | null {
  let sum = 0n;
  for (const k of c.channels) {
    if (k.net === null) return null;
    sum += k.net;
  }
  return sum;
}

/** Moves an amount between decimals; null for one that does not convert exactly. */
export function scale(amount: bigint, from: number, to: number): bigint | null {
  if (to >= from) return amount * 10n ** BigInt(to - from);
  const factor = 10n ** BigInt(from - to);
  return amount % factor === 0n ? amount / factor : null;
}

const eq = (a: string, b: string): boolean => a.toLowerCase() === b.toLowerCase();

export function backing(i: BackingInput): Backing {
  const checks: Check[] = [];
  const add = (id: string, ok: boolean | null, text: string): void => void checks.push({ id, ok, text });
  const [ostia, ...others] = i.chains;
  const w = i.wrapped;

  // Canton: the lock, with what is in transit taken out, is the wrapped token in issue.
  let net: bigint | null = null;
  if (i.canton) net = i.canton.custody - i.canton.openReceipts - i.canton.openPayouts - i.canton.fundedClaims;
  const wrappedAtCanton = w && i.canton?.supply != null ? scale(i.canton.supply, w.decimals, CUSTODY_DECIMALS) : undefined;
  add("canton", net === null || !w || i.canton?.supply == null ? null : wrappedAtCanton === null ? false : net === wrappedAtCanton,
    "The Canton lock, net of the receipts, payouts and funded claims in transit, equals the wrapped token in issue.");
  add("gate-holds", w ? w.inGate === w.totalSupply : null, "The issuer gate holds all of the wrapped token in issue.");

  // Ostia: the token is no more and no less than the gate says is backed there.
  const ostiaNet = ostia ? netOf(ostia) : null;
  add("ostia", ostia && ostia.supply !== null && ostiaNet !== null ? ostia.supply === ostiaNet : null, "The token on Ostia equals what the issuer gate says is backed there.");

  const decimals = new Set(i.chains.map((c) => c.decimals).filter((d): d is number => d !== null));
  add("decimals", decimals.size === 0 ? null : decimals.size === 1, "The token has the same decimals on every chain.");

  const flights: Backing["flights"] = [];
  let abroad: bigint | null = 0n;
  for (const c of others) {
    const here = netOf(c);
    add(`chain:${c.name}`, c.supply !== null && here !== null ? c.supply === here : null, `The token on ${c.name} equals what its channels say came in, net of what went back.`);
    const link = i.links.find((l) => l.chain === c.name);
    if (!link) {
      if (abroad !== null && c.supply !== null) abroad += c.supply; else abroad = null;
      continue;
    }
    const theirs = c.routes ? c.routes[link.remoteRoute] : undefined, ours = ostia?.routes ? ostia.routes[link.gateRoute] : undefined;
    if (!theirs || !ours) {
      add(`route:${c.name}`, null, `Nothing received is more than was sent on the route between Ostia and ${c.name}.`);
      flights.push({ chain: c.name, out: null, back: null });
      abroad = null;
    } else {
      const out = ours.out - theirs.in, back = theirs.out - ours.in;
      add(`route:${c.name}`, out >= 0n && back >= 0n, `Nothing received is more than was sent on the route between Ostia and ${c.name}.`);
      flights.push({ chain: c.name, out, back });
      if (abroad !== null && c.supply !== null) abroad += c.supply + out + back; else abroad = null;
    }
  }

  // CCIP: a pool counts what came in net of what went out, so a send leaves the sum of the pools' nets below zero until the other pool has minted.
  let ccip: Backing["ccip"] = null;
  const pools = i.chains.flatMap((c) => c.channels.filter((k) => k.kind === "pool"));
  if (pools.length > 0) {
    ccip = { inFlight: pools.some((k) => k.net === null) ? null : -pools.reduce((sum, k) => sum + k.net!, 0n) };
    add("ccip", ccip.inFlight === null ? null : ccip.inFlight >= 0n, "Nothing the CCIP pools minted is more than they burnt.");
    abroad = abroad === null || ccip.inFlight === null ? null : abroad + ccip.inFlight;
  }

  // Total: the backing in the gate is the token on Ostia, the token on every other chain, and what is on the way.
  const backed = w && ostia?.decimals != null ? scale(w.inGate, w.decimals, ostia.decimals) : null;
  add("total", backed === null || abroad === null || !ostia || ostia.supply === null ? null : backed === ostia.supply + abroad,
    "The wrapped token in the issuer gate equals the token on every chain plus what is on the way.");

  // Cap: each chain's compliance has the module bound, with a feed that counts only that chain's own channels and says what they say, and the supply is within it.
  for (const c of i.chains) {
    const k = c.cap, net = netOf(c);
    const ok = !k ? null : k.module === null || k.feed === null ? false
      : k.channels === null || k.answer === null ? null
      : k.channels.every((x) => c.channels.some((y) => eq(x, y.address))) && (net === null || k.answer === net) && (c.supply === null || c.supply <= k.answer);
    add(`cap:${c.name}`, ok, `The cap on ${c.name} is bound to a feed that counts only its channels, and the supply is within it.`);
  }

  const status = checks.some((c) => c.ok === false) ? "red" : checks.some((c) => c.ok === null) ? "unknown" : "ok";
  return { status, checks, canton: net === null ? null : { net }, flights, ccip };
}
