/**
 * The reads of the ERC-3643 view and the backing card: `eth_call`s only, decoded with the calls each contract has (T-REX 4.1.3 and the issuer's gates, `rwa/` in this repository). A call that
 * reverts, or that an address with no code answers with nothing, is no answer (null); a call that could not be made at all is thrown, and a chain that cannot be reached is named, not guessed.
 */
import { decodeFunctionResult, encodeFunctionData, parseAbi, zeroAddress } from "viem";
import { RethError } from "../reth.ts";
import type { CapRead, ChainRead } from "./backing.ts";

export const ABI = parseAbi([
  "function name() view returns (string)",
  "function symbol() view returns (string)",
  "function decimals() view returns (uint8)",
  "function totalSupply() view returns (uint256)",
  "function balanceOf(address) view returns (uint256)",
  "function owner() view returns (address)",
  "function paused() view returns (bool)",
  "function version() view returns (string)",
  "function onchainID() view returns (address)",
  "function identityRegistry() view returns (address)",
  "function compliance() view returns (address)",
  "function isAgent(address) view returns (bool)",
  "function identityStorage() view returns (address)",
  "function issuersRegistry() view returns (address)",
  "function topicsRegistry() view returns (address)",
  "function getClaimTopics() view returns (uint256[])",
  "function getTrustedIssuers() view returns (address[])",
  "function getTrustedIssuerClaimTopics(address) view returns (uint256[])",
  "function getModules() view returns (address[])",
  "function feeds(address) view returns (address)",
  "function channels() view returns (address[])",
  "function latestRoundData() view returns (uint80, int256, uint256, uint256, uint80)",
  "function netInflow() view returns (int256)",
  "function totalIn() view returns (uint256)",
  "function totalOut() view returns (uint256)",
  "function routeIn(uint256) view returns (uint256)",
  "function routeOut(uint256) view returns (uint256)",
  "function wrappedToken() view returns (address)",
]);
type Name = (typeof ABI)[number] extends infer F ? (F extends { name: infer N extends string } ? N : never) : never;

/** One read-only call to a contract, as data: it rejects with a RethError (`answered` when the chain said no) when it cannot give one. */
export type Caller = (to: string, data: string) => Promise<string>;

/** Reads `name(args)` of a contract; null when the call reverts or nothing is there. */
export function reader(call: Caller) {
  return async function read<T = unknown>(to: string, name: Name, args: readonly unknown[] = []): Promise<T | null> {
    let out: string;
    try {
      out = await call(to, encodeFunctionData({ abi: ABI, functionName: name, args } as never));
    } catch (e) {
      if (e instanceof RethError && e.answered) return null;
      throw e;
    }
    if (out === "0x") return null;
    try {
      return decodeFunctionResult({ abi: ABI, functionName: name, data: out as `0x${string}` } as never) as T;
    } catch {
      return null;
    }
  };
}
export type Read = ReturnType<typeof reader>;

const lower = (a: string | null): string | null => (a === null || a === zeroAddress ? null : a.toLowerCase());
const MODULES_MAX = 20;

/**
 * The cap of a token, which is the module of its compliance that has a feed for it, with that feed's channels and answer. Null when the compliance cannot say its modules; with no module that has a feed, every
 * field is null (the cap is not bound).
 */
export async function readCap(read: Read, token: string): Promise<CapRead | null> {
  const compliance = lower(await read<string>(token, "compliance"));
  const modules = compliance === null ? null : await read<string[]>(compliance, "getModules");
  if (compliance === null || modules === null) return null;
  for (const m of modules.slice(0, MODULES_MAX)) {
    const feed = lower(await read<string>(m, "feeds", [compliance]));
    if (feed === null) continue;
    const [channels, round] = await Promise.all([read<string[]>(feed, "channels"), read<readonly [bigint, bigint, bigint, bigint, bigint]>(feed, "latestRoundData")]);
    return { module: m.toLowerCase(), feed, channels: channels === null ? null : channels.map((c) => c.toLowerCase()), answer: round === null ? null : round[1] };
  }
  return { module: null, feed: null, channels: null, answer: null };
}

/** What a chain is read for: its token, its gate (null where it has none) and the ids of the gate's routes whose counts are wanted, and the issuer's CCIP pools. */
export interface ChainTarget { name: string; ostia: boolean; token: string; gate: string | null; pools: string[]; routes: number[] }

