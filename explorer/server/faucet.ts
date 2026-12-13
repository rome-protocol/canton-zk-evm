import { createHmac, randomBytes, timingSafeEqual } from "node:crypto";
import { readFileSync } from "node:fs";
import { concat, hashMessage, keccak256, recoverMessageAddress, type Hex } from "viem";
import { privateKeyToAccount } from "viem/accounts";
import { ConfigError } from "./config.ts";
import { directAddress, directLevel } from "./direct-account.ts";
import { alwaysLeader, type Leader } from "./leader.ts";
import { backTo, createSignIn, type BuilderInfo, type BuilderOptions, type BuilderRedirect, type SignIn } from "./faucet-builder.ts";
import { claimKey, ERC1271_MAGIC, isValidSignatureCall, issueChallenge, readChallenge } from "./faucet-claim.ts";
import { fileFaucetStore, type ClaimRefusal, type FaucetState, type FaucetStore, type Refused } from "./faucet-store.ts";
import type { QuantumRest } from "./rest/quantum-rest.ts";
import { RethError, type Reth } from "./reth.ts";
import type { Tracker } from "./tracker.ts";

/** A plain transfer of the native coin costs exactly this much gas. */
export const FAUCET_GAS = 21000n;
/** A payout to a recipient that holds code (a Quantum Safe account is a contract whose receive needs more than a plain transfer) takes its gas from reth's estimate for that transfer, times this fraction. */
const GAS_MARGIN = { num: 6n, den: 5n };
/** reth's refusal of an estimate for a sender that cannot pay the value (answered as "EVM error: OutOfFunds" on the public TestNet). */
const OUT_OF_FUNDS = /OutOfFunds|insufficient funds/i;
/** The most gas reth may estimate for such a payout. A request whose transfer is estimated above it is refused, as when the faucet is empty. */
export const FAUCET_GAS_CAP = 100_000n;

const ADDRESS = /^0x[0-9a-f]{40}$/;
/** 0x and whole bytes of hex. */
const BYTES = /^0x([0-9a-fA-F]{2})+$/;
/** What an ML-DSA precompile answers for a signature it accepts: the 32-byte word 1. */
const ONE_WORD = "0x" + "00".repeat(31) + "01";

export interface FaucetOptions {
  /** The faucet's private key, or null to turn the faucet off. */
  key: Hex | null;
  chainId: number;
  amountWei: bigint;
  perAddressSeconds: number;
  /** One drip per address, ever, for a plain request: `perAddressSeconds` then does not apply to it. With a database, an address also counts as used when the transactions the indexer wrote show a successful transfer of coin to it from the faucet's wallet. Default off. */
  oncePerAddress?: boolean;
  /** The Swap's address, sent with the refusal of an address that already got its coins. Null or absent for none. */
  swapUrl?: string | null;
  /** One request per client address in this many seconds. */
  perIpSeconds: number;
  /** At most this many requests from one IPv6 /48 in the same `perIpSeconds`, on top of the one per /64 (a /48 holds 65,536 /64s). Counted in memory by each instance, so a restart empties it. Default 10. */
  perNetMax?: number;
  /** The most plain requests accepted in any hour, from everyone; builder grants are not counted. */
  maxPerHour: number;
  /**
   * The limits by network (the AS number the client's address belongs to), for a plain request only; a builder grant is never limited by network. `asnOf` finds the AS number of an address in
   * offline data, or null when it has none, and an address with none is never refused by these. `blocked` are the AS numbers that get no plain request; `perHour` (0 is off) is the most plain
   * requests per AS number in a rolling hour. Null or absent: no limit by network.
   */
  network?: { asnOf: (ip: string | undefined) => number | null; blocked: ReadonlySet<number>; perHour: number } | null;
  /** The most transfers sent in one batch. */
  batch: number;
  /** The most requests waiting for a batch. */
  queueMax: number;
  /** Where the limits and the waiting requests are kept: a file, or null for memory only. */
  stateFile: string | null;
  /** Or a store of its own, such as the database. It wins over `stateFile`. */
  store?: FaucetStore | null;
  /** Says whether this instance runs the worker. With one instance, always. With several, the one that holds the lock. */
  leader?: Leader;
  /** Turns a client's address into the keyed hash that is kept in its place. Without one the address is kept as it is, which only a file store does. */
  clientKeyHash?: (clientKey: string) => string;
  /** The builder grant (a GitHub account gets a larger amount), or null/absent for none. */
  builder?: BuilderOptions | null;
  /** A plain request whose address is a Quantum Safe account (made and indexed) gets its own `amountWei` instead of the faucet's; every other rule of a plain request applies. Null or absent: off. */
  quantum?: { amountWei: bigint; accounts: Pick<QuantumRest, "accountsAmong"> } | null;
  /**
   * The page pass (FAUCET_PAGE_PASS=1): the Faucet page is given a one-time pass when it opens (`pagePass()`), hands it to the human check's widget as its cData and sends it with the claim. A plain request
   * is accepted only with a pass that is signed by this faucet, younger than `pagePassSeconds`, never used, and equal to the cData the check says its token carried. It needs the human check and the faucet's key,
   * and without either it does nothing. The builder grant is not asked for one. Default off.
   */
  pagePass?: boolean;
  /** How long a page pass is good for, in seconds. Default 900. */
  pagePassSeconds?: number;
  /** The human check, or null for none. */
  captcha: {
    secret: string; verifyUrl: string; scriptUrl: string; siteKey: string; widgetClass: string;
    /** The host names the check may say the token was solved on. Empty or absent: not checked. */
    hostnames?: string[];
    /** The action the widget carries, which the check must say. Empty or absent: not checked. */
    action?: string;
  } | null;
  reth: Pick<Reth, "balance" | "nonce" | "gasPrice" | "priorityFee" | "sendRaw" | "transaction"> & Partial<Pick<Reth, "block" | "rpc" | "balanceAt" | "code" | "estimateGas">>;
  /** Takes each sent transfer, and says where it is. Without one, a ticket never gets past "sent". */
  tracker?: Pick<Tracker, "track" | "state"> & Partial<Pick<Tracker, "admit">>;
  /** How often the worker looks at the queue. */
  tickMs?: number;
  /** How long the refusal counts are held in memory before they are written (milliseconds). Default 5000. */
  refusalFlushMs?: number;
  /** For the human check's call. A test gives its own. */
  fetch?: typeof fetch;
  /** The time in milliseconds. A test sets its own. */
  now?: () => number;
}

export interface FaucetAnswer { status: number; body: unknown; headers?: Record<string, string> }

/** What the faucet page shows about the faucet itself. */
export interface FaucetInfo {
  on: boolean; address: string | null; balance: string | null;
  /** The final head the balance was read at; null when reth cannot name one, and then the balance is the newest block's, which may not be final. */
  balanceBlock: number | null;
  amount: string; perAddressSeconds: number; perIpSeconds: number; maxPerHour: number;
  /** True when an address gets the faucet's coins once, ever; `perAddressSeconds` then says nothing. */
  oncePerAddress: boolean;
  /** True when a limit by network is on, so the page names the data it comes from. */
  networkLimits: boolean;
  /** Where the page sends an address that already got its coins; null when none is set. */
  swapUrl: string | null;
  /** How many requests are waiting for a batch. */
  queue: number;
  /** The most payouts that go in one block (the faucet's batch size). */
  batch: number;
  /** Payouts sent since the start of the UTC day, or null when the faucet's store cannot count them (a file keeps no send times). */
  sentToday: number | null;
  /** Of those, how many are final (null as for `sentToday`). */
  finalToday: number | null;
  /** Payouts sent and now in a block being proven, whatever day they went out: not the ones still waiting in reth's pool, and not tickets the faucet gave up on (null as for `sentToday`). */
  beingProven: number | null;
  captcha: { siteKey: string; scriptUrl: string; widgetClass: string; action: string | null } | null;
  /** The builder grant: on or off, and its amount (wei), period and limits. No secret is in it. */
  builder: BuilderInfo;
  /** Present only when the quantum amount is set: whether the faucet is on, and the amount (wei) a Quantum Safe account gets. */
  quantum?: { on: boolean; amount: string };
  /** Present exactly when `quantum` is, and equal to its `on`: whether a direct-signing quantum account can claim (a claim of kind "direct" that proves its ML-DSA key). */
  direct?: boolean;
}

/** Who is asking, and the proof that it is a person, when the faucet wants one. */
export interface FaucetCaller { ip?: string; captcha?: unknown; pagePass?: unknown }

/** queued: waiting for a batch. sent: reth has the transfer, and it is not final. final: final on Canton. failed: it did not happen, and the address may ask again. */
export type TicketStatus = "queued" | "sent" | "final" | "failed";

export interface TicketView {
  ticket: string;
  status: TicketStatus;
  /** Place in line, 1 first, while queued. */
  position: number | null;
  to: string;
  amount: string;
  hash: string | null;
  /** The tracker's word for a sent transfer: pending or proving. */
  state: string | null;
  block: number | null;
  reason: string | null;
}

