/**
 * The Quantum Safe page's facts: the post-quantum deployment of a chain (the ERC-4337 EntryPoint, the account factory and the validator, the public bundler) and the setting that
 * turns the page on. The facts are the chain's own, checked on the chain; the page shows them and counts what the indexer has read of the factory's and the EntryPoint's events (migration 0061).
 * A chain with no deployment named here has no page, and no part of it runs.
 */
import { toEventSelector } from "viem";
import type { Reth } from "./reth.ts";

/** One entry of the chain's ML-DSA prices: the first is the keys of `ostiaMlDsa` itself, the later ones are its `prices`. `base87` is null where the chain has no ML-DSA-87 price. */
export interface MlDsaEntry { time: number; base44: number; base65: number; base87: number | null; perWord: number }
/** `ostiaMlDsa` of the genesis reth runs: when the addresses start (`time` for 0x12 and 0x13, `time87` for 0x14, null for none) and the price entries in order of time. */
export interface MlDsaSettings { time: number; time87: number | null; entries: MlDsaEntry[] }

/** `ostiaSlhDsa` of the genesis reth runs: when 0x15 to 0x17 start, the base gas of each set and the gas of a message word. */
export interface SlhDsaSettings { time: number; base128s: number; base192s: number; base256s: number; perWord: number }

export interface QuantumPrecompile {
  /** The precompile's address, 0x and 40 hex digits. */
  address: string;
  name: string;
  /** The gas of a call in force at the head: `baseGas` plus `perWordGas` for each 32-byte word of the message. */
  baseGas: number;
  perWordGas: number;
  /** When the precompile went live, and when this price began: ISO times (UTC). */
  liveSince: string;
  priceSince: string;
  /** The prices that begin after the head, in order. */
  later: { since: string; baseGas: number; perWordGas: number }[];
}

export interface QuantumDeployment {
  /** ERC-4337 EntryPoint v0.9: every operation of a post-quantum account goes through it, and it writes `UserOperationEvent` for each. */
  entryPoint: string;
  /** The factory that makes a post-quantum account (Nexus, with ML-DSA-65 as its only signer); it writes `AccountCreated` for each. */
  factory: string;
  /** The ERC-7579 validator every post-quantum account uses: it holds the account's ML-DSA-65 key and checks each operation's signature at `0x13`. */
  validator: string;
  /** The public bundler that carries post-quantum operations. */
  bundlerUrl: string;
  /** The page that explains it all. */
  docsUrl: string;
  /** Where a person makes a key and an account: the Swap's Quantum Safe page (a key is kept per website, so there is one place for it). The Swap's own address (SWAP_URL) is used, with that page, when the deployment sets it. */
  makeUrl: string;
}

/** The deployments by chain id. Ostia TestNet's, as checked on the chain on 2026-12-07. */
const DEPLOYMENTS: Readonly<Record<number, QuantumDeployment>> = {
  770101: {
    entryPoint: "0x3727f1a34a72c573f3420713197e5df5e2cf19d2",
    factory: "0xb7773d6f5bef02e3bf84c5e406f6561368c0558d",
    validator: "0x650732b07cdb78ecb0fc10c9040a0dd594a6f15b",
    bundlerUrl: "https://ostia.testnet.romeprotocol.xyz/bundler",
    docsUrl: "https://docs.rome.builders/canton-zk-evm/quantum-safety",
    makeUrl: "https://swap.ostia.testnet.romeprotocol.xyz/quantum-safe",
  },
};

/** The Swap's Quantum Safe page, for a Swap at this address (SWAP_URL). */
export const makeUrlFor = (swapUrl: string): string => new URL("quantum-safe", swapUrl.endsWith("/") ? swapUrl : `${swapUrl}/`).href;

/** The post-quantum deployment of a chain, or null when none is known for it. */
export const quantumFor = (chainId: number): QuantumDeployment | null => DEPLOYMENTS[chainId] ?? null;

export const iso = (t: number): string => new Date(t * 1000).toISOString().replace(".000Z", "Z");
export const LEVELS = [
  { address: "0x0000000000000000000000000000000000000012", name: "ML-DSA-44", base: (e: MlDsaEntry) => e.base44 },
  { address: "0x0000000000000000000000000000000000000013", name: "ML-DSA-65", base: (e: MlDsaEntry) => e.base65 },
  { address: "0x0000000000000000000000000000000000000014", name: "ML-DSA-87", base: (e: MlDsaEntry) => e.base87 },
];

