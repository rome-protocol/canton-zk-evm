/**
 * What an ERC-3643 token's logs and calls say, replayed: who its agents are, which wallets are frozen and by how much, which wallets were recovered, which wallets the identity registry
 * registered, and the forced transfers sent to the token. The events are T-REX 4.1.3's (checked against its compiled ABI); a token on another version that emits the same events reads the same.
 */
import { decodeFunctionData, keccak256, parseAbi, toHex } from "viem";

const topic = (signature: string): string => keccak256(toHex(signature));
export const TOPIC = {
  agentAdded: topic("AgentAdded(address)"),
  agentRemoved: topic("AgentRemoved(address)"),
  addressFrozen: topic("AddressFrozen(address,bool,address)"),
  tokensFrozen: topic("TokensFrozen(address,uint256)"),
  tokensUnfrozen: topic("TokensUnfrozen(address,uint256)"),
  recoverySuccess: topic("RecoverySuccess(address,address,address)"),
  identityRegistered: topic("IdentityRegistered(address,address)"),
  identityRemoved: topic("IdentityRemoved(address,address)"),
} as const;

/** One log of a contract, as the explorer stores it, oldest first when replayed. */
export interface EventRow { topic0: string; topic1: string | null; topic2: string | null; topic3: string | null; data: string; block: number; logIndex: number; txHash: string | null }

/** The address an indexed topic holds. */
const who = (t: string | null): string => "0x" + (t ?? "").slice(-40);

/** The agents added and not removed since, in the order they were added; an agent removed and added again counts from its second adding. */
export function agentsOf(events: readonly EventRow[]): string[] {
  const agents: string[] = [];
  for (const e of events) {
    const a = who(e.topic1), at = agents.indexOf(a);
    if (e.topic0 === TOPIC.agentAdded && at < 0) agents.push(a);
    else if (e.topic0 === TOPIC.agentRemoved && at >= 0) agents.splice(at, 1);
  }
  return agents;
}

export interface Freeze { wallet: string; frozen: boolean; partial: string }
/** The wallets frozen now, or with an amount frozen now, in the order they were first touched: replayed from AddressFrozen, TokensFrozen and TokensUnfrozen (burns, forced transfers and recoveries emit them too). */
export function freezesOf(events: readonly EventRow[]): Freeze[] {
  const state = new Map<string, { frozen: boolean; partial: bigint }>();
  for (const e of events) {
    const w = who(e.topic1), s = state.get(w) ?? { frozen: false, partial: 0n };
    if (e.topic0 === TOPIC.addressFrozen) s.frozen = BigInt(e.topic2 ?? "0x0") === 1n;
    else if (e.topic0 === TOPIC.tokensFrozen) s.partial += BigInt(e.data);
    else if (e.topic0 === TOPIC.tokensUnfrozen) s.partial = s.partial > BigInt(e.data) ? s.partial - BigInt(e.data) : 0n;
    else continue;
    state.set(w, s);
  }
  return [...state].filter(([, s]) => s.frozen || s.partial > 0n).map(([wallet, s]) => ({ wallet, frozen: s.frozen, partial: s.partial.toString() }));
}

export interface Recovery { block: number; txHash: string | null; lost: string; wallet: string; identity: string }
/** The recoveries, newest first: the lost wallet, the wallet that took its tokens, and the identity that owns both. */
export function recoveriesOf(events: readonly EventRow[]): Recovery[] {
  return events.filter((e) => e.topic0 === TOPIC.recoverySuccess).map((e) => ({ block: e.block, txHash: e.txHash, lost: who(e.topic1), wallet: who(e.topic2), identity: who(e.topic3) })).reverse();
}

export interface RegistryChange { block: number; txHash: string | null; wallet: string; identity: string; kind: "registered" | "removed" }
/** The registrations and removals of wallets in the identity registry, newest first. */
export function registryChanges(events: readonly EventRow[]): RegistryChange[] {
  return events.filter((e) => e.topic0 === TOPIC.identityRegistered || e.topic0 === TOPIC.identityRemoved)
    .map((e) => ({ block: e.block, txHash: e.txHash, wallet: who(e.topic1), identity: who(e.topic2), kind: e.topic0 === TOPIC.identityRegistered ? "registered" as const : "removed" as const })).reverse();
}

const FORCED = parseAbi(["function forcedTransfer(address from, address to, uint256 amount) returns (bool)", "function batchForcedTransfer(address[] from, address[] to, uint256[] amount)"]);
/** The selectors of the calls that force a transfer. */
export const FORCED_SELECTORS: readonly string[] = [keccak256(toHex("forcedTransfer(address,address,uint256)")).slice(0, 10), keccak256(toHex("batchForcedTransfer(address[],address[],uint256[])")).slice(0, 10)];

export interface Forced { from: string; to: string; amount: string }
/** The forced transfers a call to the token asks for: one for forcedTransfer, one for each entry of batchForcedTransfer, none for any other call or for input that does not decode. */
export function decodeForced(input: string): Forced[] {
  try {
    const call = decodeFunctionData({ abi: FORCED, data: input as `0x${string}` });
    if (call.functionName === "forcedTransfer") {
      const [from, to, amount] = call.args;
      return [{ from: from.toLowerCase(), to: to.toLowerCase(), amount: amount.toString() }];
    }
    const [from, to, amount] = call.args;
    if (from.length !== to.length || from.length !== amount.length) return [];
    return from.map((f, i) => ({ from: f.toLowerCase(), to: to[i]!.toLowerCase(), amount: amount[i]!.toString() }));
  } catch {
    return [];
  }
}
