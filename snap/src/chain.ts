// The Snap's reads of the chain: the shared reads (shared/pq/chain.ts) on the Snap's RPC address.
import { makeChain as shared, type Chain, type FetchLike } from "../../shared/pq/chain.ts";
import { RPC_URL } from "./config.ts";

export type { Chain, FetchLike };
export const makeChain = (opts: { rpc?: string; fetch?: FetchLike } = {}): Chain => shared({ rpc: RPC_URL, ...opts });