/** A chain's reads. A chain that cannot be reached is returned with its `error` and no number; a number the contract does not answer is null. */
export async function readChain(call: Caller, t: ChainTarget): Promise<ChainRead> {
  const read = reader(call);
  const channels = [...(t.gate === null ? [] : [{ address: t.gate, kind: "gate" as const }]), ...t.pools.map((address) => ({ address, kind: "pool" as const }))];
  const empty: ChainRead = { name: t.name, ostia: t.ostia, decimals: null, supply: null, channels: channels.map((k) => ({ ...k, net: null })), cap: null, routes: null, error: "cannot be read right now" };
  try {
    const [decimals, supply, nets, cap, routes] = await Promise.all([
      read<number>(t.token, "decimals"), read<bigint>(t.token, "totalSupply"), Promise.all(channels.map((k) => read<bigint>(k.address, "netInflow"))), readCap(read, t.token),
      t.gate === null ? null : Promise.all(t.routes.map(async (id) => [id, await read<bigint>(t.gate!, "routeOut", [BigInt(id)]), await read<bigint>(t.gate!, "routeIn", [BigInt(id)])] as const)),
    ]);
    const counted = routes !== null && routes.every(([, out, back]) => out !== null && back !== null);
    return {
      name: t.name, ostia: t.ostia, decimals, supply, channels: channels.map((k, i) => ({ ...k, net: nets[i]! })), cap, error: null,
      routes: counted ? Object.fromEntries(routes.map(([id, out, back]) => [id, { out: out!, in: back! }])) : null,
    };
  } catch (e) {
    if (e instanceof RethError) return empty;
    throw e;
  }
}

/** The most bytes of one remote answer that are read: a feed's channels and a compliance's modules are short lists. */
const REMOTE_MAX_BYTES = 64 * 1024;
type Fetch = (url: string, init?: RequestInit) => Promise<Response>;

interface RpcBody { result?: unknown; error?: { code?: number; message?: string } }
/** Whether a JSON-RPC error is the contract's own refusal (code 3, or the words of a revert) and so an answer; any other error (geth's -32000 "header not found" from a backend that is behind, a rate limit, an internal error) is the node's, and the call is not answered. */
const isRevert = (e: NonNullable<RpcBody["error"]>): boolean => e.code === 3 || /revert/i.test(e.message ?? "");

/**
 * Reads another chain with `eth_call`, every call at one block: the chain's `eth_blockNumber`, read once on the first call, so a mint or a burn between the calls, or a node behind a balancer that is a block behind, cannot
 * make the numbers of one card come from different heights. A block that cannot be read is a chain that cannot be reached, and so is a call a node answered with an error that is not a revert. Make one caller for each card; no other method is used.
 */
export function remoteCaller(url: string, timeoutMs: number, fetcher: Fetch = fetch): Caller {
  let id = 0;
  async function rpc(method: string, params: unknown[]): Promise<RpcBody> {
    try {
      const res = await fetcher(url, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ jsonrpc: "2.0", id: ++id, method, params }), signal: AbortSignal.timeout(timeoutMs) });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const text = await res.text();
      if (text.length > REMOTE_MAX_BYTES) throw new Error("the answer is too long");
      return JSON.parse(text) as RpcBody;
    } catch (e) {
      throw new RethError(`${method}: cannot reach the chain (${(e as Error).message})`);
    }
  }
  let block: Promise<string> | undefined;
  const pinned = (): Promise<string> => (block ??= rpc("eth_blockNumber", []).then((body) => {
    if (typeof body.result !== "string" || !/^0x[0-9a-f]{1,16}$/i.test(body.result)) throw new RethError("eth_blockNumber: the chain did not give a block");
    return body.result;
  }));
  return async (to, data) => {
    const body = await rpc("eth_call", [{ to, data }, await pinned()]);
    if (body.error) throw new RethError(`eth_call: the chain answered an error (${body.error.code ?? "no code"})`, isRevert(body.error));
    if (typeof body.result !== "string" || !/^0x[0-9a-f]*$/i.test(body.result)) throw new RethError("eth_call: the chain sent a value that is not data");
    return body.result;
  };
}
