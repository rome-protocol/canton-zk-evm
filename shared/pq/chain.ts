// The reads of the post-quantum account's chain (Snap and dapps): eth_call, eth_getCode and eth_estimateGas over the public RPC. It sends no transaction and holds no key.
import { decodeFunctionResult, encodeFunctionData, getAddress, type Address, type Hex } from "viem";
import { ENTRY_POINT, FACTORY, NETWORK, NONCE_KEY } from "./ostia.ts";

export type FetchLike = (url: string, init: { method: string; headers: Record<string, string>; body: string }) => Promise<{ ok: boolean; status: number; json(): Promise<unknown> }>;

export interface Chain {
  senderCreator(): Promise<Address>;
  computeAddress(creator: Address, publicKey: Hex): Promise<Address>;
  nonce(account: Address): Promise<bigint>;
  hasCode(address: Address): Promise<boolean>;
  /** The gas of the inner call made from the account, or null when the node cannot say (for example the account holds too little yet). */
  estimateCall(from: Address, to: Address, value: bigint, data: Hex): Promise<bigint | null>;
}

/** The reads of an app that sends operations: the account's reads above, with the gas price, the balance and the EntryPoint deposit. */
export interface SendChain extends Chain {
  /** The node's gas price (eth_gasPrice), in wei. */
  gasPrice(): Promise<bigint>;
  /** The coin balance (tROME) at the latest block, in wei. */
  balance(address: Address): Promise<bigint>;
  /** What the account has deposited at the EntryPoint (EntryPoint.balanceOf), in wei: the unused prefund of its earlier operations, which pays the next one's prefund before the balance is touched. */
  deposit(address: Address): Promise<bigint>;
}

const EP_ABI = [
  { type: "function", name: "senderCreator", stateMutability: "view", inputs: [], outputs: [{ type: "address" }] },
  { type: "function", name: "balanceOf", stateMutability: "view", inputs: [{ name: "account", type: "address" }], outputs: [{ type: "uint256" }] },
  { type: "function", name: "getNonce", stateMutability: "view", inputs: [{ name: "sender", type: "address" }, { name: "key", type: "uint192" }], outputs: [{ type: "uint256" }] },
] as const;
const FACTORY_ABI = [{ type: "function", name: "computeAddress", stateMutability: "view", inputs: [{ name: "owner", type: "address" }, { name: "publicKey", type: "bytes" }], outputs: [{ type: "address" }] }] as const;

export function makeChain(opts: { rpc?: string; fetch?: FetchLike; blockTag?: "latest" | "pending" } = {}): SendChain {
  const url = opts.rpc ?? NETWORK.rpc;
  /** The block the reads ask for. A wallet's own provider answers "latest" from the block its tracker last saw, which can be many seconds old; "pending" is never rewritten to an older block. */
  const tag = opts.blockTag ?? "latest";
  const doFetch = opts.fetch ?? (globalThis.fetch as unknown as FetchLike);
  let id = 0;
  async function rpc<T>(method: string, params: unknown[]): Promise<T> {
    const res = await doFetch(url, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ jsonrpc: "2.0", id: ++id, method, params }) });
    if (!res.ok) throw new Error(`The Ostia RPC answered ${res.status}.`);
    const body = (await res.json()) as { result?: T; error?: { message?: string } };
    if (body.error) throw new Error(`The Ostia RPC refused ${method}: ${body.error.message ?? "no reason given"}.`);
    return body.result as T;
  }
  const call = (to: Address, data: Hex) => rpc<Hex>("eth_call", [{ to, data }, tag]);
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
      const code = await rpc<Hex>("eth_getCode", [address, tag]);
      return code !== "0x" && code.length > 2;
    },
    async gasPrice() { return BigInt(await rpc<Hex>("eth_gasPrice", [])); },
    async balance(address) { return BigInt(await rpc<Hex>("eth_getBalance", [address, tag])); },
    async deposit(address) {
      const data = encodeFunctionData({ abi: EP_ABI, functionName: "balanceOf", args: [address] });
      return decodeFunctionResult({ abi: EP_ABI, functionName: "balanceOf", data: await call(ENTRY_POINT, data) });
    },
    async estimateCall(from, to, value, data) {
      try {
        const gas = await rpc<Hex>("eth_estimateGas", [{ from, to, value: `0x${value.toString(16)}`, data }]);
        return BigInt(gas);
      } catch { return null; }
    },
  };
}
