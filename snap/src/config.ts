// Everything that is a setting of the Snap is in this file. The deployment's values (the chain, EntryPoint, factory, validator, gas) are in shared/pq/ostia.ts.
import type { Address } from "viem";
import { CHAIN_ID, NETWORK } from "../../shared/pq/ostia.ts";

export { CHAIN_ID, NETWORK };
export { ENTRY_POINT, FACTORY, VALIDATOR, GAS, NONCE_KEY } from "../../shared/pq/ostia.ts";

/** The chain id as MetaMask names it (eth_chainId, wallet_switchEthereumChain). */
export const CHAIN_ID_HEX = `0x${CHAIN_ID.toString(16)}`;
export const RPC_URL: string = NETWORK.rpc;
export const EXPLORER: string = NETWORK.explorer;
export const FAUCET_URL = `${NETWORK.explorer}/faucet`;
export const txUrl = (hash: string): string => `${EXPLORER}/tx/${hash}`;
export const addressUrl = (address: string): string => `${EXPLORER}/address/${address}`;

export interface Token { symbol: string; address: Address; decimals: number }
/** The tokens the Snap lists and reads the balance of. Any other ERC-20 can be sent by its address. */
export const TOKENS: readonly Token[] = [
  { symbol: "WtROME", address: "0xc221fc4af51caa9d198e70e3cb3b8f3d9d2adc64", decimals: 18 },
  { symbol: "CC", address: "0x3a684295a13f3da05659e490c8d73acc8b0be6d0", decimals: 10 },
];

/**
 * The gas of the two ordinary transactions the Snap's gas key sends. They are upper bounds used to say how much tROME the gas address needs before anything is sent:
 * the real run's handleOps transaction used 859,231 gas and carried a limit of 1,376,456; the exact limit of a send is the node's estimate with a margin.
 */
export const TX_GAS = { handleOps: 1_400_000n, deposit: 100_000n } as const;

/** How long one send waits for each of its transactions (a Snap request is bounded), and how often it looks. */
export const WAIT = { perTxMs: 20_000, pollMs: 2_000 } as const;

/**
 * The block every read of the Snap asks for. MetaMask answers "latest" from the block its tracker last saw (it looks about every 20 seconds), so a balance that has just changed
 * showed the old value on the first Refresh. "pending" is passed on to the node as it is: the Refresh shows what the chain holds now.
 */
export const READ_TAG = "pending" as const;
