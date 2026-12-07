/**
 * The Quantum Safe page's facts: the post-quantum deployment of a chain (the ML-DSA precompiles, the ERC-4337 EntryPoint, the account factory and the validator, the public bundler) and the setting that
 * turns the page on. The facts are the chain's own, checked on the chain; the page shows them and counts what the indexer has read of the factory's and the EntryPoint's events (migration 0061).
 * A chain with no deployment named here has no page, and no part of it runs.
 */
import { toEventSelector } from "viem";

export interface QuantumPrecompile {
  /** The precompile's address, 0x and 40 hex digits. */
  address: string;
  name: string;
  /** The gas of a call: `baseGas` plus `perWordGas` for each 32-byte word of the input. */
  baseGas: number;
  perWordGas: number;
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
  precompiles: QuantumPrecompile[];
  /** When the precompiles went live on the chain, an ISO time (UTC). */
  precompilesLiveSince: string;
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
    precompiles: [
      { address: "0x0000000000000000000000000000000000000012", name: "ML-DSA-44", baseGas: 39_168, perWordGas: 42 },
      { address: "0x0000000000000000000000000000000000000013", name: "ML-DSA-65", baseGas: 65_720, perWordGas: 42 },
    ],
    precompilesLiveSince: "2026-12-07T13:42:00Z",
    docsUrl: "https://docs.rome.builders/canton-zk-evm/quantum-safety",
    makeUrl: "https://swap.ostia.testnet.romeprotocol.xyz/quantum-safe",
  },
};

/** The Swap's Quantum Safe page, for a Swap at this address (SWAP_URL). */
export const makeUrlFor = (swapUrl: string): string => new URL("quantum-safe", swapUrl.endsWith("/") ? swapUrl : `${swapUrl}/`).href;

/** The post-quantum deployment of a chain, or null when none is known for it. */
export const quantumFor = (chainId: number): QuantumDeployment | null => DEPLOYMENTS[chainId] ?? null;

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
