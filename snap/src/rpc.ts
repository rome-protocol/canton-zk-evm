// The Snap's only way to the network: MetaMask's own provider (endowment:ethereum-provider), on the network the person has selected. There is no network-access permission.
import type { FetchLike } from "../../shared/pq/chain.ts";
import { CHAIN_ID } from "./config.ts";
import { Plain } from "./plain.ts";

export interface Eip1193 { request(args: { method: string; params?: unknown[] }): Promise<unknown> }

/** An error of the provider: its message and its JSON-RPC code. */
export class RpcError extends Error {
  readonly code: number | undefined;
  constructor(message: string, code?: number) { super(message); this.name = "RpcError"; this.code = code; }
}

const asRpcError = (e: unknown): RpcError => {
  const o = e as { message?: unknown; code?: unknown; data?: { message?: unknown } };
  const code = typeof o?.code === "number" ? o.code : undefined;
  const message = typeof o?.message === "string" ? o.message : typeof o?.data?.message === "string" ? o.data.message : String(e);
  return new RpcError(message, code);
};

export interface Rpc { request<T>(method: string, params?: unknown[]): Promise<T> }

export function makeRpc(provider: Eip1193): Rpc {
  return {
    async request<T>(method: string, params: unknown[] = []): Promise<T> {
      try { return (await provider.request({ method, params })) as T; } catch (e) { throw asRpcError(e); }
    },
  };
}

/** The shared chain reads (shared/pq/chain.ts) take a fetch: this one answers them from the provider. The URL is not used. */
export const providerFetch = (rpc: Rpc): FetchLike => async (_url, init) => {
  const { method, params } = JSON.parse(init.body) as { method: string; params: unknown[] };
  try { const result = await rpc.request(method, params); return { ok: true, status: 200, json: async () => ({ result }) }; }
  catch (e) { return { ok: true, status: 200, json: async () => ({ error: { message: (e as Error).message } }) }; }
};

/** "ok" when MetaMask is on Ostia, "wrong" on another network, "unreadable" when it does not answer. */
export async function network(rpc: Rpc): Promise<{ status: "ok" | "wrong" | "unreadable"; chainText?: string }> {
  try {
    const id = BigInt(await rpc.request<string>("eth_chainId"));
    return id === BigInt(CHAIN_ID) ? { status: "ok" } : { status: "wrong", chainText: `chain ${id}` };
  } catch { return { status: "unreadable" }; }
}

export async function requireOstia(rpc: Rpc): Promise<void> {
  if ((await network(rpc)).status !== "ok") throw new Plain("MetaMask is not on Ostia TestNet. Switch to it, then try again.");
}