const SLH_LEVELS = [
  { address: "0x0000000000000000000000000000000000000015", name: "SLH-DSA-SHA2-128s", base: (s: SlhDsaSettings) => s.base128s },
  { address: "0x0000000000000000000000000000000000000016", name: "SLH-DSA-SHA2-192s", base: (s: SlhDsaSettings) => s.base192s },
  { address: "0x0000000000000000000000000000000000000017", name: "SLH-DSA-SHA2-256s", base: (s: SlhDsaSettings) => s.base256s },
];

/**
 * The ML-DSA precompiles at time `t`, from the chain's own `ostiaMlDsa` (guest/frames `MlDsaSchedule::at`, guest/mldsa `active` and `active87`): a block is priced by the last entry whose time is not above its own. 0x12 and 0x13 exist from `time`,
 * 0x14 from `time87`. Each row carries the price in force at `t`, when the precompile and that price began, and the prices that begin after `t`.
 */
export function mlDsaAt(s: MlDsaSettings, t: number): QuantumPrecompile[] {
  const now = s.entries.reduce((last, e) => (e.time <= t ? e : last));
  return LEVELS.flatMap((l, i) => {
    const liveSince = i === 2 ? s.time87 : s.time, baseGas = l.base(now);
    if (liveSince === null || t < liveSince || baseGas === null) return [];
    const later = s.entries.filter((e) => e.time > t).flatMap((e) => { const b = l.base(e); return b === null ? [] : [{ since: iso(e.time), baseGas: b, perWordGas: e.perWord }]; });
    return [{ address: l.address, name: l.name, baseGas, perWordGas: now.perWord, liveSince: iso(liveSince), priceSince: iso(now.time), later }];
  });
}

/**
 * The SLH-DSA precompiles at time `t`, from the chain's own `ostiaSlhDsa` (guest/slhdsa `serves`): 0x15, 0x16 and 0x17 exist from `time`, each at its set's base and the one price of a message word, with no later price.
 */
export function slhDsaAt(s: SlhDsaSettings, t: number): QuantumPrecompile[] {
  return t < s.time ? [] : SLH_LEVELS.map((l) => ({ address: l.address, name: l.name, baseGas: l.base(s), perWordGas: s.perWord, liveSince: iso(s.time), priceSince: iso(s.time), later: [] }));
}

/** The ML-DSA and SLH-DSA precompiles in force at the head of the chain (reth's newest block, read now); null when reth cannot be read. */
export async function mlDsaAtHead(s: MlDsaSettings | null, slh: SlhDsaSettings | null, reth: Pick<Reth, "block">): Promise<QuantumPrecompile[] | null> {
  if (s === null && slh === null) return [];
  const head = await reth.block("latest").then((b) => b, () => null);
  return head === null ? null : [...(s === null ? [] : mlDsaAt(s, head.timestamp)), ...(slh === null ? [] : slhDsaAt(slh, head.timestamp))];
}

/** `AccountCreated(address indexed account, address indexed owner, bytes32 keyHash)` of the factory. */
export const ACCOUNT_CREATED = toEventSelector("AccountCreated(address,address,bytes32)");
/** `UserOperationEvent(bytes32 indexed userOpHash, address indexed sender, address indexed paymaster, uint256 nonce, bool success, uint256 actualGasCost, uint256 actualGasUsed)` of the EntryPoint. */
export const USER_OPERATION_EVENT = toEventSelector("UserOperationEvent(bytes32,address,address,uint256,bool,uint256,uint256)");

export class QuantumSettingError extends Error {}

/**
 * `EXPLORER_QUANTUM`: unset or empty, the page is on where the chain has a deployment (and off where it has none); `0` turns it off; `1` asks for it and stops the server at start for a chain that has no
 * deployment. Anything else stops the server, naming the setting.
 */
export function parseQuantum(env: Record<string, string | undefined>, chainId: number): QuantumDeployment | null {
  const raw = env.EXPLORER_QUANTUM?.trim() ?? "";
  if (raw !== "" && raw !== "0" && raw !== "1") throw new QuantumSettingError(`EXPLORER_QUANTUM must be 1 or 0, or left out, not "${raw.slice(0, 20)}"`);
  if (raw === "0") return null;
  const found = quantumFor(chainId);
  if (raw === "1" && !found) throw new QuantumSettingError(`EXPLORER_QUANTUM is 1, but no post-quantum deployment is known for chain ${chainId}`);
  return found;
}
