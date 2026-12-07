// The Snap's reads of the chain: eth_call, eth_getCode and eth_estimateGas over the public RPC. It sends no transaction and holds no key.
import { decodeFunctionResult, encodeFunctionData, getAddress, type Address, type Hex } from "viem";
import { ENTRY_POINT, FACTORY, NONCE_KEY, RPC_URL } from "./config.ts";

export type FetchLike = (url: string, init: { method: string; headers: Record<string, string>; body: string }) => Promise<{ ok: boolean; status: number; json(): Promise<unknown> }>;

export interface Chain {
  senderCreator(): Promise<Address>;
  computeAddress(creator: Address, publicKey: Hex): Promise<Address>;
  nonce(account: Address): Promise<bigint>;
  hasCode(address: Address): Promise<boolean>;
  /** The gas of the inner call made from the account, or null when the node cannot say (for example the account holds too little yet). */
  estimateCall(from: Address, to: Address, value: bigint, data: Hex): Promise<bigint | null>;
}

const EP_ABI = [
  { type: "function", name: "senderCreator", stateMutability: "view", inputs: [], outputs: [{ type: "address" }] },
  { type: "function", name: "getNonce", stateMutability: "view", inputs: [{ name: "sender", type: "address" }, { name: "key", type: "uint192" }], outputs: [{ type: "uint256" }] },
] as const;
const FACTORY_ABI = [{ type: "function", name: "computeAddress", stateMutability: "view", inputs: [{ name: "owner", type: "address" }, { name: "publicKey", type: "bytes" }], outputs: [{ type: "address" }] }] as const;

export function makeChain(opts: { rpc?: string; fetch?: FetchLike } = {}): Chain {
  const url = opts.rpc ?? RPC_URL;
  const doFetch = opts.fetch ?? (globalThis.fetch as unknown as FetchLike);
  let id = 0;
  async function rpc<T>(method: string, params: unknown[]): Promise<T> {
    const res = await doFetch(url, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ jsonrpc: "2.0", id: ++id, method, params }) });
    if (!res.ok) throw new Error(`The Ostia RPC answered ${res.status}.`);
    const body = (await res.json()) as { result?: T; error?: { message?: string } };
    if (body.error) throw new Error(`The Ostia RPC refused ${method}: ${body.error.message ?? "no reason given"}.`);
    return body.result as T;
  }
  const call = (to: Address, data: Hex) => rpc<Hex>("eth_call", [{ to, data }, "latest"]);
  return {
    async senderCreator() {
      const out = await call(ENTRY_POINT, encodeFunctionData({ abi: EP_ABI, functionName: "senderCreator" }));
      return getAddress(decodeFunctionResult({ abi: EP_ABI, functionName: "senderCreator", data: out }));
    },
    async computeAddress(creator, publicKey) {
      const data = encodeFunctionData({ abi: FACTORY_ABI, functionName: "computeAddress", args: [creator, publicKey] });
      return getAddress(decodeFunctionResult({ abi: FACTORY_ABI, functionName: "computeAddress", data: await call(FACTORY, data) }));
    },
    async nonce(account) {
      const data = encodeFunctionData({ abi: EP_ABI, functionName: "getNonce", args: [account, NONCE_KEY] });
      return decodeFunctionResult({ abi: EP_ABI, functionName: "getNonce", data: await call(ENTRY_POINT, data) });
    },
    async hasCode(address) {
      const code = await rpc<Hex>("eth_getCode", [address, "latest"]);
      return code !== "0x" && code.length > 2;
    },
    async estimateCall(from, to, value, data) {
      try {
        const gas = await rpc<Hex>("eth_estimateGas", [{ from, to, value: `0x${value.toString(16)}`, data }]);
        return BigInt(gas);
      } catch { return null; }
    },
  };
}
