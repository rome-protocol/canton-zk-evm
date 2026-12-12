import type { BlockListItem } from "../api.ts";
import { usualProof } from "../stats.ts";

/** What `GET /api/faucet` says. Amounts are whole numbers as decimal strings, in the coin's smallest unit. */
export interface FaucetInfo {
  on: boolean; address: string | null; balance: string | null; amount: string; perAddressSeconds: number;
  perIpSeconds?: number; maxPerHour?: number;
  /** True when the faucet gives each address its coins once, ever; `perAddressSeconds` then says nothing. Absent from a server that does not say it. */
  oncePerAddress?: boolean;
  /** True when a limit by network is on, so the page names the data it comes from. Absent from a server that does not say it. */
  networkLimits?: boolean;
  /** Where an address that already got its coins is sent (the Swap), or null. Absent from a server that does not say it. */
  swapUrl?: string | null;
  /** How many requests are waiting for a batch. */
  queue?: number;
  /** The final head the balance was read at; null when none could be named (the balance is then the newest block's, which may not be final). Absent from a server that does not say it. */
  balanceBlock?: number | null;
  /** The most payouts that go in one block. */
  batch?: number;
  /** Payouts sent since 00:00 UTC, how many of those are final, and how many are in a block being proven now. Each is null where the faucet cannot count them, and absent from a server that does not say it. */
  sentToday?: number | null;
  finalToday?: number | null;
  beingProven?: number | null;
  /** The builder grant (sign in with GitHub for a larger amount): on or off, and its amount (smallest unit), period, minimum account age and daily cap. Absent from a server that does not say it. */
  builder?: { on: boolean; amount: string | null; perAccountSeconds: number | null; minAccountAgeDays: number | null; maxPerDay: number | null };
  /**
   * What a Quantum Safe account gets (smallest unit), when the faucet gives it another amount: on or off, and the amount. `url` is the Swap's Quantum Safe page, where the account's key signs its claim, or null;
   * `transferGas` is the gas of a transfer of that amount to a Quantum Safe account (a decimal string), or null when the explorer cannot say. Absent otherwise.
   */
  quantum?: { on: boolean; amount: string; url?: string | null; transferGas?: string | null };
  /** The human check, when the faucet asks for one: the script to load and the key to give it. */
  captcha?: { siteKey: string; scriptUrl: string; widgetClass: string; action?: string | null } | null;
  /** The one-time pass this opening of the page is given, when the faucet asks for one: the widget's cData, and sent back with the claim. Absent when the faucet asks for none. */
  pagePass?: string;
}

/** Where a ticket is: waiting for a batch, sent and not final, final on Canton, or failed. */
export interface Ticket {
  ticket: string;
  status: "queued" | "sent" | "final" | "failed";
  position: number | null;
  to: string;
  amount: string;
  hash: string | null;
  /** The tracker's word for a sent transfer: pending or proving. */
  state: string | null;
  block: number | null;
  reason: string | null;
}

/** The ways a request for coin can end. `waitSeconds` is the answer's Retry-After, or null when it gave none. */
export type CoinResult =
  | { kind: "queued"; ticket: string; position: number; to: string; amount: string }
  | { kind: "limit"; which: "address" | "ip" | "hour" | "checks"; waitSeconds: number | null; message: string }
  | { kind: "once"; message: string; swapUrl: string | null }
  | { kind: "blocked"; message: string; signIn: string | null }
  | { kind: "full"; waitSeconds: number | null; message: string }
  | { kind: "captcha"; message: string }
  | { kind: "problem"; message: string };

/** What reading a ticket gives: its state, or that the explorer does not know it, or that it could not be asked just now. */
export type TicketResult = { kind: "ticket"; ticket: Ticket } | { kind: "unknown" } | { kind: "unreachable" };

/** A payout from the faucet's address that is final: its transaction, who got it, the block and the time (seconds). */
export interface RecentSend { hash: string; to: string; block: number; timestamp: number }

/** What the transaction route says of a request's transfer: its nonce and the times it was taken into the pool, began to be proven, and became final. Each is null where it is not served. */
export interface TxTimes { nonce: number | null; acceptedAt: string | null; proofStartedAt: string | null; finalAt: string | null }

/** What asking for a message to sign gives: the message, or what to show instead. */
export type ChallengeResult = { kind: "message"; message: string } | { kind: "problem"; message: string };

