/**
 * The reads behind `GET /api/rwa/{token}` (the ERC-3643 view) and `GET /api/rwa/{token}/backing` (the backing card), for the tokens `EXPLORER_RWA_ASSETS` lists. The view is the token's and its
 * registries' own state read from reth at the newest final block, with what their logs and calls say (agents, freezes, recoveries, registrations, forced transfers) from the indexer's tables. The
 * card sets the Canton lock the indexer keeps against the wrapped token, the issuer gate, the token on each chain and what is on the way (`server/rwa/backing.ts`). Nothing here writes.
 */
import { backing as sums, netOf, type CapRead, type ChainRead, type Check } from "../rwa/backing.ts";
import { readChain, reader, type Caller, type Read } from "../rwa/reads.ts";
import { agentsOf, decodeForced, FORCED_SELECTORS, freezesOf, recoveriesOf, registryChanges, TOPIC, type EventRow, type Freeze, type Recovery, type RegistryChange } from "../rwa/replay.ts";
import type { RwaAsset, RwaConfig, RwaProvider } from "../rwa/settings.ts";
import { CUSTODY_DECIMALS, hex, hexOrNull } from "./chain-rest.ts";

type Row = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
type Query = (sql: string, values?: unknown[]) => Promise<Row[]>;

/** The most the view lists of each kind: the newest changes of the registry and the newest forced transfers, and the agents and issuers it checks. */
export const RWA_LIST_MAX = 20;
export const RWA_FORCED_MAX = 50;
const CHECK_MAX = 100;

export interface RwaAgent { address: string; label: string | null }
export interface RwaIssuer { address: string; topics: string[] }
export interface RwaForced { block: number; txHash: string | null; by: string; from: string; to: string; amount: string }
export interface RwaRegistry {
  address: string | null; owner: string | null; storage: string | null; topicsRegistry: string | null; issuersRegistry: string | null;
  /** The wallets registered now, from the registry's registrations less its removals. */
  registered: number; agents: RwaAgent[]; changes: RegistryChange[];
}
export interface RwaView {
  token: string; through: number; kycProvider: RwaProvider | null;
  name: string | null; symbol: string | null; decimals: number | null; totalSupply: string | null; owner: string | null; paused: boolean | null; version: string | null; onchainId: string | null;
  identityRegistry: RwaRegistry | null; claimTopics: string[]; trustedIssuers: RwaIssuer[]; compliance: { address: string | null; modules: string[] };
  agents: RwaAgent[]; frozen: Freeze[]; forcedTransfers: RwaForced[]; recoveries: Recovery[];
}
export interface RwaChainState { name: string; ostia: boolean; decimals: number | null; supply: string | null; net: string | null; cap: { module: string | null; feed: string | null; channels: string[] | null; answer: string | null } | null; error: string | null }
export interface RwaBacking {
  token: string; through: number; status: "ok" | "red" | "unknown";
  canton: { custody: string; custodyDecimals: number; openReceipts: string; openPayouts: string; fundedClaims: string; net: string; supply: string | null; supplyBlock: number; readAt: string } | null;
  wrapped: { address: string; decimals: number; totalSupply: string; inGate: string } | null;
  chains: RwaChainState[]; flights: { chain: string; out: string | null; back: string | null }[]; ccip: { inFlight: string | null } | null; checks: Check[];
}

export interface RwaRestDeps {
  rwa: RwaConfig;
  /** The name Ostia has in the card (the chain's name). */
  chainName: string;
  query: Query;
  /** Calls to Ostia's reth as of one block. */
  ostia: (block: number) => Caller;
  /** Calls to another chain, by its address: one caller for one card, every call at one block of that chain. */
  remote: (url: string) => Caller;
}

const bytes = (a: string): Buffer => Buffer.from(a.slice(2), "hex");
const str = (v: bigint | number | null): string | null => (v === null ? null : v.toString());
const capOut = (c: CapRead | null): RwaChainState["cap"] => c && { module: c.module, feed: c.feed, channels: c.channels, answer: str(c.answer) };

