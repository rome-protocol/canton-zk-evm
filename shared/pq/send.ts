// Sends calls from a post-quantum account: reads what an operation needs, builds it (operation.ts), checks the account can pay, signs it with the held ML-DSA-65 key and sends it to the bundler.
// Nothing here belongs to one app: any dapp can reuse it with their own chain reads, bundler and key.
import { formatEther, type Address, type Hex } from "viem";
import { signHash } from "./account.ts";
import { makeBundler, type Bundler, type UserOpReceipt, revertWords } from "./bundler.ts";
import { makeChain, type SendChain } from "./chain.ts";
import { ENTRY_POINT, CHAIN_ID } from "./ostia.ts";
import { buildOperation, callGasLimit, requiredPrefund, totalValue } from "./operation.ts";
import { toHex, type PqKey } from "./signer.ts";
import { packUserOp, userOpHash, type Execution, type UserOp } from "./userop.ts";

/** A call of the operation, with the gas to assume for it when the node cannot estimate it. */
export interface SendCall extends Execution { gas?: bigint }

export interface SendDeps {
  chain: SendChain;
  bundler: Bundler;
  account: Address;
  /** The unlocked key, or null while the signer is locked. */
  key: () => PqKey | null;
}

export const defaultDeps = (account: Address, key: () => PqKey | null, o: { rpc?: string; bundler?: string } = {}): SendDeps => ({ chain: makeChain(o.rpc ? { rpc: o.rpc } : {}), bundler: makeBundler(o.bundler ? { url: o.bundler } : {}), account, key });

export interface Prepared { op: UserOp; prefund: bigint; value: bigint; balance: bigint; /** The account's deposit at the EntryPoint. */ deposit: bigint; deployed: boolean }

/** What the EntryPoint takes from the account's balance for the prefund: the deposit pays first, the balance only the rest. */
export const fromBalance = (prefund: bigint, deposit: bigint): bigint => (prefund > deposit ? prefund - deposit : 0n);

/** Reads the account's nonce, code, balance, EntryPoint deposit and the gas price, estimates each call from the account, and builds the unsigned operation. */
export async function prepareOperation(d: SendDeps, calls: readonly SendCall[]): Promise<Prepared> {
  const key = d.key();
  if (!key) throw new Error("The post-quantum signer is locked. Unlock it and try again.");
  const [nonce, deployed, gasPrice, balance, deposit, estimates] = await Promise.all([
    d.chain.nonce(d.account), d.chain.hasCode(d.account), d.chain.gasPrice(), d.chain.balance(d.account), d.chain.deposit(d.account),
    Promise.all(calls.map((c) => d.chain.estimateCall(d.account, c.to, c.value, c.data))),
  ]);
  const op = buildOperation({ account: d.account, publicKey: toHex(key.publicKey), deployed, nonce, calls, callGas: callGasLimit(estimates, calls.map((c) => c.gas ?? 0n)), gasPrice });
  return { op, prefund: requiredPrefund(op), value: totalValue(calls), balance, deposit, deployed };
}

/** tROME for a message: up to 4 decimals, no trailing zeros. */
export const troMe = (wei: bigint): string => { const [w, f = ""] = formatEther(wei).split("."); const frac = f.slice(0, 4).replace(/0+$/, ""); return `${w}${frac ? `.${frac}` : ""} tROME`; };

export interface SendProgress { /** The operation was signed and the bundler took it; the wait for its block begins. */ sent?(): void }
export interface Sent { userOpHash: Hex; transactionHash: Hex; receipt: UserOpReceipt }

/** Signs and sends the calls as ONE operation (several calls are one batch execute) and waits for its block. Gives the transaction hash of the bundle; throws plain words when it cannot be paid, is refused, or the account's call reverted. */
export async function sendCalls(d: SendDeps, calls: readonly SendCall[], progress: SendProgress = {}): Promise<Sent> {
  const p = await prepareOperation(d, calls);
  const need = fromBalance(p.prefund, p.deposit) + p.value;
  if (p.balance < need) throw new Error(`Not enough tROME for the network fee: this needs about ${troMe(need)}, the account holds ${troMe(p.balance)}${p.deposit > 0n ? ` plus a fee deposit of ${troMe(p.deposit)}` : ""}. Add tROME and try again.`);
  const key = d.key();
  if (!key) throw new Error("The post-quantum signer is locked. Unlock it and try again.");
  const hash = userOpHash(packUserOp(p.op), ENTRY_POINT, CHAIN_ID);
  const op: UserOp = { ...p.op, signature: signHash(key, hash) };
  const sentHash = await d.bundler.send(op, ENTRY_POINT);
  progress.sent?.();
  // The bundler's answer is the operation's hash; if it names another (a front that hashes differently), its receipt is looked for too, and ours first.
  const receipt = await d.bundler.wait(sentHash.toLowerCase() === hash.toLowerCase() ? hash : [hash, sentHash]);
  if (!receipt.success) throw new Error(revertWords(receipt.reason));
  return { userOpHash: hash, transactionHash: receipt.transactionHash, receipt };
}

/** What must stay in the account's balance when it sends all its tROME: the prefund of an operation with this much call gas at the current gas price (a first use needs more), less the account's deposit at the EntryPoint. */
export async function feeReserve(d: SendDeps, callGas: bigint): Promise<bigint> {
  const [deployed, gasPrice, deposit] = await Promise.all([d.chain.hasCode(d.account), d.chain.gasPrice(), d.chain.deposit(d.account)]);
  const op = buildOperation({ account: d.account, publicKey: "0x", deployed, nonce: 0n, calls: [{ to: d.account, value: 0n, data: "0x" }], callGas: callGasLimit([null], [callGas]), gasPrice });
  return fromBalance(requiredPrefund(op), deposit);
}
