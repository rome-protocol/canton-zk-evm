// The words for the person: an error already in plain words, and what a failed read or a failed send says.

/** An error whose message is already in plain words for the person. */
export class Plain extends Error {}

export const READ_FAILED = "The network could not be read. Check your connection, then press Refresh.";
export const SEND_LIMIT = "The public Ostia RPC limits sends to 60 an hour and 20 at once for each network address. Wait a few minutes and try again.";
const isLimit = (code: number | undefined, message: string): boolean => code === -32005 || /rate.?limit|too many|429|send limit|throttl/i.test(message);
const first = (s: string): string => { const l = s.split("\n")[0]!.trim(); return l.length > 160 ? `${l.slice(0, 157)}...` : l; };

/** An error of a read (a balance, a screen) in plain words: the network could not be read. The send limit is never the reason of a read. */
export function plainReadError(e: unknown): string {
  if (e instanceof Plain) return e.message;
  const code = (e as { code?: unknown } | null)?.code;
  if (code === 4001) return "Cancelled in MetaMask. Nothing was sent.";
  return READ_FAILED;
}

/**
 * An error of a send in plain words: MetaMask's refusal, the public RPC's send limit, an account that does not cover the fee and the amount, an earlier send still pending, a fee the network refused.
 * `refusedSend` is true only for the node's refusal of the send itself (eth_sendRawTransaction): only that gets the send-limit message; a limit met while reading says the network could not be read.
 */
export function plainSendError(e: unknown, refusedSend = true): string {
  const o = e as { message?: unknown; code?: unknown };
  const message = typeof o?.message === "string" ? o.message : String(e);
  const code = typeof o?.code === "number" ? o.code : undefined;
  if (code === 4001 || /user rejected|user denied/i.test(message)) return "Cancelled in MetaMask. Nothing was sent.";
  if (isLimit(code, message)) return refusedSend ? SEND_LIMIT : READ_FAILED;
  if (/does not cover|insufficient funds|exceeds balance|insufficient balance/i.test(message)) return "The account does not hold enough tROME for this send and its network fee. Add tROME and send again.";
  if (/nonce|already known|replacement/i.test(message)) return "The account's earlier send is still being processed. Wait a few seconds, then send again.";
  if (/max fee|max_fee|underpriced|below the pool's minimum/i.test(message)) return "The network refused the fee of this send, which moves with the network. Send again: the fee is read again.";
  return first(message) || "The send failed.";
}

/** What a receipt says of a transaction: it was mined and its status is 1, or it was mined and failed (its network fee was used). */
export const receiptOutcome = (r: { status?: string }): { ok: true } | { ok: false; reason: string } =>
  BigInt(r.status ?? "0x1") === 0n ? { ok: false, reason: "The transaction was mined but failed: a call in it did not go through. The network fee was used. The explorer shows the details." } : { ok: true };
