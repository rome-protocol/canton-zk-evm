// A send from the quantum account: the one place a frame transaction is read for, shown, signed and sent. The home page and the Swap page's handler both come here.
// The account pays its own fee, so the send reads the account's balance and nothing of any other address, and no ECDSA key signs anything.
import type { JSXElement } from "@metamask/snaps-sdk/jsx";
import { formatUnits, toHex, type Address, type Hex } from "viem";
import { buildSend, directAddress, directKey, unsignedSend, type Level } from "../../shared/pq/frame.ts";
import { FALLBACK_GAS, MIN_TIP, READ_TAG } from "./config.ts";
import { Plain, plainSendError } from "./plain.ts";
import { review } from "./review.tsx";
import { requireOstia, type Rpc } from "./rpc.ts";

/** A call to make from the account; `gas` is for the call the node cannot estimate. */
export interface Request { to: Address; value: bigint; data: Hex; gas?: bigint }
export interface Deps { rpc: Rpc; confirm(content: JSXElement): Promise<boolean> }

/** One send at a time, from the first read to the node's answer: a sender has one transaction pending, and the home page and the handler share this. */
let busy = false;

/**
 * Reads what the send needs, refuses in plain words when the account cannot pay it, shows the decoded send and asks, and only on Approve signs the same send and gives it to the node.
 * Gives the transaction's hash once the node accepts it (the receipt is not waited for), or null when the person rejects: then nothing was signed.
 */
export async function frameSend(d: Deps, a: { seed: Uint8Array; level: Level; calls: Request[] }): Promise<Hex | null> {
  if (busy) throw new Plain("A send is already running. Wait for it to finish, then send again.");
  busy = true;
  let key: ReturnType<typeof directKey> | undefined;
  try {
    await requireOstia(d.rpc);
    key = directKey(a.seed, a.level);
    const account = directAddress(a.level, key.publicKey);
    const read = <T>(method: string, params: unknown[]) => d.rpc.request<T>(method, params);
    const [nonce, block, gasPrice, balance, gas] = await Promise.all([
      read<Hex>("eth_getTransactionCount", [account, READ_TAG]),
      read<{ baseFeePerGas: Hex }>("eth_getBlockByNumber", ["latest", false]),
      read<Hex>("eth_gasPrice", []),
      read<Hex>("eth_getBalance", [account, READ_TAG]),
      Promise.all(a.calls.map((c) => read<Hex>("eth_estimateGas", [{ from: account, to: c.to, value: toHex(c.value), data: c.data }]).then((g) => (BigInt(g) * 13n) / 10n, () => c.gas ?? FALLBACK_GAS))),
    ]);
    // MetaMask lets a Snap call eth_gasPrice but not eth_maxPriorityFeePerGas: the node's tip is its gas price less the base fee.
    const baseFee = BigInt(block.baseFeePerGas), tip = BigInt(gasPrice) - baseFee;
    const send = { level: a.level, nonce: BigInt(nonce), baseFee, tip: tip > MIN_TIP ? tip : MIN_TIP, calls: a.calls.map((c, i) => ({ to: c.to, value: c.value, data: c.data, gas: gas[i]! })) };
    const tx = unsignedSend({ ...send, publicKey: key.publicKey });
    const need = tx.maxFee + a.calls.reduce((n, c) => n + c.value, 0n);
    if (BigInt(balance) < need) throw new Plain(`The account does not hold enough tROME for this send: it needs up to ${formatUnits(need, 18)} tROME (the amount and the most the network fee can be), and it holds ${formatUnits(BigInt(balance), 18)}. Add tROME to the account and send again.`);
    if (!(await d.confirm(await review(d.rpc, { account, level: a.level, tx })))) return null;
    await requireOstia(d.rpc); // the person may have switched networks while the confirmation was open
    try { return await read<Hex>("eth_sendRawTransaction", [buildSend({ ...send, key }).raw]); }
    catch (e) { throw new Plain(plainSendError(e)); }
  } finally { key?.signingKey.fill(0); busy = false; }
}