export interface Faucet {
  readonly on: boolean;
  readonly address: string | null;
  info(): Promise<FaucetInfo>;
  /** A new one-time page pass for the page that is opening, or null when the page pass is off. Not tied to a client address. */
  pagePass(): string | null;
  /** Takes a request for coin, if the limits allow, and answers with a ticket. Never throws: every outcome is an answer. */
  request(address: unknown, caller?: FaucetCaller): Promise<FaucetAnswer>;
  /** A message for the address to sign, to claim as `kind` ("regular": an account an ECDSA key holds; "quantum": a Quantum Safe account; "direct": a direct-signing quantum account). 400 for a bad address or kind, 503 when the faucet is off. */
  challenge(address: unknown, kind: unknown): FaucetAnswer;
  /** A claim: `{message, signature}`, the message from `challenge` and the address's signature over it; for kind "direct" also `level` and `publicKey`, the ML-DSA key whose account the address is. The proof is read first, and then the request goes on as `request` does, with every limit in its order. Never throws. */
  claim(body: unknown, caller?: FaucetCaller): Promise<FaucetAnswer>;
  /** Like `builderStart`, for a person who has signed: the sign-in starts only for the address a good regular signature names, and every other case is sent back to the Faucet page. Null when the builder grant is off. Never throws. */
  builderStartSigned(message: unknown, signature: unknown, ip?: string): Promise<BuilderRedirect | null>;
  /** Where a person who wants a builder grant for this address is sent first: GitHub's sign-in, or the Faucet page with a plain result. Null when the builder grant is off. */
  builderStart(address: unknown, ip?: string): BuilderRedirect | null;
  /** Where GitHub's return is answered: the Faucet page, with the result. `cookie` is the request's Cookie header, which must be the one the sign-in started with. Null when the builder grant is off. Never throws. */
  builderCallback(query: URLSearchParams, ip?: string, cookie?: string): Promise<BuilderRedirect | null>;
  /** Where a ticket is. Null when there is no such ticket. */
  ticket(id: string): TicketView | null;
  /** One pass of the worker: sends the next batch if the last one has left the pool. Resolves when the pass is over. */
  process(): Promise<void>;
  /** Starts the worker on a timer, and wakes it at each request. */
  start(): void;
  stop(): void;
  /** Resolves when everything changed so far is on disk. */
  flush(): Promise<void>;
  /** Resolves when the state has been read from where it is kept. A store that is not a file takes a moment. */
  ready(): Promise<void>;
  /** Like `ticket`, and when this instance does not know the ticket, asks the store: another instance may have taken the request. */
  find(id: string): Promise<TicketView | null>;
  /** Stops, writes what changed, and gives up the lead, so another instance takes the worker at once. */
  close(): Promise<void>;
  /** How many addresses are waiting out their day. */
  served(): number;
  /** How many requests wait for a batch. */
  queued(): number;
  /** When the oldest request still waiting for a batch was made (milliseconds since the epoch), or null when none waits. A queue that is long but moving has a young oldest request. */
  oldestQueued(): number | null;
  /** True while this instance runs the worker (it holds the faucet's lock, or there is no database and so one instance). */
  isLeading(): boolean;
}

/**
 * Reads the faucet's key from the file `FAUCET_KEY_FILE` names: 64 hex digits, with or without 0x. A missing or wrong file stops
 * the server at start. The message names the setting and never quotes the file.
 */
export function loadFaucetKey(file: string | null, read: (path: string) => string = (p) => readFileSync(p, "utf8")): Hex | null {
  if (file === null) return null;
  let text: string;
  try {
    text = read(file);
  } catch {
    throw new ConfigError(`FAUCET_KEY_FILE ${file} cannot be read`);
  }
  const key = text.trim().toLowerCase().replace(/^0x/, "");
  if (!/^[0-9a-f]{64}$/.test(key)) throw new ConfigError(`FAUCET_KEY_FILE ${file} must hold 64 hex digits, with or without 0x`);
  return `0x${key}`;
}

/** What was last read of the chain: the faucet's balance, and the price of gas. */
interface View { at: number; balance: bigint; gasPrice: bigint }

export interface Ticket {
  id: string; to: string; ip: string | null; at: number;
  status: TicketStatus; hash: string | null; block: number | null; reason: string | null; tries: number;
  /**
   * The signed transfer and its nonce, kept from the moment it is signed until the tracker has it. They are written to disk before the batch is
   * sent, so a stop or a crash in the middle of a batch never leaves a transfer in reth that no file knows of.
   */
  nonce?: number | null; raw?: string | null;
  /** The nonce the transfer was sent with, kept after it is handed over, so a late payout can be told from one that another transaction took the place of. */
  sentNonce?: number | null;
  /** True once the tracker stopped following the transfer: the faucet then follows it by hash itself, until it is final or its nonce is used. */
  watch?: boolean;
  /** The batch it was signed in, once the store has numbered it. */
  batch?: number | null;
  /** A builder grant: the keyed hash of the GitHub account it was given to (never the account itself), and its amount in wei as a decimal string. A plain request has neither, except that a Quantum Safe account's has its amount. */
  account?: string | null; amount?: string | null;
  /** The gas the payout is signed with, when it is not 21,000 (the recipient holds code): read at the request, kept with the ticket, so a restart pays the same. 0 when reth could not be asked at the request: the worker asks it when the batch is made, and counts 21,000 until then. */
  gas?: number | null;
  /** The IPv6 /48 the request came from (hashed like `ip`), for the per-network count. A file keeps it with the ticket; the database does not, so after a restart on the database the count starts empty. */
  net?: string | null;
  /** The AS number the plain request came from, kept with the ticket so the per-network count survives a restart (a file keeps it in the ticket, the database in a column). Null or absent when the address had none or no limit by network is on. */
  asn?: number | null;
  /** True from the moment the request is in memory until the store has checked the limits against every instance's requests and written it. The worker leaves it alone. */
  claiming?: boolean;
}

export const TICKETS_MAX = 10000;
const HOUR = 3600_000;
const DAY = 24 * HOUR;
/** How long the faucet follows, by hash, a transfer the tracker stopped following. After this the ticket says so and is left. */
const WATCH_MS = 48 * HOUR;
/** The most late transfers looked at in one pass, oldest look first, so a long list costs reth a few calls a second at most. */
const WATCH_PER_PASS = 20;
/** About one block: how long a caller turned away because the line is full is asked to wait, for each batch ahead. */
const BLOCK_SECONDS = 10;
/** Failed human checks one client may have in a window, before it is turned away without a check, and how long that window is. */
const CHECKS_FAILED_MAX = 5;
const CHECKS_WINDOW = 60_000;
/** The tracker's per-sender limit is for wallets. The faucet sends its own batches, and asks the tracker only whether it has room, as for a sender with nothing waiting. */
const NO_SENDER = "0x0000000000000000000000000000000000000000";
const KNOWN = /already known|known transaction|already imported|already in the pool/i;

/** A refusal also says which limit was hit, so a page can word it without reading the message. */
type Reason = "address" | "once" | "ip" | "net" | "hour" | "queue" | "captcha" | "checks" | "empty" | "account" | "builder-address" | "day" | "network-blocked" | "network-hour" | "page-pass" | "challenge" | "signature";
const answer = (status: number, error: string, headers?: Record<string, string>, reason?: Reason): FaucetAnswer => ({
  status, body: { error, ...(reason ? { reason } : {}) }, ...(headers ? { headers } : {}),
});
const ONCE_WORDS = "This address already got its tROME from the faucet. Get more on the Swap.";
const BLOCKED_WORDS = "The faucet is not available from your network.";
const BLOCKED_BUILDER_WORDS = 'Builders can get tROME with the "Sign in with GitHub" button on this page.';
const PAGE_PASS_WORDS = "Open the faucet page and try again.";
/** A page pass is 22 characters of random, the time it was issued in seconds (10 digits), and 43 characters of signature; all of [A-Za-z0-9_-], so it fits the widget's cData (255). */
const PASS = /^[A-Za-z0-9_-]{22}\d{10}[A-Za-z0-9_-]{43}$/;
/** A pass dated this far ahead of the clock (another instance's) is still taken. */
const PASS_SKEW_MS = 60_000;
const CHALLENGE_WORDS = "Open the faucet page, connect your wallet and sign the message there.";
const SIGNATURE_WORDS = "That signature does not belong to this address. Sign the message with the wallet that holds the address.";
const CLAIM_DOWN_WORDS = "The faucet cannot check the signature right now, so this claim was turned away, not lost: nothing was taken from you. Sign again in a moment.";
const NETWORK_HOUR_WORDS = "Your network has had its share of the faucet this hour. Try again later.";
const seconds = (ms: number) => String(Math.max(1, Math.ceil(ms / 1000)));
const days = (s: number) => (s % 86400 === 0 ? `${s / 86400} day${s === 86400 ? "" : "s"}` : period(s));
const period = (s: number) => (s % 3600 === 0 ? `${s / 3600} hour${s === 3600 ? "" : "s"}` : s % 60 === 0 ? `${s / 60} minutes` : `${s} seconds`);

/**
 * What counts as one client. An IPv6 host has a /64 of its own, so its limit is for the whole /64. An IPv4 address written as IPv6 is that IPv4
 * address. Anything that does not read as an address is kept as it is.
 */
