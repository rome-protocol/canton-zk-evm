/** A chain as functions, for the tests: what each contract answers to each call by name. A name a contract does not have reverts, as a contract without the function does; an address with no contract answers nothing. */
import { decodeFunctionData, encodeFunctionResult } from "viem";
import { RethError } from "../reth.ts";
import { ABI, type Caller } from "./reads.ts";

export type Fns = Record<string, (...args: any[]) => unknown>; // eslint-disable-line @typescript-eslint/no-explicit-any
export const A = (n: number): string => "0x" + n.toString(16).padStart(2, "0").repeat(20);

export function fakeChain(contracts: Record<string, Fns>, seen: string[] = []): Caller {
  return async (to, data) => {
    const c = contracts[to.toLowerCase()];
    if (!c) return "0x";
    let call;
    try { call = decodeFunctionData({ abi: ABI, data: data as `0x${string}` }); } catch { throw new RethError("execution reverted", true); }
    seen.push(`${to.toLowerCase()}:${call.functionName}`);
    const f = c[call.functionName];
    if (!f) throw new RethError("execution reverted", true);
    return encodeFunctionResult({ abi: ABI, functionName: call.functionName, result: f(...(call.args ?? [])) } as never);
  };
}
