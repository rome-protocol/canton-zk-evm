// The ERC-20 reads and the transfer and approve calls the Snap needs.
import { decodeAbiParameters, encodeFunctionData, getAddress, hexToString, type Address, type Hex } from "viem";
import { READ_TAG, type Token } from "./config.ts";
import type { Rpc } from "./rpc.ts";

export const ERC20_ABI = [
  { type: "function", name: "balanceOf", stateMutability: "view", inputs: [{ name: "owner", type: "address" }], outputs: [{ type: "uint256" }] },
  { type: "function", name: "transfer", stateMutability: "nonpayable", inputs: [{ name: "to", type: "address" }, { name: "amount", type: "uint256" }], outputs: [{ type: "bool" }] },
  { type: "function", name: "approve", stateMutability: "nonpayable", inputs: [{ name: "spender", type: "address" }, { name: "amount", type: "uint256" }], outputs: [{ type: "bool" }] },
] as const;

const call = (rpc: Rpc, to: Address, data: Hex, tag: string = "latest") => rpc.request<Hex>("eth_call", [{ to, data }, tag]);

export async function tokenBalance(rpc: Rpc, contract: Address, holder: Address): Promise<bigint> {
  const out = await call(rpc, contract, encodeFunctionData({ abi: ERC20_ABI, functionName: "balanceOf", args: [holder] }), READ_TAG);
  return BigInt(out);
}

export const encodeTransfer = (to: Address, amount: bigint): Hex => encodeFunctionData({ abi: ERC20_ABI, functionName: "transfer", args: [to, amount] });
export const encodeApprove = (spender: Address, amount: bigint): Hex => encodeFunctionData({ abi: ERC20_ABI, functionName: "approve", args: [spender, amount] });

/** The symbol and decimals of the token at an address, or null when it does not answer like an ERC-20 token. */
export async function readToken(rpc: Rpc, address: Address): Promise<Token | null> {
  try {
    const dec = await call(rpc, address, "0x313ce567");
    if (dec === "0x" || dec.length < 66) return null;
    const decimals = Number(BigInt(dec));
    if (!Number.isInteger(decimals) || decimals > 77) return null;
    let symbol = "TOKEN";
    try {
      const raw = await call(rpc, address, "0x95d89b41");
      if (raw.length >= 130) symbol = decodeAbiParameters([{ type: "string" }], raw)[0] || symbol;
      else if (raw.length === 66) symbol = hexToString(raw, { size: 32 }).replace(/\0+$/g, "") || symbol;
    } catch { /* an unreadable symbol does not make it a different token */ }
    return { symbol: symbol.replace(/[^A-Za-z0-9._-]/g, "").slice(0, 12) || "TOKEN", address: getAddress(address), decimals };
  } catch { return null; }
}