export function clientKey(ip: string | undefined): string | undefined {
  if (ip === undefined) return undefined;
  let a = ip.trim().toLowerCase().replace(/%.*$/, "");
  if (!a.includes(":")) return a;
  const dotted = /^(.*:)(\d+)\.(\d+)\.(\d+)\.(\d+)$/.exec(a);
  if (dotted) {
    const [b0, b1, b2, b3] = [dotted[2]!, dotted[3]!, dotted[4]!, dotted[5]!].map(Number) as [number, number, number, number];
    if ([b0, b1, b2, b3].some((b) => b > 255)) return a;
    a = `${dotted[1]}${((b0 << 8) | b1).toString(16)}:${((b2 << 8) | b3).toString(16)}`;
  }
  const halves = a.split("::");
  if (halves.length > 2) return a;
  const head = halves[0] ? halves[0].split(":") : [], tail = halves.length === 2 && halves[1] ? halves[1].split(":") : [];
  if (halves.length === 1 ? head.length !== 8 : head.length + tail.length > 7) return a;
  const groups = [...head, ...(halves.length === 2 ? Array(8 - head.length - tail.length).fill("0") : []), ...tail];
  if (groups.length !== 8 || !groups.every((g) => /^[0-9a-f]{1,4}$/.test(g))) return a;
  const n = groups.map((g) => parseInt(g, 16));
  if (n.slice(0, 5).every((g) => g === 0) && n[5] === 0xffff) return `${n[6]! >> 8}.${n[6]! & 255}.${n[7]! >> 8}.${n[7]! & 255}`;
  return `${n.slice(0, 4).map((g) => g.toString(16)).join(":")}::/64`;
}

/**
 * The network a client belongs to when a limit also counts by network: an IPv6 address as its /48. An IPv4 address, an IPv4 address written as IPv6 and anything that does not read
 * as an address have none (the per-client limit already counts them one by one).
 */
export function clientNet(ip: string | undefined): string | undefined {
  const k = clientKey(ip);
  if (k === undefined || !k.endsWith("::/64")) return undefined;
  return `${k.slice(0, -"::/64".length).split(":").slice(0, 3).join(":")}::/48`;
}