export function createRwaRest({ rwa, chainName, query, ostia, remote }: RwaRestDeps) {
  const byToken = new Map<string, RwaAsset>(rwa.assets.map((a) => [a.token, a]));

  /** The newest final block, or null before any is indexed. */
  async function head(): Promise<number | null> {
    const [b] = await query("select number from blocks order by number desc limit 1");
    return b ? Number(b.number) : null;
  }

  /** The logs of one contract with these topics up to a block, oldest first. */
  async function events(address: string, topics: string[], through: number): Promise<EventRow[]> {
    const rows = await query(
      `select l.block_number, l.log_index, l.topic0, l.topic1, l.topic2, l.topic3, l.data, t.hash
       from logs l left join transactions t on t.block_number = l.block_number and t.tx_index = l.tx_index
       where l.address = $1 and l.topic0 = any($2::bytea[]) and l.block_number <= $3 order by l.block_number, l.log_index`,
      [bytes(address), topics.map(bytes), through],
    );
    return rows.map(eventOf);
  }
  const eventOf = (r: Row): EventRow => ({ topic0: hex(r.topic0), topic1: hexOrNull(r.topic1), topic2: hexOrNull(r.topic2), topic3: hexOrNull(r.topic3), data: hex(r.data), block: Number(r.block_number), logIndex: Number(r.log_index), txHash: hexOrNull(r.hash) });

  /** The agents the logs say, kept only if the contract still says they are (the logs are a history, the contract is the fact). */
  async function agents(read: Read, address: string, log: EventRow[], gate: string): Promise<RwaAgent[]> {
    const live = await Promise.all(agentsOf(log).slice(0, CHECK_MAX).map(async (a) => [a, await read<boolean>(address, "isAgent", [a])] as const));
    return live.filter(([, is]) => is !== false).map(([address]) => ({ address, label: address === gate ? "issuer gate" : null }));
  }

  async function registry(read: Read, address: string | null, through: number, gate: string): Promise<RwaRegistry | null> {
    if (address === null) return null;
    const lower = (v: string | null) => (v === null ? null : v.toLowerCase());
    const [owner, storage, issuersRegistry, topicsRegistry, agentLog, recent, count] = await Promise.all([
      read<string>(address, "owner"), read<string>(address, "identityStorage"), read<string>(address, "issuersRegistry"), read<string>(address, "topicsRegistry"),
      events(address, [TOPIC.agentAdded, TOPIC.agentRemoved], through),
      query(
        `select l.block_number, l.log_index, l.topic0, l.topic1, l.topic2, l.topic3, l.data, t.hash
         from logs l left join transactions t on t.block_number = l.block_number and t.tx_index = l.tx_index
         where l.address = $1 and l.topic0 = any($2::bytea[]) and l.block_number <= $3 order by l.block_number desc, l.log_index desc limit ${RWA_LIST_MAX}`,
        [bytes(address), [TOPIC.identityRegistered, TOPIC.identityRemoved].map(bytes), through],
      ),
      query(
        `select count(*) filter (where l.topic0 = $2) - count(*) filter (where l.topic0 = $3) as n from logs l where l.address = $1 and l.block_number <= $4 and l.topic0 = any($5::bytea[])`,
        [bytes(address), bytes(TOPIC.identityRegistered), bytes(TOPIC.identityRemoved), through, [TOPIC.identityRegistered, TOPIC.identityRemoved].map(bytes)],
      ),
    ]);
    return {
      address, owner: lower(owner), storage: lower(storage), topicsRegistry: lower(topicsRegistry), issuersRegistry: lower(issuersRegistry), registered: Number(count[0]?.n ?? 0),
      agents: await agents(read, address, agentLog, gate), changes: registryChanges(recent.map(eventOf).reverse()),
    };
  }

  async function view(which: string): Promise<RwaView | undefined> {
    const a = byToken.get(which.toLowerCase());
    const through = a ? await head() : null;
    if (!a || through === null) return undefined;
    const read = reader(ostia(through)), { token } = a;
    const lower = (v: string | null) => (v === null ? null : v.toLowerCase());
    const [name, symbol, decimals, supply, owner, paused, version, onchainId, registryAddress, complianceAddress] = await Promise.all([
      read<string>(a.token, "name"), read<string>(a.token, "symbol"), read<number>(a.token, "decimals"), read<bigint>(a.token, "totalSupply"), read<string>(a.token, "owner"),
      read<boolean>(a.token, "paused"), read<string>(a.token, "version"), read<string>(a.token, "onchainID"), read<string>(a.token, "identityRegistry"), read<string>(a.token, "compliance"),
    ]);
    const reg = lower(registryAddress), compliance = lower(complianceAddress);
    const [identityRegistry, tokenLog, forced, modules] = await Promise.all([
      registry(read, reg, through, a.gate),
      events(a.token, [TOPIC.agentAdded, TOPIC.agentRemoved, TOPIC.addressFrozen, TOPIC.tokensFrozen, TOPIC.tokensUnfrozen, TOPIC.recoverySuccess], through),
      query(
        `select t.block_number, t.hash, t.from_address, t.input from transactions t
         where t.to_address = $1 and t.status = 1 and t.method_id = any($2::bytea[]) and t.block_number <= $3 order by t.block_number desc, t.tx_index desc limit ${RWA_FORCED_MAX}`,
        [bytes(a.token), FORCED_SELECTORS.map(bytes), through],
      ),
      compliance === null ? Promise.resolve(null) : read<string[]>(compliance, "getModules"),
    ]);
    // The claim topics and the trusted issuers are the registries' state now, not a history.
    const topics = identityRegistry?.topicsRegistry ?? null, issuers = identityRegistry?.issuersRegistry ?? null;
    const claimTopics = topics === null ? null : await read<bigint[]>(topics, "getClaimTopics");
    const trusted = issuers === null ? null : await read<string[]>(issuers, "getTrustedIssuers");
    const trustedIssuers = await Promise.all((trusted ?? []).slice(0, CHECK_MAX).map(async (i) => ({ address: i.toLowerCase(), topics: ((await read<bigint[]>(issuers!, "getTrustedIssuerClaimTopics", [i])) ?? []).map(String) })));
    return {
      token, through, kycProvider: a.kycProvider, name, symbol, decimals, totalSupply: str(supply), owner: lower(owner), paused, version, onchainId: lower(onchainId),
      identityRegistry, claimTopics: (claimTopics ?? []).map(String), trustedIssuers, compliance: { address: compliance, modules: (modules ?? []).map((m) => m.toLowerCase()) },
      agents: await agents(read, a.token, tokenLog, a.gate), frozen: freezesOf(tokenLog).slice(0, RWA_FORCED_MAX), recoveries: recoveriesOf(tokenLog).slice(0, RWA_LIST_MAX),
      forcedTransfers: forced.flatMap((r) => decodeForced(hex(r.input)).map((f): RwaForced => ({ block: Number(r.block_number), txHash: hexOrNull(r.hash), by: hex(r.from_address), ...f }))),
    };
  }

  async function backing(which: string): Promise<RwaBacking | undefined> {
    const a = byToken.get(which.toLowerCase());
    const through = a ? await head() : null;
    if (!a || through === null) return undefined;
    const read = reader(ostia(through)), { token } = a;
    const wrappedAddress = (await read<string>(a.gate, "wrappedToken"))?.toLowerCase() ?? null;
    const [wrappedRead, chains, canton, funded] = await Promise.all([
      wrappedAddress === null ? null : Promise.all([read<number>(wrappedAddress, "decimals"), read<bigint>(wrappedAddress, "totalSupply"), read<bigint>(wrappedAddress, "balanceOf", [a.gate])]),
      Promise.all([
        readChain(ostia(through), { name: chainName, ostia: true, token, gate: a.gate, pools: [], routes: a.chains.flatMap((c) => (c.gateRoute === null ? [] : [c.gateRoute])) }),
        ...a.chains.map((c) => readChain(remote(c.rpcUrl), { ...c, ostia: false, routes: c.remoteRoute === null ? [] : [c.remoteRoute] })),
      ]),
      wrappedAddress === null ? [] : query("select custody::text as custody, open_receipts::text as open_receipts, open_payouts::text as open_payouts, supply::text as supply, supply_block, read_at from gateway_tokens where evm_token = $1", [bytes(wrappedAddress)]),
      wrappedAddress === null ? [] : query(
        `select coalesce(sum(f.amount), 0)::text as n from canton_funded_claims f join canton_gateway_tokens g on g.contract_id = f.gateway_token
         where g.evm_token = $1 and not exists (select 1 from gateway_legs d where d.kind = 1 and (d.leg_id, d.account, d.amount, d.token) = (f.claim_id, f.recipient, f.amount, g.evm_token))`, [bytes(wrappedAddress)],
      ),
    ]);
    const wrapped = wrappedAddress !== null && wrappedRead && wrappedRead[0] !== null && wrappedRead[1] !== null && wrappedRead[2] !== null
      ? { address: wrappedAddress, decimals: wrappedRead[0], totalSupply: wrappedRead[1], inGate: wrappedRead[2] } : null;
    const c = canton[0];
    const lock = c ? { custody: BigInt(c.custody), openReceipts: BigInt(c.open_receipts), openPayouts: BigInt(c.open_payouts), fundedClaims: BigInt(funded[0]?.n ?? 0), supply: c.supply == null ? null : BigInt(c.supply) } : null;
    const out = sums({ canton: lock, wrapped, chains, links: a.chains.flatMap((x) => (x.gateRoute === null || x.remoteRoute === null ? [] : [{ chain: x.name, gateRoute: x.gateRoute, remoteRoute: x.remoteRoute }])) });
    return {
      token, through, status: out.status,
      canton: c && lock && out.canton ? { custody: c.custody, custodyDecimals: CUSTODY_DECIMALS, openReceipts: c.open_receipts, openPayouts: c.open_payouts, fundedClaims: lock.fundedClaims.toString(), net: out.canton.net.toString(), supply: c.supply ?? null, supplyBlock: Number(c.supply_block), readAt: new Date(c.read_at).toISOString() } : null,
      wrapped: wrapped && { address: wrapped.address, decimals: wrapped.decimals, totalSupply: wrapped.totalSupply.toString(), inGate: wrapped.inGate.toString() },
      chains: chains.map((x: ChainRead): RwaChainState => ({ name: x.name, ostia: x.ostia, decimals: x.decimals, supply: str(x.supply), net: str(netOf(x)), cap: capOut(x.cap), error: x.error })),
      flights: out.flights.map((f) => ({ chain: f.chain, out: str(f.out), back: str(f.back) })), ccip: out.ccip && { inFlight: str(out.ccip.inFlight) }, checks: out.checks,
    };
  }

  return { view, backing };
}
export type RwaRest = ReturnType<typeof createRwaRest>;
