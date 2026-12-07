// A small client for the public bundler (Ostia's /bundler front): send an operation, read its receipt, wait for it with a bound. Every error is mapped to words a person can read.
// The operation goes out in the v0.7+ field names (factory and factoryData for the init code); the front takes those and the v0.6 shape alike.
import { decodeAbiParameters, getAddress, isHex, type Address, type Hex } from "viem";
import type { FetchLike } from "./chain.ts";
import { BUNDLER_URL } from "./ostia.ts";
import type { UserOp } from "./userop.ts";

/** The operation as eth_sendUserOperation takes it (EntryPoint v0.7 and later, unpacked, no paymaster). */
export interface BundlerOp {
  sender: string; nonce: string; factory?: Address; factoryData?: Hex; callData: string;
  callGasLimit: string; verificationGasLimit: string; preVerificationGas: string; maxFeePerGas: string; maxPriorityFeePerGas: string; signature: string;
}

export function toBundlerOp(op: UserOp): BundlerOp {
  if (op.paymasterAndData !== "0x") throw new Error("This account uses no paymaster.");
  const out: BundlerOp = {
    sender: op.sender, nonce: op.nonce, callData: op.callData, callGasLimit: op.callGasLimit, verificationGasLimit: op.verificationGasLimit,
    preVerificationGas: op.preVerificationGas, maxFeePerGas: op.maxFeePerGas, maxPriorityFeePerGas: op.maxPriorityFeePerGas, signature: op.signature,
  };
  if (op.initCode !== "0x") {
    if (!isHex(op.initCode) || op.initCode.length < 42) throw new Error("The init code is too short.");
    out.factory = getAddress(op.initCode.slice(0, 42));
    out.factoryData = `0x${op.initCode.slice(42)}`;
  }
  return out;
}

/** What the bundler says of an operation that is in a block. `success` false means the account's call reverted (`reason` is its revert data, or a message); the fee was paid. */
export interface UserOpReceipt { userOpHash: Hex; success: boolean; reason: string; transactionHash: Hex; actualGasCost: bigint }

export class BundlerError extends Error {
  readonly code: number | undefined;
  constructor(message: string, code?: number) { super(message); this.name = "BundlerError"; this.code = code; }
}

const LIMITING = "The bundler is limiting this account for now (a new account's first use is accepted once every 10 minutes). Try again in a few minutes.";
const first = (s: string): string => { const l = s.split("\n")[0]!.trim(); return l.length > 160 ? `${l.slice(0, 157)}...` : l; };

/** The bundler's error (JSON-RPC code and message) in plain words: a throttle (-32504), no tROME for the fee (AA21), a pending earlier operation (AA25), a refused signature (AA24), an account that could not be made (AA10, AA13, AA14); anything else, its first line. */
export function plainBundlerMessage(code: number | undefined, message: string): string {
  if (code === -32504 || /throttl|too many requests|rate.?limit/i.test(message)) return LIMITING;
  if (/AA21|prefund|insufficient funds|insufficient balance/i.test(message)) return "Not enough tROME in the account for the network fee. Add tROME and try again.";
  if (/AA25|invalid account nonce/i.test(message)) return "Another operation of this account is still being processed. Wait a few seconds, then try again.";
  if (/AA24|AA34|signature (error|not|invalid)|invalid signature/i.test(message) || code === -32507) return "The signature was not accepted.";
  if (/AA10|AA13|AA14/.test(message)) return "The account could not be created. Nothing was spent. Try again in a few minutes.";
  if (/underpriced/i.test(message)) return "The network fee moved. Try again.";
  return first(message) || "The bundler refused the operation.";
}

/** A revert reason in plain words: Error(string) decoded; readable text as it is; a custom error by its 4-byte selector; none as "The call reverted." */
export function revertWords(reason: string): string {
  if (!reason || reason === "0x") return "The call reverted with no reason given.";
  if (!reason.startsWith("0x")) return first(reason);
  if (reason.startsWith("0x08c379a0")) {
    try { return first(decodeAbiParameters([{ type: "string" }], `0x${reason.slice(10)}`)[0]); } catch { /* the selector below */ }
  }
  return `The call reverted (${reason.slice(0, 10)}).`;
}

export interface Bundler {
  /** Sends the signed operation; gives its hash. */
  send(op: UserOp, entryPoint: Address): Promise<Hex>;
  /** The receipt, or null while the operation is not in a block. */
  receipt(hash: Hex): Promise<UserOpReceipt | null>;
  /** Polls the receipt every `pollMs` until it is there (of any of the hashes given); after `timeoutMs` it gives up with plain words (the operation may still land). */
  wait(hash: Hex | readonly Hex[], o?: { timeoutMs?: number; pollMs?: number }): Promise<UserOpReceipt>;
}

export interface BundlerOptions { url?: string; fetch?: FetchLike; sleep?: (ms: number) => Promise<void>; now?: () => number }

export function makeBundler(opts: BundlerOptions = {}): Bundler {
  const url = opts.url ?? BUNDLER_URL;
  const doFetch = opts.fetch ?? (globalThis.fetch as unknown as FetchLike);
  const sleep = opts.sleep ?? ((ms: number) => new Promise<void>((r) => setTimeout(r, ms)));
  const now = opts.now ?? (() => Date.now());
  let id = 0;
  async function rpc<T>(method: string, params: unknown[]): Promise<T> {
    let res;
    try { res = await doFetch(url, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ jsonrpc: "2.0", id: ++id, method, params }) }); }
    catch { throw new BundlerError("The bundler could not be reached. Check your connection, then try again."); }
    if (res.status === 429) throw new BundlerError(LIMITING, -32504);
    if (!res.ok) throw new BundlerError(`The bundler answered ${res.status}. Try again in a moment.`);
    const body = (await res.json().catch(() => ({}))) as { result?: T; error?: { code?: number; message?: string } };
    if (body.error) throw new BundlerError(plainBundlerMessage(body.error.code, body.error.message ?? ""), body.error.code);
    return body.result as T;
  }
  const receipt = async (hash: Hex): Promise<UserOpReceipt | null> => {
    const r = await rpc<{ success?: boolean; reason?: string; actualGasCost?: string; receipt?: { transactionHash?: Hex } } | null>("eth_getUserOperationReceipt", [hash]);
    if (!r) return null;
    const tx = r.receipt?.transactionHash;
    if (!tx) return null;
    return { userOpHash: hash, success: r.success !== false, reason: r.reason ?? "", transactionHash: tx, actualGasCost: r.actualGasCost ? BigInt(r.actualGasCost) : 0n };
  };
  return {
    send: (op, entryPoint) => rpc<Hex>("eth_sendUserOperation", [toBundlerOp(op), entryPoint]),
    receipt,
    async wait(hash, o = {}) {
      const timeoutMs = o.timeoutMs ?? 180_000, pollMs = o.pollMs ?? 2_000;
      const since = now();
      const hashes = typeof hash === "string" ? [hash] : hash;
      for (;;) {
        for (const h of hashes) { const r = await receipt(h); if (r) return r; }
        if (now() - since >= timeoutMs) throw new BundlerError(`Sent, but not seen in a block after ${Math.round(timeoutMs / 60_000)} minutes. Check the explorer before sending again.`);
        await sleep(pollMs);
      }
    },
  };
}