export interface FaucetClient {
  /** Throws an Error with a message fit to show when the faucet's information cannot be read. */
  info(): Promise<FaucetInfo>;
  /** The message the wallet of this address signs to claim as a regular wallet. Never throws. */
  challenge(address: string): Promise<ChallengeResult>;
  /** Never throws: every outcome is a result. `message` is what `challenge` gave and `signature` the wallet's signature of it; `captcha` is the human check's token, when the faucet asks for one, and `pagePass` the page's pass, when the faucet gave one. */
  claim(message: string, signature: string, captcha?: string, pagePass?: string): Promise<CoinResult>;
  /** Never throws. */
  ticket(id: string): Promise<TicketResult>;
  /** The newest final payouts from the faucet's address, newest first; null when they cannot be read just now. Never throws. */
  recent?(faucet: string, limit: number): Promise<RecentSend[] | null>;
  /** The newest final block's base fee in wei, or null when it cannot be read. Never throws. */
  baseFee?(): Promise<string | null>;
  /** The nonce and lifecycle times of a transaction, or null when it cannot be read. Never throws. */
  txTimes?(hash: string): Promise<TxTimes | null>;
  /** The proof time the newest blocks usually take (10th to 90th percentile), or null when too few blocks have one. Never throws. */
  usualProof?(): Promise<{ lowMs: number; highMs: number } | null>;
  /** The time Canton usually takes to commit a block, in ms: the median of the last hour's stats summary (the figure the home page shows), or of the last day's when the hour has none, or null when it is not served. Never throws. */
  usualCommitMs?(): Promise<number | null>;
}

const UNREACHABLE = "The explorer cannot be reached. Try again in a moment.";
const UNREADABLE = "The explorer did not answer in a way this page can read.";

async function read(fetchFn: typeof fetch, path: string, init?: RequestInit): Promise<{ status: number; body: Record<string, unknown>; wait: number | null } | null> {
  let response: Response;
  try {
    response = await fetchFn(path, init);
  } catch {
    return null;
  }
  const header = response.headers.get("Retry-After");
  const wait = header !== null && /^\d+$/.test(header) ? Number(header) : null;
  try {
    const body = await response.json();
    return typeof body === "object" && body !== null ? { status: response.status, body: body as Record<string, unknown>, wait } : { status: response.status, body: {}, wait };
  } catch {
    return { status: response.status, body: {}, wait };
  }
}

const message = (body: Record<string, unknown>, fallback: string) => (typeof body.error === "string" && body.error ? body.error : fallback);
const STATUSES = ["queued", "sent", "final", "failed"];

