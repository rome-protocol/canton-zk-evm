// The Snap's reads of the chain: the shared reads (shared/pq/chain.ts) on the Snap's RPC address, at the block the Snap reads (READ_TAG).
import { makeChain as shared, type Chain, type FetchLike, type SendChain } from "../../shared/pq/chain.ts";
import { READ_TAG, RPC_URL } from "./config.ts";

export type { Chain, FetchLike, SendChain };
export const makeChain = (opts: { rpc?: string; fetch?: FetchLike; blockTag?: "latest" | "pending" } = {}): SendChain => shared({ rpc: RPC_URL, blockTag: READ_TAG, ...opts });