export function createFaucet(o: FaucetOptions): Faucet {
  const now = o.now ?? Date.now;
  const account = o.key ? privateKeyToAccount(o.key) : null;
  const address = account ? account.address.toLowerCase() : null;
  const doFetch = o.fetch ?? ((...a: Parameters<typeof fetch>) => fetch(...a));
  const addressMs = o.perAddressSeconds * 1000, ipMs = o.perIpSeconds * 1000;
  const once = o.oncePerAddress === true, swapUrl = o.swapUrl ?? null;
  /** How long a plain request holds its address in memory: for good with once-per-address, else the window. */
  const addressKeepMs = once ? Infinity : addressMs;
  // Each map is in the order of time: a key is set only when it is not there, so the oldest is always the first.
  const addresses = new Map<string, number>(), ips = new Map<string, number>();
  /** The times of the requests of each IPv6 /48 inside the window of the per-client limit, oldest first. In memory only (see `perNetMax`). */
  const nets = new Map<string, number[]>();
  const netMax = o.perNetMax ?? 10;
  /** The times of the plain requests of each AS number inside the last hour, oldest first. */
  const asnHours = new Map<number, number[]>();
  const network = o.network ?? null;
  // The page pass is signed with a key derived from the faucet's own, so every instance of one faucet signs and checks alike.
  const pagePassOn = o.pagePass === true && o.key != null && o.captcha != null;
  const pagePassMs = (o.pagePassSeconds ?? 900) * 1000;
  const pagePassKey = pagePassOn ? createHmac("sha256", Buffer.from(o.key!.slice(2), "hex")).update("faucet page pass").digest() : null;
  /** The page passes used (the random part), and when each stops being accepted. A pass past its time is refused by its age, so it is forgotten here and in the file. */
  const usedPasses = new Map<string, number>();
  let pagePassesPruned = 0;
  let hourly: number[] = [];
  // The builder grant's limits, in the order of time like the maps above: one grant per GitHub account and one per address in a period, and a count for the day.
  const builder = o.builder ?? null;
  const builderMs = (builder?.perAccountSeconds ?? 0) * 1000;
  const builderAccounts = new Map<string, number>(), builderAddresses = new Map<string, number>();
  const quantum = o.quantum ?? null;
  let builderDaily: number[] = [];
  const tickets = new Map<string, Ticket>();
  const queue: Ticket[] = [];
  /** Tickets whose transfer is in reth and not yet settled. */
  const open = new Set<Ticket>();
  /** Tickets whose transfer the tracker stopped following while reth may still mine it. Kept apart from `open`, which counts the transfers the tracker follows. */
  const watching = new Set<Ticket>();
  let running: Promise<void> | null = null, timer: ReturnType<typeof setInterval> | undefined, started = false;
  let view: View | null = null, viewing: Promise<View | null> | null = null;
  let verifying = 0;
  /** Clients with a human check under way, so one client has one at a time. */
  const checking = new Set<string>();
  /** Failed human checks for each client in its window, oldest window first. */
  const checksFailed = new Map<string, { n: number; since: number }>();
  /** Set by stop() while a batch is going out: the batch ends after the send in hand. */
  let halted = false;
  let writing: Promise<boolean> = Promise.resolve(true), dirty = false, saving = false;

  // --- what is kept across a restart, and, with a database, what the other instances keep
  const store: FaucetStore | null = o.store ?? (o.stateFile ? fileFaucetStore(o.stateFile) : null);
  const leader = o.leader ?? alwaysLeader;
  /** True when this instance runs the worker. A file has one instance, which leads. */
  let leading = !o.store;
  /** Set when this instance takes the lead. Nothing is signed until reth's pending and latest counts for the faucet agree, so a batch the old leader sent is never signed over. */
  let settling = false;
  let loaded: Promise<void> = Promise.resolve();
  const hashed = (k: string | undefined): string | undefined => (k === undefined || !o.clientKeyHash ? k : o.clientKeyHash(k));

  function rebuildSets(): void {
    open.clear(); watching.clear();
    for (const t of tickets.values()) if (t.status === "sent") (t.watch ? watching : open).add(t);
  }

  /** A transfer signed before the last stop may or may not have reached reth. Its ticket is sent, never queued again: the tracker holds the signed
   * bytes, sends them if reth does not have them, and says what became of them. Signing the request again would pay the address twice. */
  function recover(): void {
    for (const t of [...queue]) {
      if (!t.raw || !t.hash) { t.raw = null; t.nonce = null; continue; }
      queue.splice(queue.indexOf(t), 1);
      t.status = "sent"; t.sentNonce = t.nonce ?? null; open.add(t);
    }
    for (const t of open) {
      if (!t.raw || !t.hash) continue;
      if (o.tracker && !o.tracker.state(t.hash)) o.tracker.track(t.raw, t.hash, address!, t.nonce ?? 0, "faucet");
      t.raw = null; t.nonce = null;
    }
    if (store?.changes) void save();
  }

  function adopt(s: FaucetState): void {
    for (const [a, t] of s.addresses) addresses.set(a, t);
    for (const [a, t] of s.ips) ips.set(a, t);
    hourly = s.hourly;
    for (const [id, at] of s.pagePasses ?? []) if (at > now()) usedPasses.set(id, at);
    for (const t of s.tickets) {
      tickets.set(t.id, t);
      if (t.status === "queued") queue.push(t);
      else if (t.status === "sent") (t.watch ? watching : open).add(t);
    }
    // The per-network count is what the tickets that kept their network say, inside the window.
    for (const t of [...s.tickets].filter((x) => x.net && x.status !== "failed" && x.at + ipMs > now()).sort((a, b) => a.at - b.at)) nets.set(t.net!, [...(nets.get(t.net!) ?? []), t.at]);
    // The per-AS count is what the plain tickets that kept their AS number say, inside the hour.
    for (const t of [...s.tickets].filter((x) => x.asn && !x.account && x.status !== "failed" && x.at + HOUR > now()).sort((a, b) => a.at - b.at)) asnHours.set(t.asn!, [...(asnHours.get(t.asn!) ?? []), t.at]);
    // The builder limits are what the grants say, inside their windows. A grant that came to nothing does not count.
    if (builder) {
      const t0 = now();
      for (const t of [...s.tickets].filter((x) => x.account && x.status !== "failed").sort((a, b) => a.at - b.at)) {
        if (t.at + builderMs > t0) { builderAccounts.set(t.account!, t.at); builderAddresses.set(t.to, t.at); }
        if (t.at + DAY > t0) builderDaily.push(t.at);
      }
    }
  }

  function load(): void {
    if (!store) return;
    const got = store.load({ now: now(), addressMs, ipMs, max: TICKETS_MAX });
    if ("tickets" in got) {
      adopt(got);
      recover();
      return;
    }
    loaded = got.then(async (s) => {
      adopt(s);
      leading = await leader.isLeader();
      if (leading) recover();
    }, (e: Error) => { console.error(`faucet: cannot read its state: ${e.message}`); });
  }

  /** Writes the state through the store. Writes that pile up become one. Says whether the last write went through: the batch about to be sent waits for that. */
  function save(): Promise<boolean> {
    if (!store) return Promise.resolve(true);
    dirty = true;
    if (saving) return writing;
    saving = true;
    writing = (async () => {
      let ok = true;
      try {
        while (dirty) {
          dirty = false;
          ok = await store.save([...tickets.values()], () => ({ addresses: [...addresses], ips: [...ips], hourly, pagePasses: [...usedPasses] }));
        }
      } catch (e) {
        console.error(`faucet: cannot write its state: ${(e as Error).message}`);
        ok = false;
      } finally {
        saving = false;
      }
      return ok;
    })();
    return writing;
  }

  /** What the other instances wrote. The leader's memory is the record, so it takes only the requests it did not know. A follower takes every change, to show the page. */
  async function catchUp(): Promise<void> {
    if (!store?.changes) return;
    await save(); // what this instance changed goes first, so reading back cannot undo it
    let rows;
    try {
      rows = await store.changes();
    } catch (e) {
      console.error(`faucet: cannot read the database: ${(e as Error).message}`);
      return;
    }
    for (const r of rows) {
      const mine = tickets.get(r.id);
      if (!mine) {
        tickets.set(r.id, r);
        const next = queue.findIndex((q) => q.at > r.at);
        if (r.status === "queued") queue.splice(next < 0 ? queue.length : next, 0, r);
        continue;
      }
      if (leading || mine.claiming) continue;
      const was = mine.status;
      Object.assign(mine, r);
      if (was === "queued" && r.status !== "queued") queue.splice(queue.indexOf(mine), 1);
      if (r.status === "failed" && was !== "failed") refund(mine); // the instance that failed it gave the limits back; the others do the same
    }
    // A queued request the leader does not hold is taken whatever the store has seen of it, so a payout is never lost to a filter.
    if (leading && store.queued) {
      let queuedRows: Ticket[] = [];
      try { queuedRows = await store.queued(); } catch (e) { console.error(`faucet: cannot read the database: ${(e as Error).message}`); }
      for (const r of queuedRows) {
        if (tickets.has(r.id)) continue;
        tickets.set(r.id, r);
        const next = queue.findIndex((q) => q.at > r.at);
        queue.splice(next < 0 ? queue.length : next, 0, r);
      }
    }
    trim();
  }

  /**
   * On taking the lead: every queued and sent row is read in full, and the database copy replaces what this instance holds for them. The windowed read of
   * catchUp() can miss a row for good (one that committed late, with an older time than rows already read), and a stale "queued" copy of a row the old leader
   * signed would be signed again.
   */
  async function readUnsettled(): Promise<void> {
    if (!store?.unsettled) return;
    let rows: Ticket[];
    try {
      const known = [...tickets.values()].filter((t) => !t.claiming && (t.status === "queued" || t.status === "sent")).map((t) => t.id);
      rows = await store.unsettled(known);
    } catch (e) {
      console.error(`faucet: cannot read the database: ${(e as Error).message}`);
      return;
    }
    for (const r of rows) {
      const mine = tickets.get(r.id);
      if (!mine) { tickets.set(r.id, r); continue; }
      if (mine.claiming) continue;
      const was = mine.status;
      Object.assign(mine, r);
      if (r.status === "failed" && was !== "failed") refund(mine);
    }
    // The queue is what the tickets say it is, oldest first.
    const next = [...tickets.values()].filter((t) => t.status === "queued").sort((a, b) => a.at - b.at);
    queue.splice(0, queue.length, ...next);
  }

  // --- the limits
  function forget(t: number): void {
    if (usedPasses.size && t - pagePassesPruned >= 60_000) { pagePassesPruned = t; for (const [id, at] of usedPasses) if (at <= t) usedPasses.delete(id); }
    for (const [m, ms] of [[addresses, addressKeepMs], [ips, ipMs], [builderAccounts, builderMs], [builderAddresses, builderMs]] as const) for (const [k, at] of m) { if (at + ms > t) break; m.delete(k); }
    for (const [k, times] of nets) {
      let n = 0;
      while (n < times.length && times[n]! + ipMs <= t) n++;
      if (n === times.length) nets.delete(k);
      else if (n) times.splice(0, n);
    }
    for (const [k, times] of asnHours) {
      let n = 0;
      while (n < times.length && times[n]! + HOUR <= t) n++;
      if (n === times.length) asnHours.delete(k);
      else if (n) times.splice(0, n);
    }
    let i = 0;
    while (i < hourly.length && hourly[i]! + HOUR <= t) i++;
    if (i) hourly = hourly.slice(i);
    let j = 0;
    while (j < builderDaily.length && builderDaily[j]! + DAY <= t) j++;
    if (j) builderDaily = builderDaily.slice(j);
  }

  /** The refusal for a limit, with the wait it asks for. */
  function turnedAway(limit: ClaimRefusal | "net", waitMs: number): FaucetAnswer {
    const header = { "Retry-After": seconds(waitMs) };
    if (limit === "account") return answer(429, `This GitHub account was given a builder grant in the last ${days(o.builder?.perAccountSeconds ?? 0)}. Try again later.`, header, "account");
    if (limit === "builder-address") return answer(429, `This address was given a builder grant in the last ${days(o.builder?.perAccountSeconds ?? 0)}. Try again later.`, header, "builder-address");
    if (limit === "day") return answer(429, `The builder grants for today are all given out (${o.builder?.maxPerDay ?? 0}). Try again tomorrow.`, header, "day");
    if (limit === "once") return { status: 429, body: { error: ONCE_WORDS, reason: "once", ...(swapUrl ? { swapUrl } : {}) } };
    if (limit === "address") return answer(429, `This address was given coins in the last ${period(o.perAddressSeconds)}. Try again later.`, { "Retry-After": seconds(waitMs) }, "address");
    if (limit === "ip") return answer(429, `This connection asked for coins in the last ${period(o.perIpSeconds)}. Try again later.`, { "Retry-After": seconds(waitMs) }, "ip");
    if (limit === "network-hour") return answer(429, NETWORK_HOUR_WORDS, header, "network-hour");
    if (limit === "net") return answer(429, `This network has used the faucet ${netMax} times in the last ${period(o.perIpSeconds)}. Try again later, or from another network.`, { "Retry-After": seconds(waitMs) }, "net");
    return answer(429, `The faucet has given out all it gives in an hour (${o.maxPerHour} requests). Try again later.`, { "Retry-After": seconds(waitMs) }, "hour");
  }

  /** The refusal for a caller, or null when the limits let it through. */
  function limited(to: string, ip: string | undefined, t: number, account?: string, net?: string, asn?: number | null): FaucetAnswer | null {
    forget(t);
    if (account !== undefined) {
      const c = builderAccounts.get(account);
      if (c !== undefined) return turnedAway("account", c + builderMs - t);
      const b = builderAddresses.get(to);
      if (b !== undefined) return turnedAway("builder-address", b + builderMs - t);
    } else {
      const a = addresses.get(to);
      if (a !== undefined) return once ? turnedAway("once", 0) : turnedAway("address", a + addressMs - t);
    }
    const i = ip === undefined ? undefined : ips.get(ip);
    if (i !== undefined) return turnedAway("ip", i + ipMs - t);
    const n = net === undefined ? undefined : nets.get(net);
    if (n !== undefined && n.length >= netMax) return turnedAway("net", n[0]! + ipMs - t);
    if (account === undefined && asn != null && network && network.perHour > 0) {
      const h = asnHours.get(asn);
      if (h !== undefined && h.length >= network.perHour) return turnedAway("network-hour", h[0]! + HOUR - t);
    }
    if (account === undefined && hourly.length >= o.maxPerHour) return turnedAway("hour", hourly[0]! + HOUR - t);
    if (account !== undefined && builderDaily.length >= (builder?.maxPerDay ?? 0)) return turnedAway("day", builderDaily[0]! + DAY - t);
    if (queue.length >= o.queueMax) {
      return answer(503, "The faucet's line is full, so this request was turned away, not lost: nothing was taken from you. Try again in a little while.", { "Retry-After": String(Math.max(5, Math.ceil(queue.length / o.batch) * BLOCK_SECONDS)) }, "queue");
    }
    return null;
  }

  /** Takes a request back as if it had never been made. */
  function unqueue(t: Ticket): void {
    const i = queue.indexOf(t);
    if (i >= 0) queue.splice(i, 1);
    tickets.delete(t.id);
    refund(t);
  }

  /** Takes back what a request used, when it came to nothing. */
  function refund(t: Ticket): void {
    if (t.account) {
      if (builderAccounts.get(t.account) === t.at) builderAccounts.delete(t.account);
      if (builderAddresses.get(t.to) === t.at) builderAddresses.delete(t.to);
      const d = builderDaily.indexOf(t.at);
      if (d >= 0) builderDaily.splice(d, 1);
    } else if (addresses.get(t.to) === t.at) addresses.delete(t.to);
    if (t.ip !== null && ips.get(t.ip) === t.at) ips.delete(t.ip);
    if (t.asn && !t.account) {
      const h = asnHours.get(t.asn);
      if (h) { const j = h.indexOf(t.at); if (j >= 0) h.splice(j, 1); if (!h.length) asnHours.delete(t.asn); }
    }
    const times = t.net ? nets.get(t.net) : undefined;
    if (t.net && times) { const j = times.indexOf(t.at); if (j >= 0) times.splice(j, 1); if (!times.length) nets.delete(t.net); }
    if (!t.account) {
      const i = hourly.indexOf(t.at);
      if (i >= 0) hourly.splice(i, 1);
    }
  }

  const fail = (t: Ticket, reason: string): void => {
    t.status = "failed"; t.reason = reason; open.delete(t); watching.delete(t); t.watch = false;
    refund(t);
    save();
  };

  // --- the chain
  /** The faucet's balance and the gas price, read at most once in a few seconds, however many ask. */
  function chain(): Promise<View | null> {
    if (view && now() - view.at < 5000) return Promise.resolve(view);
    return (viewing ??= Promise.all([o.reth.balance(address!), o.reth.gasPrice()]).then(
      ([balance, gasPrice]) => (view = { at: now(), balance, gasPrice }),
      () => view, // reth cannot be reached: the last reading is all there is
    ).finally(() => { viewing = null; }));
  }
  const amountOf = (t: Pick<Ticket, "amount">): bigint => (t.amount ? BigInt(t.amount) : o.amountWei);
  const gasOf = (t: Pick<Ticket, "gas">): bigint => (t.gas ? BigInt(t.gas) : FAUCET_GAS);
  const cost = (gasPrice: bigint, amount: bigint = o.amountWei, gas: bigint = FAUCET_GAS) => amount + gas * gasPrice * 2n;

  /** True when the faucet's last balance reading is below the amount itself. */
  const short = async (amount: bigint): Promise<boolean> => { const v = await chain(); return v !== null && v.balance < amount; };

  /**
   * The gas a payout of `amount` to `to` is signed with: exactly 21,000 for a recipient with no code, and for one with code reth's estimate for that transfer
   * times 6/5 (never under 21,000). "cannot" when the transfer cannot be paid (the estimate is above the cap, or reth says it fails), "empty" when reth refuses the estimate
   * because the faucet holds too little for the transfer (that is the empty faucet's answer, not a refusal of the address), "down" when reth cannot say.
   */
  async function gasFor(to: string, amount: bigint): Promise<bigint | "cannot" | "empty" | "down"> {
    if (!o.reth.code || !o.reth.estimateGas) return FAUCET_GAS;
    try {
      if ((await o.reth.code(to)) === "0x") return FAUCET_GAS;
      const estimate = await o.reth.estimateGas(address!, to, amount);
      if (estimate > FAUCET_GAS_CAP) return "cannot";
      const gas = (estimate * GAS_MARGIN.num) / GAS_MARGIN.den;
      return gas > FAUCET_GAS ? gas : FAUCET_GAS;
    } catch (e) {
      if (e instanceof RethError && e.answered) return OUT_OF_FUNDS.test(e.message) || (await short(amount)) ? "empty" : "cannot";
      return "down";
    }
  }

  /** The tracker no longer follows this transfer, and reth may still mine it: the faucet follows it by hash from here on. */
  function late(t: Ticket, nonce?: number): void {
    open.delete(t);
    if (t.status !== "sent") return;
    if (t.sentNonce == null && nonce !== undefined) t.sentNonce = nonce;
    if (!t.watch) { t.watch = true; save(); }
    watching.add(t);
  }

  /** Brings a sent ticket up to date from the tracker. Final only when the tracker says the transfer is final. */
  function refresh(t: Ticket): void {
    if (t.status !== "sent" || !t.hash || !o.tracker || !leading) return;
    const s = o.tracker.state(t.hash);
    if (!s) return late(t);
    if (s.state === "final") { t.status = "final"; t.block = s.block; t.watch = false; open.delete(t); watching.delete(t); save(); }
    else if (s.state === "replaced") fail(t, s.reason ?? "The transfer did not land on the chain.");
    // "dropped" is not a verdict: the tracker also drops what it has no room to follow, and that may still land. pass() asks reth.
  }

  /** For each transfer the tracker stopped following: failed if reth does not have it, and left as it is, with its turn used, if reth does or cannot say. */
  async function settleDropped(): Promise<void> {
    for (const t of [...open]) {
      const s = t.status === "sent" && t.hash ? o.tracker?.state(t.hash) : undefined;
      if (s?.state !== "dropped") continue;
      let found: unknown;
      try {
        found = await o.reth.transaction(t.hash!);
      } catch {
        continue; // reth cannot say: asked again at the next pass
      }
      if (found) late(t, s.nonce);
      else fail(t, s.reason ?? "The transfer did not land on the chain.");
    }
  }

  /**
   * Follows the transfers the tracker stopped following, by hash and cheaply: one look at the transaction, and, when it is in no block, one at
   * the sender's count as of the finalized block. Final when it is in a finalized block; failed when that count has passed its nonce while it is
   * in no finalized block, which means another transaction took the nonce. After WATCH_MS the ticket says it is no longer followed.
   */
  async function watchLate(): Promise<void> {
    if (!watching.size) return;
    const t0 = now();
    const look: Ticket[] = [];
    for (const t of [...watching]) {
      if (t.status !== "sent" || !t.hash) { watching.delete(t); continue; }
      if (t0 - t.at >= WATCH_MS) {
        watching.delete(t); t.watch = false;
        t.reason = "The faucet stopped following this transfer after two days without it being final. Look up the hash on the chain.";
        save();
        continue;
      }
      if (look.length < WATCH_PER_PASS) look.push(t);
    }
    if (!look.length || !o.reth.block || !o.reth.rpc) return;
    let finalized: number;
    try {
      finalized = (await o.reth.block("finalized"))?.number ?? 0;
    } catch {
      return; // reth cannot say: asked again at the next pass
    }
    for (const t of look) {
      // Looked at in turn: this one goes behind the rest.
      watching.delete(t); watching.add(t);
      try {
        const found = await o.reth.transaction(t.hash!);
        if (found && found.blockNumber !== null && found.blockNumber <= finalized) {
          t.status = "final"; t.block = found.blockNumber; t.watch = false; t.reason = null; watching.delete(t); save();
          continue;
        }
        if (t.sentNonce == null) continue;
        const used = Number(BigInt(await o.reth.rpc("eth_getTransactionCount", [address, "0x" + finalized.toString(16)]) as string));
        if (used > t.sentNonce) fail(t, "Another transaction took this transfer's place on the chain, so it did not happen.");
      } catch {
        continue; // reth cannot say: asked again at the next pass
      }
    }
  }

  function trim(): void {
    for (const [id, t] of tickets) {
      if (tickets.size <= TICKETS_MAX) break;
      if (t.status !== "queued" && !open.has(t) && !watching.has(t)) tickets.delete(id);
    }
  }

  /** Sends the next batch, if there is one and the last one has left reth's pool. */
  let purged = 0;
  async function pass(): Promise<void> {
    if (!account) return;
    if (store?.changes) {
      await loaded;
      await catchUp();
      const was = leading;
      const lead = await leader.isLeader();
      // The old leader may have written between the read above and the lock just taken. Once the lock is held, the database is the record: it is read
      // again, as a follower reads it, before this instance rebuilds from it or signs anything.
      if (lead && !was) { await catchUp(); await readUnsettled(); }
      leading = lead;
      if (!leading) return;
      if (!was) { rebuildSets(); recover(); settling = true; }
      if (store.purge && now() - purged >= HOUR) {
        purged = now();
        await store.purge(now()).catch((e: Error) => console.error(`faucet: cannot clean the database: ${e.message}`));
      }
    }
    for (const t of open) refresh(t);
    await settleDropped();
    await watchLate();
    if (!queue.length) return;
    if (o.tracker) for (const t of open) if (t.hash && o.tracker.state(t.hash)?.state === "pending") return;
    let balance: bigint, nonce: number, gasPrice: bigint, tip: bigint;
    try {
      [balance, nonce, gasPrice, tip] = await Promise.all([o.reth.balance(address!), o.reth.nonce(address!, "pending"), o.reth.gasPrice(), o.reth.priorityFee()]);
    } catch (e) {
      console.error(`faucet: ${(e as Error).message}`);
      return;
    }
    view = { at: now(), balance, gasPrice };
    if (settling) {
      try {
        if (await o.reth.nonce(address!, "latest") !== nonce) return; // the old leader's transfers are still in reth's pool: asked again at the next pass
        settling = false;
      } catch (e) {
        console.error(`faucet: ${(e as Error).message}`);
        return;
      }
    }
    const maxFeePerGas = gasPrice * 2n;
    let batch = queue.filter((t) => !t.claiming).slice(0, o.batch);
    // A request taken while reth could not be asked for its gas (`gas` 0) is asked now. If reth still cannot say, the batch waits for the next pass.
    for (const t of batch) {
      if (t.gas !== 0) continue;
      const found = await gasFor(t.to, amountOf(t));
      if (found === "down") return;
      if (found === "cannot" || found === "empty") { queue.splice(queue.indexOf(t), 1); fail(t, found === "empty" ? "The faucet ran out of coins before this request was sent." : "The faucet cannot send to this address."); continue; }
      t.gas = found === FAUCET_GAS ? null : Number(found);
    }
    batch = batch.filter((t) => t.status === "queued");
    if (!batch.length) return;
    // As many from the front of the batch as the balance pays for, each at its own amount.
    let afford = 0, left = balance;
    for (const t of batch) { const c = cost(gasPrice, amountOf(t), gasOf(t)); if (left < c) break; left -= c; afford++; }
    // The coins are gone: the requests that cannot be paid are told so, and may ask again once the faucet is filled.
    for (const t of batch.slice(afford)) { queue.splice(queue.indexOf(t), 1); fail(t, "The faucet ran out of coins before this request was sent."); }
    const going = batch.slice(0, afford);
    // The whole batch is signed first, and written to disk with its nonces and bytes before the first send. Whatever happens after that, every
    // transfer that may be in reth is in a file, and a restart hands it to the tracker instead of signing the request again.
    try {
      for (const [i, t] of going.entries()) {
        const raw = await account.signTransaction({
          type: "eip1559", chainId: o.chainId, nonce: nonce + i, to: t.to as Hex, value: amountOf(t), gas: gasOf(t), maxFeePerGas, maxPriorityFeePerGas: tip < maxFeePerGas ? tip : maxFeePerGas,
        });
        t.raw = raw; t.hash = keccak256(raw); t.nonce = nonce + i;
      }
    } catch {
      console.error("faucet: a payout failed before it was sent");
      for (const t of going) { t.raw = null; t.hash = null; t.nonce = null; }
      return;
    }
    const batchId = going.length ? await store?.batchSigned?.(nonce, going.length, now()).catch(() => null) : null;
    for (const t of going) t.batch = batchId ?? null;
    // The write must have gone through before the first send. If it did not, nothing is sent: a restart or a hand-over would find these requests queued
    // with no bytes, sign them again from reth's count, and pay them twice.
    if (!(await save())) {
      console.error("faucet: the batch could not be written, so it was not sent");
      for (const t of going) { t.raw = null; t.hash = null; t.nonce = null; t.batch = null; }
      return;
    }
    // Still the lead, just before the first send: a lock lost during the signing means another instance may be taking over.
    // The batch stays as it was written, queued with its bytes: whichever instance leads next hands it to the tracker as sent. Clearing it here and writing
    // that would undo what the new leader has already written about it, and the request would be signed and paid again.
    if (store?.changes && !(await leader.isLeader())) {
      leading = false;
      return;
    }
    for (const t of going) {
      if (halted) break;
      const raw = t.raw as Hex, hash = t.hash!;
      const noRoom = o.tracker?.admit?.(raw, hash, NO_SENDER);
      if (noRoom) { console.error(`faucet: the tracker has no room: ${noRoom}`); break; }
      let handOver = true, stopBatch = false;
      try {
        await o.reth.sendRaw(raw);
      } catch (e) {
        console.error(`faucet: ${(e as Error).message}`);
        if (e instanceof RethError && e.answered && !KNOWN.test(e.message)) {
          // Reth did not take it. The nonce is still free, and the next batch is signed again from reth's count, so there is no gap. A transfer refused again and again is given up.
          handOver = false; stopBatch = true;
          if (++t.tries >= 5) { queue.splice(queue.indexOf(t), 1); fail(t, "The chain did not accept the faucet's transfer."); }
        } else if (!(e instanceof RethError && e.answered)) {
          // Reth did not answer: it may have the transfer all the same. The ticket is sent, the tracker holds the bytes and sends them again if reth lacks them, and the batch stops here.
          stopBatch = true;
        }
      }
      if (handOver) {
        queue.splice(queue.indexOf(t), 1);
        t.status = "sent"; t.reason = null; t.sentNonce = t.nonce;
        open.add(t);
        o.tracker?.track(raw, hash, address!, t.nonce!, "faucet");
        t.raw = null; t.nonce = null;
      }
      if (stopBatch) break;
    }
    // What was not sent goes back to waiting, with no signature kept: it is signed again from reth's count at the next batch. If the lock was lost during
    // the sends, they are left as they are written (queued, with their bytes), for the same reason as above: the new leader may have taken them already.
    if (store?.changes && going.some((t) => t.status !== "sent") && !(await leader.isLeader())) leading = false;
    else for (const t of going) if (t.status !== "sent") { t.raw = null; t.hash = null; t.nonce = null; t.batch = null; }
    if (batchId != null) await store?.batchSent?.(batchId, now()).catch(() => undefined);
    await save();
  }

  function process(): Promise<void> {
    return (running ??= pass().finally(() => { running = null; halted = false; }));
  }

  /** A client that failed its checks too often in the last minute is turned away before any check is made, so junk costs the verifier nothing. */
  function tooManyFailures(key: string | undefined, t: number): FaucetAnswer | null {
    for (const [k, f] of checksFailed) { if (f.since + CHECKS_WINDOW > t) break; checksFailed.delete(k); }
    const f = key === undefined ? undefined : checksFailed.get(key);
    if (!f || f.n < CHECKS_FAILED_MAX) return null;
    return answer(429, "This connection failed the human check several times. Wait a little, then reload the page and try again.", { "Retry-After": seconds(f.since + CHECKS_WINDOW - t) }, "checks");
  }
  function checkFailed(key: string | undefined, t: number): void {
    if (key === undefined) return;
    const f = checksFailed.get(key);
    if (f && f.since + CHECKS_WINDOW > t) f.n++;
    else { checksFailed.delete(key); checksFailed.set(key, { n: 1, since: t }); }
  }

  const signPass = (nonce: string, issued: string): string => createHmac("sha256", pagePassKey!).update(nonce + issued).digest("base64url");
  /** The pass's random part and the time it stops being accepted, or null when it is not one this faucet signed, is too old, or is dated ahead. Used or not is for the caller. */
  function readPass(given: unknown): { id: string; expiresAt: number } | null {
    if (!pagePassOn || typeof given !== "string" || !PASS.test(given)) return null;
    const id = given.slice(0, 22), issued = given.slice(22, 32), sig = Buffer.from(given.slice(32)), want = Buffer.from(signPass(id, issued));
    if (sig.length !== want.length || !timingSafeEqual(sig, want)) return null;
    const at = Number(issued) * 1000, t = now();
    if (at > t + PASS_SKEW_MS || t >= at + pagePassMs) return null;
    return { id, expiresAt: at + pagePassMs };
  }
  const pagePassRefused = (): FaucetAnswer => answer(403, PAGE_PASS_WORDS, undefined, "page-pass");

  /** The cheap part of the human check, made before the limits so that a request with no token is counted as a failed check and not as a limit: the hour count then shows real people. */
  function hasToken(given: unknown, ip: string | undefined, pagePass: unknown): FaucetAnswer | null {
    if (!o.captcha) return null;
    const key = clientKey(ip);
    const cooling = tooManyFailures(key, now());
    if (cooling) return cooling;
    if (typeof given !== "string" || !given || given.length > 4096) { checkFailed(key, now()); return answer(403, "Complete the human check first.", undefined, "captcha"); }
    if (pagePassOn) {
      // A claim that never opened the page has no page pass: it is turned away here, before any limit and before the verifier is asked.
      const p = readPass(pagePass);
      if (!p || usedPasses.has(p.id)) { checkFailed(key, now()); return pagePassRefused(); }
    }
    return null;
  }

  /** The check itself, a call to the verifier. It is made after the limits, so a request they turn away uses up no token. */
  async function human(token: string, ip: string | undefined, pagePass: unknown): Promise<FaucetAnswer | null> {
    const c = o.captcha;
    if (!c) return null;
    const key = clientKey(ip);
    if (key !== undefined && checking.has(key)) return answer(429, "Your last human check is still being looked at. Wait a moment.", { "Retry-After": "2" }, "checks");
    if (verifying >= 50) return answer(503, "Too many people are being checked at this moment. Try again in a moment.", { "Retry-After": "2" });
    verifying++;
    if (key !== undefined) checking.add(key);
    try {
      const form = new URLSearchParams({ secret: c.secret, response: token, ...(ip ? { remoteip: ip } : {}) });
      const res = await doFetch(c.verifyUrl, { method: "POST", body: form, headers: { "content-type": "application/x-www-form-urlencoded" }, signal: AbortSignal.timeout(5000) });
      const said = (await res.json()) as { success?: unknown; hostname?: unknown; action?: unknown; cdata?: unknown } | null;
      const host = c.hostnames?.length ? typeof said?.hostname === "string" && c.hostnames.includes(said.hostname.toLowerCase()) : true;
      const named = c.action ? said?.action === c.action : true;
      if (said?.success === true && host && named) {
        if (!pagePassOn) return null;
        // The token must carry the pass the claim carries, and the pass is used up here, in one step with its check, so two claims with one pass cannot both go on.
        const p = readPass(pagePass);
        if (!p || said.cdata !== pagePass) { checkFailed(key, now()); return pagePassRefused(); }
        const first = await useUp(p.id, p.expiresAt);
        if (first === "down") return answer(503, "The faucet cannot save requests right now, so this one was turned away, not lost: nothing was taken from you. Try again in a moment.", { "Retry-After": "5" });
        if (!first) { checkFailed(key, now()); return pagePassRefused(); }
        return null;
      }
      checkFailed(key, now());
      return answer(403, "The human check did not pass. Reload the page and try again.", undefined, "captcha");
    } catch {
      console.error("faucet: the human check could not be reached");
      return answer(503, "The human check cannot be reached right now. Try again in a moment.", { "Retry-After": "5" });
    } finally {
      verifying--;
      if (key !== undefined) checking.delete(key);
    }
  }

  /** Counts a refusal that is a limit or a failed human check, once, and hands the answer back. Only the reason is counted, in memory: the answer never waits for the database, and a timer writes the counts. */
  let refusalTimer: ReturnType<typeof setTimeout> | undefined;
  function counted(a: FaucetAnswer): FaucetAnswer {
    const said = (a.body as { reason?: string }).reason;
    // A network's limit is counted with the per-client one (the counts have no column of their own), and a claim without a good page pass is counted as it was said (`page-pass`).
    const reason = said === "net" ? "ip" : said;
    if ((reason === "address" || reason === "once" || reason === "ip" || reason === "hour" || reason === "captcha" || reason === "network-blocked" || reason === "network-hour" || reason === "page-pass") && store?.refused && store.flushRefusals) {
      store.refused(reason satisfies Refused, now());
      refusalTimer ??= setTimeout(() => { refusalTimer = undefined; void store.flushRefusals!(); }, o.refusalFlushMs ?? 5000).unref();
    }
    return a;
  }
  /** Writes the refusal counts held in memory now (at close, and when the caller flushes). */
  async function writeRefusals() {
    if (refusalTimer) { clearTimeout(refusalTimer); refusalTimer = undefined; }
    await store?.flushRefusals?.();
  }

  function viewOf(t: Ticket): TicketView {
    refresh(t);
    const s = t.status === "sent" && t.hash ? o.tracker?.state(t.hash) : undefined;
    return {
      ticket: t.id, status: t.status, position: t.status === "queued" ? Math.max(1, queue.indexOf(t) + 1) : null, to: t.to, amount: amountOf(t).toString(),
      hash: t.status === "queued" ? null : t.hash, state: s ? s.state : null, block: t.block ?? s?.block ?? null, reason: t.reason,
    };
  }

  /** What the queued and the open requests will take, each at its own amount. */
  const owed = (gasPrice: bigint): bigint => {
    let sum = 0n;
    for (const t of queue) sum += cost(gasPrice, amountOf(t), gasOf(t));
    for (const t of open) sum += cost(gasPrice, amountOf(t), gasOf(t));
    return sum;
  };

  /**
   * Takes a request for coin. A plain request (no `account`) asks for the faucet's amount and passes the human check. A builder grant (`account` is the keyed
   * hash of the GitHub account) asks for the builder amount, and GitHub's sign-in stands in for the human check. The queue, the batch and the
   * per-client limits are the same for both. The hourly limit counts plain requests only: a builder grant is not refused by it and does not use it up.
   * `direct` says the claim proved a direct-signing quantum account's key: it is paid the quantum amount with no lookup of made accounts.
   */
  async function submit(raw: unknown, caller: FaucetCaller, grantee?: string, direct = false): Promise<FaucetAnswer> {
    if (!address) return answer(503, "The faucet is off.");
    if (grantee !== undefined && !builder) return answer(503, "The builder grant is off.");
    const to = typeof raw === "string" ? raw.toLowerCase() : "";
    if (!ADDRESS.test(to)) return answer(400, "That is not an address. An address is 0x and 40 hex digits.");
    const ip = hashed(clientKey(caller.ip)), net = hashed(clientNet(caller.ip));
    // The network of a plain request, from the data on the host. A builder grant is not limited by network, so it is not looked up.
    const asn = grantee === undefined && network ? network.asnOf(caller.ip) : null;
    if (asn !== null && network!.blocked.has(asn)) {
      return counted({ status: 403, body: { error: builder ? `${BLOCKED_WORDS} ${BLOCKED_BUILDER_WORDS}` : BLOCKED_WORDS, reason: "network-blocked" } });
    }
    if (grantee === undefined) {
      const missing = hasToken(caller.captcha, caller.ip, caller.pagePass);
      if (missing) return counted(missing);
    }
    const early = limited(to, ip, now(), grantee, net, asn);
    if (early) return counted(early);
    if (grantee === undefined) {
      const refused = await human(caller.captcha as string, caller.ip, caller.pagePass);
      if (refused) return counted(refused);
    }
    // A Quantum Safe account's plain request is paid the quantum amount. Asked here, after the checks that turn requests away and before the balance is read, so a request that the first checks refuse makes no lookup.
    let quantumAmount: bigint | undefined;
    if (direct) quantumAmount = quantum!.amountWei;
    else if (grantee === undefined && quantum) {
      try {
        if ((await quantum.accounts.accountsAmong([to])).accounts.has(to)) quantumAmount = quantum.amountWei;
      } catch (e) {
        console.error(`faucet: cannot read the database: ${(e as Error).message}`);
        return answer(503, "The faucet cannot read its database right now, so this request was turned away, not lost: nothing was taken from you. Try again in a moment.", { "Retry-After": "5" });
      }
    }
    const amount = grantee !== undefined ? builder!.amountWei : quantumAmount ?? o.amountWei;
    // The gas the payout needs, from the chain, for a recipient that holds code. Asked after the checks that turn requests away, like the account lookup.
    const found = await gasFor(to, amount);
    if (found === "empty") return answer(503, "The faucet is empty.", undefined, "empty");
    if (found === "cannot") return answer(503, "The faucet cannot send to this address.");
    // While reth cannot be reached the request is kept, as it is for the balance: its gas is read when its batch is made.
    const gas = found === "down" ? FAUCET_GAS : found;
    const seen = await chain();
    // Time has passed while the check and the balance were read: the limits are looked at again, and nothing awaits between that look and the ticket.
    const t = now();
    const late = limited(to, ip, t, grantee, net, asn);
    if (late) return counted(late);
    if (seen && seen.balance < owed(seen.gasPrice) + cost(seen.gasPrice, amount, gas)) return answer(503, "The faucet is empty.", undefined, "empty");
    const ticket: Ticket = { id: randomBytes(12).toString("hex"), to, ip: ip ?? null, at: t, status: "queued", hash: null, block: null, reason: null, tries: 0, ...(net !== undefined ? { net } : {}), ...(asn !== null ? { asn } : {}), ...(found === "down" ? { gas: 0 } : gas !== FAUCET_GAS ? { gas: Number(gas) } : {}), ...(grantee !== undefined ? { account: grantee, amount: amount.toString() } : quantumAmount !== undefined ? { amount: amount.toString() } : {}) };
    tickets.set(ticket.id, ticket);
    queue.push(ticket);
    if (grantee !== undefined) { builderAccounts.set(grantee, t); builderAddresses.set(to, t); builderDaily.push(t); } else addresses.set(to, t);
    if (ip !== undefined) ips.set(ip, t);
    if (net !== undefined) nets.set(net, [...(nets.get(net) ?? []), t]);
    if (asn !== null) asnHours.set(asn, [...(asnHours.get(asn) ?? []), t]);
    if (grantee === undefined) hourly.push(t);
    if (store?.claim) {
      // With a database, other instances take requests too. The limits are checked against all of them as the request is written. Until then
      // the worker leaves the request alone, and if the store turns it away, the request is taken back as if it had never been made.
      ticket.claiming = true;
      let turned: ClaimRefusal | null = null;
      try {
        turned = await store.claim(ticket, { addressMs, ipMs, maxPerHour: o.maxPerHour, ...(grantee === undefined && asn !== null && network && network.perHour > 0 ? { perAsnPerHour: network.perHour } : {}), ...(grantee !== undefined ? { builder: { accountMs: builderMs, maxPerDay: builder!.maxPerDay } } : once ? { once: address } : {}) });
      } catch (e) {
        console.error(`faucet: cannot write the request: ${(e as Error).message}`);
        unqueue(ticket);
        return answer(503, "The faucet cannot save requests right now, so this one was turned away, not lost: nothing was taken from you. Try again in a moment.", { "Retry-After": "5" });
      }
      ticket.claiming = false;
      if (turned) {
        unqueue(ticket);
        const wait = turned === "address" || turned === "once" ? addressMs : turned === "ip" ? ipMs : turned === "account" || turned === "builder-address" ? builderMs : turned === "day" ? DAY : HOUR;
        return counted(turnedAway(turned, wait));
      }
    }
    trim();
    save();
    if (started && !running) void process().catch((e) => console.error(`faucet: ${(e as Error).message}`));
    return { status: 202, body: { ticket: ticket.id, position: queue.indexOf(ticket) + 1, to, amount: amount.toString() } };
  }

  // --- the signed claim: the proof that the claimer controls the address comes first, and the request then goes through `submit` as it always did
  const challengeKey = o.key ? claimKey(o.key) : null;

  /** Uses up a page pass or a message's nonce for good until `expiresAt`. True for the first use, false for a later one, "down" when the store cannot say. */
  async function useUp(nonce: string, expiresAt: number): Promise<boolean | "down"> {
    if (usedPasses.has(nonce)) return false;
    usedPasses.set(nonce, expiresAt);
    if (!store?.usePass) { void save(); return true; }
    try {
      return await store.usePass(nonce, expiresAt);
    } catch (e) {
      usedPasses.delete(nonce);
      console.error(`faucet: cannot write a use: ${(e as Error).message}`);
      return "down";
    }
  }

  /**
   * The address a signed claim proves, or the refusal. Regular: the signer of the message is the address. Quantum: the address is a Quantum Safe account that accepts the signature through its own ERC-1271 check.
   * Direct: the address is the one the claimed level and ML-DSA public key make (CREATE2, no chain read), and the chain's own ML-DSA precompile accepts the signature of the message under that key.
   */
  async function proven(message: unknown, signature: unknown, regularOnly: boolean, key: { level?: unknown; publicKey?: unknown } = {}): Promise<{ to: string; direct?: true } | FaucetAnswer> {
    const c = typeof signature === "string" ? readChallenge(message, challengeKey!, o.chainId, now()) : null;
    if (!c || (c.kind !== "regular" && !quantum)) return answer(403, CHALLENGE_WORDS, undefined, "challenge");
    const first = await useUp(c.nonce, c.expiresAt);
    if (first === "down") return answer(503, CLAIM_DOWN_WORDS, { "Retry-After": "5" });
    if (!first) return answer(403, CHALLENGE_WORDS, undefined, "challenge");
    const refused = answer(403, SIGNATURE_WORDS, undefined, "signature");
    if (!BYTES.test(signature as string)) return refused;
    if (c.kind === "regular") {
      try {
        return (await recoverMessageAddress({ message: message as string, signature: signature as Hex })).toLowerCase() === c.address ? { to: c.address } : refused;
      } catch {
        return refused;
      }
    }
    if (regularOnly) return refused;
    if (c.kind === "direct") {
      const l = directLevel(key.level), pk = key.publicKey;
      if (!l || typeof pk !== "string" || !BYTES.test(pk) || pk.length !== 2 + 2 * l.key || (signature as string).length !== 2 + 2 * l.signature || directAddress(l, pk as Hex) !== c.address) return refused;
      try {
        const said = await o.reth.rpc!("eth_call", [{ to: l.precompile, data: concat([pk as Hex, signature as Hex, hashMessage(message as string)]) }, "latest"]);
        return said === ONE_WORD ? { to: c.address, direct: true } : refused;
      } catch (e) {
        if (e instanceof RethError && e.answered) return refused;
        console.error(`faucet: ${(e as Error).message}`);
        return answer(503, CLAIM_DOWN_WORDS, { "Retry-After": "5" });
      }
    }
    try {
      if (!(await quantum!.accounts.accountsAmong([c.address])).accounts.has(c.address)) return refused;
    } catch (e) {
      console.error(`faucet: cannot read the database: ${(e as Error).message}`);
      return answer(503, CLAIM_DOWN_WORDS, { "Retry-After": "5" });
    }
    try {
      const said = await o.reth.rpc!("eth_call", [{ to: c.address, data: isValidSignatureCall(message as string, signature as Hex) }, "latest"]);
      return typeof said === "string" && said.length === 66 && said.toLowerCase().startsWith(ERC1271_MAGIC) ? { to: c.address } : refused;
    } catch (e) {
      if (e instanceof RethError && e.answered) return refused;
      console.error(`faucet: ${(e as Error).message}`);
      return answer(503, CLAIM_DOWN_WORDS, { "Retry-After": "5" });
    }
  }

  /** The sign-in with GitHub, when the builder grant is on. It hands an account it has read to the same submit as a plain request. */
  const signIn: SignIn | null = builder && account ? createSignIn(builder, {
    fetch: doFetch, now,
    grant: (to, who, ip) => submit(to, { ip }, who),
    early: (to, ip) => {
      forget(now());
      const b = builderAddresses.get(to);
      if (b !== undefined) return { outcome: "address", wait: Math.ceil((b + builderMs - now()) / 1000) };
      const h = hashed(clientKey(ip));
      const i = h === undefined ? undefined : ips.get(h);
      if (i !== undefined) return { outcome: "ip", wait: Math.ceil((i + ipMs - now()) / 1000) };
      if (builderDaily.length >= builder.maxPerDay) return { outcome: "day", wait: Math.ceil((builderDaily[0]! + DAY - now()) / 1000) };
      return null;
    },
  }) : null;

  load();

  return {
    on: account !== null,
    address,
    served: () => addresses.size,
    queued: () => queue.length,
    oldestQueued: () => queue[0]?.at ?? null,
    isLeading: () => leading,
    process,
    ready: () => loaded,
    async find(id) {
      const t = tickets.get(id);
      if (t) return viewOf(t);
      const r = await store?.find?.(id);
      return r ? viewOf(r) : null;
    },
    async close() {
      if (timer) clearInterval(timer);
      timer = undefined; started = false;
      await running?.catch(() => {});
      await save();
      await writeRefusals();
      await leader.release();
    },
    /** Waits for the batch in hand to end, then writes everything as it stands. */
    flush: async () => {
      await running?.catch(() => {});
      await save();
      await writeRefusals();
    },

    pagePass: () => (pagePassOn ? (() => { const nonce = randomBytes(16).toString("base64url"), issued = String(Math.floor(now() / 1000)).padStart(10, "0"); return nonce + issued + signPass(nonce, issued); })() : null),

    async info() {
      const t = now();
      // The count and the chain are read together, so the answer waits for the slowest and not for the sum.
      const payouts = store?.payouts ? store.payouts(t - (t % 86400_000)).catch(() => null) : Promise.resolve(null);
      let balance: string | null = null, balanceBlock: number | null = null;
      if (address) {
        // Read at the final head (reth's finalized block is Canton's head), named by its number: the number is read first and the balance at that number, so the two belong together.
        const at = o.reth.block && o.reth.balanceAt ? await o.reth.block("finalized").then((b) => b?.number ?? null, () => null) : null;
        if (at !== null) balance = await o.reth.balanceAt!(address, at).then((b) => (balanceBlock = at, b.toString()), () => null);
        if (balance === null) balance = await o.reth.balance(address).then((b) => b.toString(), () => null);
      }
      const p = await payouts;
      return {
        on: account !== null, address, balance, balanceBlock, amount: o.amountWei.toString(), perAddressSeconds: o.perAddressSeconds, perIpSeconds: o.perIpSeconds,
        maxPerHour: o.maxPerHour, oncePerAddress: once, networkLimits: network !== null && (network.blocked.size > 0 || network.perHour > 0), swapUrl, queue: queue.length, batch: o.batch, sentToday: p?.sent ?? null, finalToday: p?.final ?? null, beingProven: p?.beingProven ?? null,
        captcha: o.captcha && { siteKey: o.captcha.siteKey, scriptUrl: o.captcha.scriptUrl, widgetClass: o.captcha.widgetClass, action: o.captcha.action || null },
        builder: builder
          ? { on: account !== null, amount: builder.amountWei.toString(), perAccountSeconds: builder.perAccountSeconds, minAccountAgeDays: builder.minAccountAgeDays, maxPerDay: builder.maxPerDay }
          : { on: false, amount: null, perAccountSeconds: null, minAccountAgeDays: null, maxPerDay: null },
        ...(quantum ? { quantum: { on: account !== null, amount: quantum.amountWei.toString() }, direct: account !== null } : {}),
      };
    },

    ticket(id) {
      const t = tickets.get(id);
      return t ? viewOf(t) : null;
    },

    start() {
      if (!account || started) return;
      started = true;
      const tick = () => void process().catch((e) => console.error(`faucet: ${(e as Error).message}`));
      timer = setInterval(tick, o.tickMs ?? 1000);
      timer.unref();
      if (queue.length) tick();
    },
    stop() {
      if (timer) clearInterval(timer);
      timer = undefined; started = false;
      if (running) halted = true; // the batch in hand ends after its current send
    },

    request: (raw, caller = {}) => submit(raw, caller),

    challenge(raw, kind) {
      if (!address) return answer(503, "The faucet is off.");
      const to = typeof raw === "string" ? raw.toLowerCase() : "";
      if (!ADDRESS.test(to)) return answer(400, "That is not an address. An address is 0x and 40 hex digits.");
      if (kind !== "regular" && !((kind === "quantum" || kind === "direct") && quantum)) return answer(400, 'The kind is "regular", or "quantum" or "direct" where the faucet gives quantum accounts their own amount.');
      return { status: 200, body: { message: issueChallenge(challengeKey!, to, kind, o.chainId, now()) } };
    },

    async claim(body, caller = {}) {
      if (!address) return answer(503, "The faucet is off.");
      const given = typeof body === "object" && body !== null ? (body as { message?: unknown; signature?: unknown; level?: unknown; publicKey?: unknown }) : {};
      const done = await proven(given.message, given.signature, false, given);
      return "to" in done ? submit(done.to, caller, undefined, done.direct) : done;
    },

    async builderStartSigned(message, signature, ip) {
      if (!signIn) return null;
      const done = await proven(message, signature, true);
      if ("to" in done) return signIn.start(done.to, ip);
      return { location: backTo(done.status === 503 ? "problem" : "signature") };
    },

    builderStart: (address, ip) => (signIn ? signIn.start(address, ip) : null),
    builderCallback: async (query, ip, cookie) => (signIn ? signIn.callback(query, ip, cookie) : null),
  };
}
