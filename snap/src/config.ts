// Everything that is a setting of the Snap is in this file. The deployment's values (the chain, EntryPoint, factory, validator, gas) are in shared/pq/ostia.ts.
// OSTIA_RPC_URL is replaced at build time (snaps.config.ts); the Snap's tests build it with the address of their fake node.
import { BUNDLER_URL as PUBLIC_BUNDLER, CHAIN_ID, NETWORK } from "../../shared/pq/ostia.ts";

export { CHAIN_ID, NETWORK };
export { ENTRY_POINT, FACTORY, VALIDATOR, GAS, NONCE_KEY } from "../../shared/pq/ostia.ts";
/** The CAIP-2 scope of the account. */
export const SCOPE = `eip155:${CHAIN_ID}` as const;

export const RPC_URL: string = process.env.OSTIA_RPC_URL || NETWORK.rpc;
/** The bundler MetaMask sends the signed operation to. */
export const BUNDLER_URL: string = process.env.OSTIA_BUNDLER_URL || PUBLIC_BUNDLER;