export function createFaucetClient(fetchFn: typeof fetch = (...args) => fetch(...args)): FaucetClient {
  return {
    async info() {
      const answer = await read(fetchFn, "/api/faucet");
      if (!answer) throw new Error(UNREACHABLE);
      if (answer.status !== 200) throw new Error(message(answer.body, UNREADABLE));
      return answer.body as unknown as FaucetInfo;
    },

    async challenge(address) {
      const answer = await read(fetchFn, `/api/faucet/challenge?address=${encodeURIComponent(address)}&kind=regular`);
      if (!answer) return { kind: "problem", message: UNREACHABLE };
      return answer.status === 200 && typeof answer.body.message === "string" ? { kind: "message", message: answer.body.message } : { kind: "problem", message: message(answer.body, UNREADABLE) };
    },

    async claim(signed, signature, captcha, pagePass) {
      const answer = await read(fetchFn, "/api/faucet", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ message: signed, signature, ...(captcha ? { captcha } : {}), ...(pagePass ? { pagePass } : {}) }) });
      if (!answer) return { kind: "problem", message: UNREACHABLE };
      const { status, body, wait } = answer;
      if (status === 202) {
        return typeof body.ticket === "string" && typeof body.position === "number" && typeof body.to === "string" && typeof body.amount === "string"
          ? { kind: "queued", ticket: body.ticket, position: body.position, to: body.to, amount: body.amount }
          : { kind: "problem", message: UNREADABLE };
      }
      if (status === 429 && body.reason === "once") {
        // The answer to an address that already got its coins has no wait. A link is kept only if it is an https address.
        return { kind: "once", message: message(body, "This address already got its coins from the faucet."), swapUrl: typeof body.swapUrl === "string" && /^https:\/\//.test(body.swapUrl) ? body.swapUrl : null };
      }
      if (status === 403 && body.reason === "network-blocked") {
        // The way to the GitHub sign-in is kept only as the explorer's own start path.
        return { kind: "blocked", message: message(body, "The faucet is not available from your network."), signIn: typeof body.signIn === "string" && /^\/api\/faucet\/github\/start\?address=0x[0-9a-f]{40}$/.test(body.signIn) ? body.signIn : null };
      }
      if (status === 429) {
        const which = body.reason === "net" ? "ip" : body.reason === "address" || body.reason === "ip" || body.reason === "checks" ? body.reason : "hour";   // a network's limit is a per-client one, as the page words it
        return { kind: "limit", which, waitSeconds: wait, message: message(body, "Try again later.") };
      }
      if (status === 503 && body.reason === "queue") return { kind: "full", waitSeconds: wait, message: message(body, "The line is full. Try again in a little while.") };
      // A claim without a good page pass is worded and shown like a human check that was not passed.
      if (status === 403 && (body.reason === "captcha" || body.reason === "page-pass")) return { kind: "captcha", message: message(body, "Complete the human check first.") };
      return { kind: "problem", message: message(body, UNREADABLE) };
    },

    async ticket(id) {
      const answer = await read(fetchFn, `/api/faucet/ticket/${encodeURIComponent(id)}`);
      if (!answer) return { kind: "unreachable" };
      if (answer.status === 404) return { kind: "unknown" };
      const t = answer.body;
      if (answer.status !== 200 || typeof t.ticket !== "string" || !STATUSES.includes(t.status as string)) return { kind: "unreachable" };
      return { kind: "ticket", ticket: t as unknown as Ticket };
    },

    async recent(faucet, limit) {
      // Only what the faucet sent: the same address's incoming transfers (a top-up) are not payouts, so the route is asked for the sent ones, and the sender is checked again below.
      const answer = await read(fetchFn, `/api/addresses/${encodeURIComponent(faucet)}/txs?direction=sent&limit=${Math.min(50, limit)}`);
      const items = answer?.status === 200 && Array.isArray(answer.body.items) ? (answer.body.items as unknown[]) : null;
      if (!items) return null;
      const sends: RecentSend[] = [];
      for (const t of items as Record<string, unknown>[]) {
        if (typeof t.hash === "string" && typeof t.from === "string" && t.from.toLowerCase() === faucet.toLowerCase() && typeof t.to === "string" && typeof t.block === "number" && typeof t.timestamp === "number") {
          sends.push({ hash: t.hash, to: t.to, block: t.block, timestamp: t.timestamp });
        }
      }
      return sends.slice(0, limit);
    },

    async txTimes(hash) {
      const answer = await read(fetchFn, `/api/txs/${encodeURIComponent(hash)}`);
      if (answer?.status !== 200) return null;
      const l = typeof answer.body.lifecycle === "object" && answer.body.lifecycle !== null ? (answer.body.lifecycle as Record<string, unknown>) : {};
      const when = (v: unknown) => (typeof v === "string" && /^\d{4}-\d\d-\d\dT[\d:.]+Z$/.test(v) ? v : null);
      return { nonce: typeof answer.body.nonce === "number" ? answer.body.nonce : null, acceptedAt: when(l.acceptedAt), proofStartedAt: when(l.proofStartedAt), finalAt: when(l.finalAt) };
    },

    async usualProof() {
      const answer = await read(fetchFn, "/api/blocks?limit=10");
      return answer?.status === 200 && Array.isArray(answer.body.items) ? usualProof(answer.body.items as BlockListItem[]) : null;
    },

    async usualCommitMs() {
      // The last hour's median, as the home page shows it; when the chain made no block in that hour, the day's.
      for (const window of ["1h", "24h"]) {
        const answer = await read(fetchFn, `/api/stats/summary?window=${window}`);
        const c = answer?.status === 200 ? (answer.body.commitTime as Record<string, unknown> | null | undefined) : null;
        if (typeof c?.median === "number" && Number.isFinite(c.median) && c.median >= 0) return Math.round(c.median * 1000);
      }
      return null;
    },

    async baseFee() {
      const answer = await read(fetchFn, "/api/blocks?limit=1");
      const first = answer?.status === 200 && Array.isArray(answer.body.items) ? (answer.body.items[0] as Record<string, unknown> | undefined) : undefined;
      return typeof first?.baseFee === "string" && /^\d+$/.test(first.baseFee) ? first.baseFee : null;
    },
  };
}
