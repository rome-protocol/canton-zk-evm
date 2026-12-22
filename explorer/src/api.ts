import type { Lifecycle } from "./block-times.ts";
import type { FaucetInfo } from "./faucet/faucet-client.ts";
import type { FrameTxFacts } from "./pages/txFrames.ts";
/** What the server's API answers, as the pages read it. The server's field test holds each answer to exactly these fields. */
export interface LatestBlock { number: number; hash: string; timestamp: number; txCount: number; updateId: string; recordTime: string }
/** A notice of the operators: plain text, the two times, and optionally the level ("major" is the large banner, "info" a slim line with no times) and a link to a page that explains it. */
export interface StatusNotice { text: string; startsAt: string; endsAt: string; level?: "major" | "info"; link?: { url: string; label: string } }

export interface ApiStatus {
  chainId: number;
  chainName: string;
  /** The Canton network the chain runs on, as the header names it; null when the explorer has not been told. */
  networkName: string | null;
  /** `logo` is the path of the coin's mark on this site when the explorer names one for it; absent from a server older than this page, and null when none is set. */
  coin: { symbol: string; decimals: number; logo?: string | null };
  /** `programVK`, `rootC` and `file` are the current key, the last range. `keys` lists every key and the block it starts at; a server from before key ranges does not send it. */
  pins: { programVK: string; rootC: string; file: string; keys?: { fromBlock: number; programVK: string; rootC: string; /** The ZisK release the key is under, as 1.3.1, 1.3.2 or 1.4.0; a server from before releases were named does not send it, and the key is 1.3.1's. */ zisk?: string; /** What the key's blocks are proven with: the wrapped PLONK proof or the plain STARK; a server from before the STARK does not send it, and the key is PLONK's. */ kind?: "plonk" | "stark" }[];
    /** The fold keys, a chain of their own beside `keys`; a server from before checkpoints does not send them. */ foldKeys?: { fromBlock: number; foldRoot: string }[] };
  /** True when reth and Canton can be read and every check the index runs passes. */
  ok: boolean;
  /** True while the explorer is still reading up to the newest block, for the first time or after a new run. `ok` is false meanwhile. A failed check or a failed look is never "starting". */
  starting: boolean;
  problems: string[];
  evm: boolean;
  canton: boolean;
  final: { number: number; hash: string; timestamp: number; recordTime: string } | null;
  proving: { number: number; hash: string; timestamp: number } | null;
  /** The newest final blocks, newest first. */
  latest: LatestBlock[];
  signers: { operator: string; confirmer: string } | null;
  faucet: { on: boolean };
  /** True when this explorer serves the public RPC at /rpc. */
  publicRpc: boolean;
  /** True when this explorer serves a block's STARK proof by its hash (`GET /api/proof/<sha256>`); the proof cards link to it only then. Absent from a server older than this: read as false. */
  proofRoute?: boolean;
  /** The least priority fee (tip) in wei per gas that the public RPC takes, as a decimal string; "0" is no floor. Absent from a server older than this. */
  rpcMinTipWei?: string;
  /** True when this deployment names its own test and load addresses (OWN_ADDRESSES). Absent from a server older than this page: read as false. */
  ownTraffic?: boolean;
  /** The Ostia Swap site and the Ostia Bridge site, when this deployment names them (https addresses); null when it does not. Absent from a server older than this: read as null. */
  swapUrl?: string | null;
  bridgeUrl?: string | null;
  /** True when this explorer has the Quantum Safe page (`GET /api/quantum`); the header links to it only then. Absent from a server older than this: read as false. */
  quantumSafe?: boolean;
  /** The paid path, while the buy worker is on: what one coin costs in Canton Coin (`price`) and the least buy (`minBuy`), both plain decimal text, the party to send Canton Coin to, and whether the stock is `open` or `sold out`. Absent when the worker is off, and from a server older than this. */
  paidPath?: { price: string; minBuy: string; party: string; state: "open" | "sold out" };
  /** A message about planned work, set by the operators: its plain text and the ISO times it starts and ends. Null when there is none (or it has ended); absent from a server older than this. */
  notice?: StatusNotice | null;
  /** Every notice that has not ended, major first; a server from before this field has only `notice`. */
  notices?: StatusNotice[];
  /** The newest block the index holds, how many blocks it is behind Canton's finalized head (null while unknown), where stage 2 is, and the chain instance. */
  indexHead: number | null;
  indexLag: number | null;
  deriveCursor: number | null;
  chainInstance: string | null;
}

/** One fact read from a proof's own bytes, with whether it matches: the two keys against the explorer's pins, the hash against the block. */
export interface Fact { value: string | null; ok: boolean }
export interface Transfer { symbol: string; decimals: number; to: string; value: string }
export interface BlockRow { hash: string; from: string; to: string | null; success: boolean | null; transfer: Transfer | null; /** The transaction type; a server from before it was sent does not send it. */ type?: number }
/** The block record on Canton, for a block that is final. The three hex fields are exactly what the record holds. */
export interface CantonSide {
  updateId: string;
  recordTime: string;
  template: string;
  /** What the block is proven with: the wrapped PLONK proof, which the record holds, or the plain STARK, which the record names by its SHA-256. A server from before the STARK does not send it: read as PLONK. */
  proofKind?: "plonk" | "stark";
  /** The SHA-256 of a STARK block's proof (64 lowercase hex digits), by which the proof is fetched and checked; null for a PLONK block. */
  proofSha256?: string | null;
  /** The size of the wrapped proof; null for a STARK block, whose record holds no proof bytes. */
  proofBytes: number | null;
  /** Null when the proof is not 1,344 bytes of hex, so its facts cannot be read, and for a STARK block, whose facts are read from the proof by Verify. */
  proof: { programVK: Fact; rootC: Fact; blockHash: Fact } | null;
  hashesMatch: boolean;
  headerHex: string;
  txsHex: string;
  proofHex: string;
}
/** The Canton side as the REST block route gives it: every fact, and none of the record's hex (that is /record, fetched when Verify is pressed). */
export type CantonSummary = Omit<CantonSide, "headerHex" | "txsHex" | "proofHex">;
/** What Canton shows of the swap a leg is one side of (a payment that settled a venue's trade, or the deposit that redeemed its funded claim), or of the twin it moves: a payment into a registered vault of a pinned token is a lock, one the vault released is a release. No Canton party is part of it. */
export interface LegCanton { role: "venue-trade" | "funded-claim" | "lock" | "release"; amount: string | null; instrument: { admin: string; id: string } | null; settledUpdateId: string | null; recipient: string }
/** A gateway leg inside a block's or a transaction's answer, with the Canton side of its swap (null on a leg that is not one). */
export interface BlockLeg {
  block: number; legIndex: number; txIndex: number; logIndex: number; kind: string; legId: string; token: string; account: string; amount: string;
  /** The registered gateway that wrote the leg (null for the first gateway). */
  gateway?: string | null;
  txHash: string | null; updateId: string | null; canton: LegCanton | null;
}
export interface ApiBlock {
  /** "unindexed": final on Canton, and the explorer's indexer has not written the block yet (the status says when the indexer is behind or stopped). */
  status: "final" | "proving" | "unindexed" | "genesis";
  number: number;
  hash: string;
  parentHash: string;
  timestamp: number;
  txCount: number;
  gasUsed: number;
  gasLimit: number;
  /** In wei, as a decimal string. */
  baseFee: string | null;
  miner: string;
  stateRoot: string;
  /** For block 0 only: whether block 1's record names this block as its parent. */
  genesisReferenced: boolean | null;
  canton: CantonSide | null;
  transactions: BlockRow[];
  legs: BlockLeg[];
}
export interface Log { address: string; topics: string[]; data: string }
/** Where a transaction is. Pending: in reth's pool. Proving: in a block that is being proven. Final: in a block that is final on Canton. Unindexed: in a block Canton holds that the explorer has not indexed yet. Replaced and dropped: it will not be in a block. */
export type TxState = "pending" | "proving" | "unindexed" | "final" | "replaced" | "dropped";
/** Where a transaction has been, from the producer's journal and the API. A stage that has no time is null, and so is the whole of it when no row is kept. */
export interface TxLifecycle {
  state: string; reason: string | null; acceptedAt: string | null; acceptedVia: string | null; includedAt: string | null; attempts: number; leftOutReason: string | null;
  proofStartedAt: string | null; proofEndedAt: string | null; submittedAt: string | null; committedAt: string | null; finalAt: string | null; finalBlock: number | null; timeToFinalMs: number | null;
}
interface ApiTxCommon {
  hash: string;
  /** The state, with "waiting" for pending. */
  status: "final" | "proving" | "unindexed" | "waiting" | "replaced" | "dropped";
  state: TxState;
  /** A plain sentence about why, when there is one. */
  reason: string | null;
  lifecycle: TxLifecycle | null;
  block: { number: number; hash: string | null; updateId: string | null } | null;
  from: string;
  to: string | null;
  nonce: number;
  gasUsed: number | null;
  gasPrice: string | null;
  fee: string | null;
  success: boolean | null;
  logs: Log[];
  transfer: Transfer | null;
  toToken: string | null;
  /** The contract this transaction created. */
  created: string | null;
  /** The gateway legs it caused. */
  legs: BlockLeg[];
}
/** A transaction that reth holds, in its pool or in a block. */
export interface ApiTxSeen extends ApiTxCommon {
  /** In wei, as a decimal string. */
  value: string;
  type: number;
  gas: number;
  input: string;
}
/** A transaction the explorer accepted but reth no longer holds: it is being sent again, or it was replaced or dropped. Only who sent it and its nonce are known. */
export interface ApiTxUnseen extends ApiTxCommon {
  value: null;
  type: null;
  gas: null;
  input: null;
}
export type ApiTx = ApiTxSeen | ApiTxUnseen;
export interface ApiAddress {
  address: string;
  kind: "account" | "contract" | "token";
  /** In wei, as a decimal string. */
  balance: string;
  nonce: number;
  token: { name: string; symbol: string; decimals: number } | null;
  createdBy: { txHash: string; block: number } | null;
}

/** A failed call: the server's plain message, or a plain one of ours when it could not be reached. */
export class ApiError extends Error {
  readonly status: number;
  /** True when the answer is the 503 with `paused: true`: Ostia is paused for a few minutes and nothing is lost. */
  readonly paused: boolean;
  constructor(message: string, status: number, paused = false) { super(message); this.status = status; this.paused = paused; }
}

const UNREADABLE = "The explorer cannot read the chain right now.";
/** What a pause says, when its answer carries no words of its own. It is the wording of the API's own pause. */
export const PAUSED = "Ostia is paused for a few minutes. Nothing is lost. Try again shortly.";

/** `signal` is optional and none is set by default: some requests (CSV exports, statistics) may take long. */
async function call(path: string, accept: readonly number[], signal?: AbortSignal): Promise<{ status: number; body: unknown }> {
  let res: Response;
  try {
    res = await fetch(path, { headers: { accept: "application/json" }, signal });
  } catch {
    throw new ApiError(UNREADABLE, 0);
  }
  const body: unknown = await res.json().catch(() => null);
  // A 503 with `paused: true` is the pause of a handover or a release, whatever the route: it is read before the status that a 503 may be.
  if (res.status === 503 && body && typeof body === "object" && "paused" in body && body.paused === true) {
    throw new ApiError("error" in body && typeof body.error === "string" ? body.error : PAUSED, 503, true);
  }
  if (!accept.includes(res.status)) {
    const message = body && typeof body === "object" && "error" in body && typeof body.error === "string" ? body.error : UNREADABLE;
    throw new ApiError(message, res.status);
  }
  return { status: res.status, body };
}

/** The status. The server answers 503 with the same fields when a check fails or a node cannot be read, and the pages show that state, so it is an answer here too. */
export async function readStatus(signal?: AbortSignal): Promise<ApiStatus> {
  const { body } = await call("/api/status", [200, 503], signal);
  if (!body || typeof body !== "object" || !("chainId" in body)) throw new ApiError(UNREADABLE, 503);
  return body as ApiStatus;
}
/** The status with no timeout (the pages hand this to react-query, which calls it with its own argument). */
export const getStatus = (): Promise<ApiStatus> => readStatus();

/** One check of /api/health: the word it counts for (`ok`, `degraded` or `down`). */
export interface HealthCheck { id: string; role: string; status: "ok" | "degraded" | "down"; value?: unknown; detail: string | null }
/** What /api/health says: the overall word, whether the index is still starting, and every check it runs. */
export interface ApiHealth { status: "ok" | "degraded" | "down"; starting: boolean; problems: string[]; checks: HealthCheck[] }

/** The health. The server answers 503 with the same fields when a check is down, so that is an answer here too. A body without the list of checks is not one. */
export async function getHealth(): Promise<ApiHealth> {
  const { body } = await call("/api/health", [200, 503]);
  if (!body || typeof body !== "object" || !("checks" in body) || !Array.isArray(body.checks)) throw new ApiError(UNREADABLE, 503);
  return body as ApiHealth;
}

/** A token or verified contract whose name starts with what was typed. */
export interface SearchMatch { kind: "token" | "contract"; name: string; symbol: string | null; address: string; warning?: string | null; logo?: string | null; path: string }
/** What the search found: the page to open (the first match, for a name), and every match when a name matched more than one. */
export type SearchResult = { found: true; path: string; matches: SearchMatch[] } | { found: false; message: string };

/** What the search box typed is: the page to open, or the server's own "not found" message. */
export async function search(q: string): Promise<SearchResult> {
  try {
    const { body } = await call(`/api/search?q=${encodeURIComponent(q)}`, [200]);
    const found = body as { path: string; matches?: SearchMatch[] };
    return { found: true, path: found.path, matches: found.matches ?? [] };
  } catch (e) {
    if (e instanceof ApiError && e.status === 404) return { found: false, message: e.message };
    throw e;
  }
}

/** A page of a list, newest first. `next` is the cursor of the following page, null on the last. */
export interface Page<T> { items: T[]; next: string | null }
export interface BlockListItem { number: number; hash: string; timestamp: number; txCount: number; gasUsed: number; gasLimit: number; miner: string; legsCount: number; baseFee: string; updateId: string; recordTime: string;
  /** ZisK's time for the block, and the way from the producer's cut to Canton's record time, in seconds; null where the producer's journal has no times. */
  proofSeconds: number | null; finalSeconds: number | null; commitSeconds: number | null }
export type BlockFilter = "all" | "transactions" | "empty";
/** What a listed transaction moved in tokens: how many moves (counted to a cap, `more` past it) and the first; the whole object is null while stage 2 has not reached its block. */
export interface TokenMove { token: string; amount: string | null; tokenId: string | null; standard: string | null; decimals: number | null }
export interface TokenMoves { count: number; more: boolean; first: TokenMove | null }
/** What is known of an address for showing it by name (GET /api/labels): `kind` is null for an address the index holds nothing of; `amount`s of a token are in base units, shown with its `decimals`. */
/** What an address is, by one rule everywhere: quantum-safe (an account only an ML-DSA key controls), else contract (it has code), else standard (an ordinary account an ECDSA key controls). */
export type AccountType = "quantum-safe" | "contract" | "standard";
export interface Label { address: string; name: string | null; symbol: string | null; kind: "token" | "contract" | "account" | null; standard: string | null; decimals: number | null; verified: boolean;
  /** The address's label by the one rule; null where it is not known yet (a block above the one the Quantum Safe accounts are counted to), and then no label is shown. Absent in an older answer. */
  accountType?: AccountType | null;
  /** A warning to show beside the name (a token that carries the symbol of one of Rome's own and is not it); null for any other address. */
  warning?: string | null;
  /** The path of the token's logo on this site; null or absent where it has none (a token with a warning never has one). */
  logo?: string | null }
/** The newest transactions: a page with how many the chain holds (null where the rollups cannot say, and for a filtered list) and when that was counted to. */
export interface TxsPage extends Page<TxListItem> { total: number | null; totalAsOfBlock: number | null; totalAsOf: string | null }
export interface TxListItem { hash: string; block: number; index: number; timestamp: number; from: string; to: string | null; value: string; nonce: number; type: number; gasUsed: number; gasPrice: string; success: boolean; created: string | null; methodId: string | null; tokenMoves: TokenMoves | null;
  /** The Canton update that settled the transaction's block, and the time Canton recorded it. */
  updateId: string; recordTime: string }
/** An attempt at a block that is not final: where it is, and when each step happened (UTC, ISO). Nothing here is a fact of the chain until the block is final. */
export interface InFlightAttempt {
  number: number; strategy: string; cutReason: string; stage: "cut" | "built" | "proving" | "proved" | "submitted" | "committed";
  txCount: number | null; poolWaiting: number | null;
  cutAt: string; builtAt: string | null; proofStartedAt: string | null; proofEndedAt: string | null; submittedAt: string | null; answeredAt: string | null; outcome: string | null;
}
/** A transaction that is not final: waiting in reth's pool, or in a block being proven. `at` is when the explorer accepted it (UTC, ISO). */
export interface InFlightTx { hash: string; stage: "waiting" | "proving"; at: string }
/** `pending` is how many transactions the journal holds as pending (accepted, in no block yet) and when it was counted (UTC, ISO), the same journal as `transactions`, which lists only the newest. */
export interface InFlight { final: false; attempts: InFlightAttempt[]; poolWaiting: { waiting: number; at: string } | null; pending: { count: number; at: string }; transactions: InFlightTx[] }

export const getBlocks = async (limit: number) => (await call(`/api/blocks?limit=${limit}`, [200])).body as Page<BlockListItem>;
export const getTxs = async (limit: number) => (await call(`/api/txs?limit=${limit}`, [200])).body as Page<TxListItem>;
export const getInFlight = async () => (await call("/api/in-flight", [200])).body as InFlight;

/** The windows of the stats routes, and the metrics /api/stats/series draws. */
export type StatsWindow = "1h" | "6h" | "24h" | "7d" | "30d";
export const STATS_WINDOWS: readonly StatsWindow[] = ["1h", "6h", "24h", "7d", "30d"];
/** A time as its middle and its 95th percentile, in seconds, and how many facts it is read from (null where there is none). `capped`: a figure at the top of the histogram's range. */
export interface StatsSpread { median: number; p95: number; samples: number; capped: boolean }
export interface StatsSize { size: string; median: number | null; p95: number | null; samples: number; capped: boolean }
export interface StatsLostItem { txHash: string; state: string; reason: string | null; at: string }
export interface StatsSummary {
  window: StatsWindow; rows: "minute" | "hour" | "day"; from: string; to: string; asOf: string | null; dataSince: string | null;
  tps: { now: number; peak: number | null; peakAt: string | null };
  blockTime: StatsSpread | null; timeToFinal: StatsSpread | null; commitTime: StatsSpread | null; served: StatsSpread | null;
  proofTime: (StatsSpread & { bySize: StatsSize[] }) | null;
  txsPerBlock: { mean: number | null; median: number | null; max: number | null; nonEmptyMean: number | null; nonEmptyMedian: number | null };
  blocks: { count: number; empty: number; busy: number; /** Committed attempts over the decided ones (committed, refused, failed, unknown), not a per-height first-try share; null when none was decided. */ firstTry: number | null; bySize: { size: string; count: number }[] };
  /** `successRate` is accepted transactions that became final over those and the lost and dropped ones; an EVM revert is not in it. `reverted` is the EVM-status count (a normal outcome); `failed` is its deprecated name. */
  txs: { count: number; failed: number; reverted: number; successRate: number | null; accepted: number; acceptedFinal: number; lost: number; droppedByChain: number; delayedByRedo: number; allTime: { total: number; asOfBlock: number; asOf: string } | null };
  attempts: { total: number; committed: number; unknown: number; decided: number; refused: number; failed: number; notTaken: number; refusedShare: number | null; failedShare: number | null; notTakenShare: number | null };
  fullness: number | null;
  canton: { argumentBytesPerBlock: number | null; argumentBytesPerTx: number | null; trafficBytesPerBlock: number | null; trafficReported: number };
  prover: { maxBusyRatio10m: number | null; windowsOver: number; windowsCounted: number; windowSeconds: number; loadedAbove: number; meanBusyRatio: number; busyMs: number; /** Absent from a server older than this page: the row is then left out. */ byProver?: { prover: string; busyMs: number; proofs: number; busyShare: number }[] };
  quality: { withoutAcceptanceTime: number; clockSkew: number };
  /** Absent from a server older than this page: the page then shows the rule's p95 as unknown. */
  rule?: { slowAboveSeconds: number; hoursCounted: number; hoursMeasured: number; hoursAbove: number | null; worstHourP95: number | null; worstHourAt: string | null; windowsOverByDay: { day: string; windowsOver: number; windowsCounted: number }[] };
  test: { blocks: number; txs: number; attempts: number; proverBusyMs: number };
  today: { date: string; activeAddresses: number | null; newAddresses: number | null; newContracts: number | null; verifiedContracts: number | null; countedAt: string | null } | null;
  waiting: { open: number; pool: { waiting: number; at: string; ageSeconds: number } | null };
  acceptedNotFinal: {
    normal: number | null; slow: number | null; stuck: number; beingProven: number; waiting: number; noAcceptanceTime: number;
    slowAfterSeconds: number | null; stuckAfterSeconds: number; listed: { txHash: string; state: string; ageSeconds: number; acceptedAt: string }[];
  };
  /** `since`: the start of the lost count (LOST_SINCE, an ISO time), or null for all time; a lost transaction accepted before it is not counted or listed. */
  lost: { window: number; total: number; listed: StatsLostItem[]; since: string | null };
  dropped: { window: number; total: number; listed: StatsLostItem[] };
  replaced: { window: number; total: number };
  cutting: { strategy: string; since: string } | null;
  faucet: StatsSummaryFaucet;
}
export type StatsMetric = "txs" | "tps" | "busiest_minute_tps" | "blocks" | "empty_blocks" | "txs_per_block" | "success_rate" | "time_to_final_p50" | "time_to_final_p95" | "proof_time_p50" | "proof_time_p95" | "busy_ratio";
export interface StatsSeries { metric: string; unit: string; window: StatsWindow; step: "1m" | "10m" | "1h" | "1d"; from: string; to: string; asOf: string | null; points: { at: string; value: number | null }[] }
/** The API's own description (OpenAPI), which the API page lists its routes from. */
/** The limits the server holds, as its description states them (each group is there as the server applies it). */
export interface ApiLimits {
  pageSize?: number; rpcPerMinute?: number;
  rest?: { perSecond: number; burst: number };
  etherscan?: { perSecond: number; perMinute: number; maxPageBytes?: number };
  verification?: { perHour: number; maxBodyKb: number };
  streams?: { perClient: number };
}
export interface OpenApiDoc {
  info?: { "x-limits"?: ApiLimits };
  /** `/api` itself is the Etherscan-compatible door: it is listed only where the server serves it, with each module's actions in `x-modules`. */
  paths?: Record<string, Partial<Record<"get" | "post", { summary?: string; "x-modules"?: Record<string, string[]> }>>>;
}
export const getOpenApi = async () => (await call("/api/openapi.json", [200])).body as OpenApiDoc;
export const getTwins = async () => (await call("/api/twins", [200])).body as TwinsOverview;
export const getQuantum = async () => (await call("/api/quantum", [200])).body as QuantumOverview;
export const getStatsSummary = async (window: StatsWindow) => (await call(`/api/stats/summary?window=${window}`, [200])).body as StatsSummary;
export const getStatsSeries = async (metric: StatsMetric, window: StatsWindow, step?: StatsSeries["step"]) =>
  (await call(`/api/stats/series?metric=${metric}&window=${window}${step ? `&step=${step}` : ""}`, [200])).body as StatsSeries;

/** The checkpoint that covers a block: one folded proof of a window of blocks, with the keys it was folded under (0x) and the folded proof's size. */
export interface CheckpointRef { first: number; last: number; count: number; recordTime: string; contractId: string; programVK: string; rootC: string; foldRoot: string; proofBytes: number }
/** A checkpoint with the folded proof (hex) and the hashes of its window's blocks in order, as `/api/checkpoints/{first}` gives it. */
export interface Checkpoint extends CheckpointRef { proof: string; hashes: string[] }
/**
 * What /api/blocks/:id adds to a block's page: the producer's times for the attempt that made it (null when the journal holds none) and its gateway legs.
 * `checkpoint` is null for a block no checkpoint covers (yet); a server from before checkpoints does not send it.
 */
export interface BlockDetail { number: number; legsCount: number | null; derived: boolean; lifecycle: Lifecycle | null; checkpoint?: CheckpointRef | null }
/** A checkpoint by the number of its window's first block; read only when Verify is pressed. */
export const getCheckpoint = async (first: number) => (await call(`/api/checkpoints/${first}`, [200])).body as Checkpoint;
export const getBlockDetail = async (id: string) => (await call(`/api/blocks/${encodeURIComponent(id)}`, [200])).body as BlockDetail;
/** The faucet's own address, or null when it has none (the faucet is off). */
/** What /api/faucet says; null when the faucet is off or cannot be read. */
export const getFaucetInfo = async () => { try { return (await call("/api/faucet", [200])).body as FaucetInfo; } catch { return null; } };
export const getFaucetAddress = async () => ((await call("/api/faucet", [200])).body as { address?: string | null }).address ?? null;
/** A block as /api/blocks/:id gives it: the block's own facts, the Canton summary with no record hex, and no list of transactions. */
export type BlockSummary = Omit<ApiBlock, "transactions" | "canton"> & { canton: CantonSummary | null; legsCount: number | null; derived: boolean; lifecycle: Lifecycle | null };
export const getBlockSummary = async (id: string) => (await call(`/api/blocks/${encodeURIComponent(id)}`, [200])).body as BlockSummary;
export const getBlock = async (id: string) => (await call(`/api/block/${encodeURIComponent(id)}`, [200])).body as ApiBlock;
export const getTx = async (hash: string) => (await call(`/api/tx/${encodeURIComponent(hash)}`, [200])).body as ApiTx;
/** What /api/txs/:hash adds to a transaction: the stage 2 fields, null until its block is derived. `derived` is false while the explorer has not read the block's calls. */
export type ApiTxDetail = Omit<ApiTxSeen, "logs"> & {
  derived: boolean; callCount: number | null; revertReason: string | null;
  /** Its place in its block, 0-based; null until a block holds it. */
  index: number | null;
  /** In wei, as the sender signed them; null for a legacy transaction, which has one gas price. */
  maxFeePerGas: string | null; maxPriorityFeePerGas: string | null;
};
export const getTxDetail = async (hash: string) => (await call(`/api/txs/${encodeURIComponent(hash)}`, [200])).body as ApiTxDetail;
export const getAddress = async (address: string) => (await call(`/api/address/${encodeURIComponent(address)}`, [200])).body as ApiAddress;

/** A gateway leg a block recorded, as the legs route gives it. */
export interface LegItem { gateway?: string | null; legIndex: number; txIndex: number; logIndex: number; kind: string; legId: string; token: string; account: string; amount: string }
/** A Canton update that carries a block. `offset` is on the reader party's participant, never the builder's completion offset. */
export interface UpdateItem { updateId: string; recordTime: string; effectiveAt: string | null; participant: string; offset: number; synchronizer: string; block: number | null;
  /** How many EVM transactions the update settled (its block's); null for an update that carries no block. */
  txCount: number | null }
/** The legs of a block by kind; a payment here is one that is neither a lock nor a release. */
export interface UpdateLegs { total: number; deposit: number; withdrawal: number; payment: number; lock: number; release: number }
/**
 * What the External calls list adds to an update, each null where nothing holds it. `status` and `attempts` come from the producer's journal (`first`: committed on the first attempt,
 * `retried`: after more); `settleSeconds` runs from `settleFrom` (the proof's start, or the block's own timestamp) to Canton's record time; `legs` waits for the block's legs to be indexed.
 */
export interface UpdateRow extends UpdateItem {
  status: "first" | "retried" | null; attempts: number | null; /** How many of the attempts Canton refused. */ refused: number | null; settleSeconds: number | null; settleFrom: "proofStart" | "blockTime" | null;
  submittedTemplate: string | null; submittedChoice: string | null; legs: UpdateLegs | null;
}
export interface UpdateAttempt { number: number; outcome: string; reason: string | null; committed: boolean; cutAt: string; builtAt: string | null; proofStartedAt: string | null; proofEndedAt: string | null; proofOutcome: string | null; submittedAt: string | null; answeredAt: string | null }
export interface TimelineStep { step: "built" | "proofStarted" | "proofDone" | "submitted" | "committed"; at: string; source: "producer" | "block" | "canton" }
export interface UpdateView {
  attempts: UpdateAttempt[]; timeline: TimelineStep[];
  proofCheck: { evidence: "committed update"; confirmers: number; matchesPins: boolean | null; matchesBlock: boolean | null };
}
export type UpdateFilter = "all" | "first" | "retried" | "refused" | "legs";
export type UpdateOrder = "desc" | "asc";
export type CantonWindow = "24h" | "7d";
/** The figures of the External calls header, from the hourly rollup. */
export interface CantonStats {
  asOf: string | null; dataSince: string | null; blocks: number; retriedBlocks: number;
  attempts: { submitted: number; committed: number; refused: number; pending: number; other: number; since: string | null };
  successRate: number | null;
  settlement: { window: CantonWindow; from: string; to: string; blocks: number; averageSeconds: number | null; p95Seconds: number | null; p95Capped: boolean; basis: "proofStart" };
  legs: UpdateLegs;
}
export interface UpdateDetail extends UpdateRow {
  template: { packageId: string; packageName: string | null; module: string; entity: string };
  contractId: string | null;
  blockHash: string | null;
  signatories: { role: string; party: string }[];
  /** What the producer's journal says it submitted for the update; null when the journal does not hold it. */
  producerRecord: { template: string | null; choice: string | null; commandId: string | null; argumentBytes: number | null; trafficBytes: number | null } | null;
  view: UpdateView;
}

/** An update in the window around one. The template and the choice are what the producer's log says it submitted, null where the log does not hold the update; `txCount` is the block's. */
export interface UpdateAroundItem extends UpdateItem { submittedTemplate: string | null; submittedChoice: string | null }

const PAGE = 25;
const cursor = (name: string, c: string | null) => (c ? `&${name}=${encodeURIComponent(c)}` : "");
/** The paged lists. `before` is the cursor of a list that runs newest first, `after` of one that runs in order; null asks for the first page. */
export const getBlockPage = async (before: string | null, limit = PAGE, filter: BlockFilter = "all") => (await call(`/api/blocks?limit=${limit}${cursor("before", before)}${filter === "all" ? "" : `&filter=${filter}`}`, [200])).body as Page<BlockListItem>;
/** The address of the blocks as a file: the newest blocks of the filter, with the list's columns. */
export const blocksCsvPath = (filter: BlockFilter) => `/api/blocks?format=csv&filter=${filter}`;
export type TxFilter = "all" | "failed" | "calls";
/** The final transactions, newest first, a page at a time; `filter` keeps the reverted ones or the calls into contracts (a transaction with input). */
export const getTxPage = async (before: string | null, limit = PAGE, filter: TxFilter = "all") => (await call(`/api/txs?limit=${limit}${cursor("before", before)}${filter === "all" ? "" : `&filter=${filter}`}`, [200])).body as TxsPage;
/**
 * The transactions oldest first, after a key (`next` of the page before) or from the first: the way to open the list's last page. The page count is `total` over the page
 * size where the total is known. Open the last page with `limit` = `total` % size || size (the full size when that is 0), so that it does not repeat rows of the page before;
 * then page on with `after` and the normal size. The page is in the order the server gives it, oldest first.
 */
export const getTxPageOldest = async (after: string | null, limit = PAGE, filter: TxFilter = "all") => (await call(`/api/txs?order=asc&limit=${limit}${cursor("after", after)}${filter === "all" ? "" : `&filter=${filter}`}`, [200])).body as TxsPage;
/** The newest final transactions of the filter as a file, with the list's columns. */
export const txsCsvPath = (filter: TxFilter) => `/api/txs?format=csv&filter=${filter}`;
/** A block's record as Canton holds it, read only when Verify is pressed. */
export const getBlockRecord = async (id: string | number) => (await call(`/api/blocks/${encodeURIComponent(String(id))}/record`, [200])).body as { number: number; hash: string; contractId: string; header: string; txs: string; proof: string | null; proofSha256?: string | null };
export const getBlockTxs = async (id: string, after: string | null, limit = PAGE) => (await call(`/api/blocks/${encodeURIComponent(id)}/transactions?limit=${limit}${cursor("after", after)}`, [200])).body as Page<TxListItem>;
export const getBlockLegs = async (id: string, after: string | null, limit = PAGE) => (await call(`/api/blocks/${encodeURIComponent(id)}/legs?limit=${limit}${cursor("after", after)}`, [200])).body as Page<LegItem & { canton: LegCanton | null }>;
/** A gateway leg as the legs routes give it: what the EVM recorded, with the block and the transaction that made it. `txHash` is null when the explorer has not stored that transaction; `party` is the Canton party a withdrawal paid, null on the other kinds. */
export interface LegListItem extends LegItem { block: number; txHash: string | null; party: string | null; twin: "lock" | "release" | null }
export const getLegPage = async (before: string | null, limit = PAGE) => (await call(`/api/legs?limit=${limit}${cursor("before", before)}`, [200])).body as Page<LegListItem>;
export const getLeg = async (id: string) => (await call(`/api/legs/${encodeURIComponent(id)}`, [200])).body as LegListItem;
/** The Canton updates of a filter, newest first or oldest first. The cursor is `before` newest first and `after` oldest first; null asks for the first page. */
export const getUpdates = async (cursorKey: string | null, filter: UpdateFilter = "all", order: UpdateOrder = "desc", limit = PAGE) => (await call(`/api/canton/updates?limit=${limit}${cursor(order === "asc" ? "after" : "before", cursorKey)}${filter === "all" ? "" : `&filter=${filter}`}${order === "asc" ? "&order=asc" : ""}`, [200])).body as Page<UpdateRow>;
/** The updates of the filter as a file, with the list's columns. */
export const updatesCsvPath = (filter: UpdateFilter, order: UpdateOrder) => `/api/canton/updates?format=csv&filter=${filter}&order=${order}`;
/** The header's figures; the window is the one of the settlement time. */
export const getCantonStats = async (window: CantonWindow) => (await call(`/api/canton/stats?window=${window}`, [200])).body as CantonStats;
/** The EVM transactions one Canton update settled: its block's, in order. */
export const getUpdateTxs = async (id: string, after: string | null, limit = PAGE) => (await call(`/api/canton/updates/${encodeURIComponent(id)}/transactions?limit=${limit}${cursor("after", after)}`, [200])).body as Page<TxListItem>;
export const getUpdate = async (id: string) => (await call(`/api/canton/updates/${encodeURIComponent(id)}`, [200])).body as UpdateDetail;
/** The updates just newer and just older than one, by the list's key, newest first, the update itself among them. */
export const getUpdatesAround = async (id: string) => (await call(`/api/canton/updates/${encodeURIComponent(id)}/around`, [200])).body as { items: UpdateAroundItem[] };

/** A log of a transaction. `decoded` is null while the emitting contract has no verified interface. */
export interface TxLog { logIndex: number; /** Its place among the transaction's own logs, from 0. */ position: number; address: string; topics: string[]; data: string; decoded: { name: string; signature: string; args: { name: string; type: string; value: string }[] } | null }
/** A call that moved value, from the transaction's trace. `traceAddress` places it in the call tree ("t0-1" is the second call of the first call). */
export interface InternalCall { traceAddress: number[]; callType: string; from: string; to: string | null; value: string; gas: number | null; gasUsed: number | null; selector: string | null; inputSize: number; error: string | null }
/** `methodId` and `timestamp` are the transaction's (no method for a creation, and `creation` says it was one); `standard` is the token's, null where the explorer holds no row for it. */
export interface TokenTransfer { logIndex: number; batchIndex: number; methodId: string | null; creation: boolean; timestamp: number; token: string; standard: TokenStandard | null; from: string; to: string; amount: string | null; tokenId: string | null }
/** A page of a list read from the derived stage: `derived` is false while the explorer has not read the transaction's block, and the page is empty. */
export type DerivedPage<T> = Page<T> & { derived?: boolean };
const afterTx = (hash: string, sub: string, after: string | null, limit: number) => `/api/txs/${encodeURIComponent(hash)}/${sub}?limit=${limit}${cursor("after", after)}`;
export const getTxLogs = async (hash: string, after: string | null, limit = PAGE) => (await call(afterTx(hash, "logs", after, limit), [200])).body as Page<TxLog>;
export const getTxInternal = async (hash: string, after: string | null, limit = PAGE) => (await call(afterTx(hash, "internal", after, limit), [200])).body as DerivedPage<InternalCall>;
export const getTxTransfers = async (hash: string, after: string | null, limit = PAGE) => (await call(afterTx(hash, "token-transfers", after, limit), [200])).body as DerivedPage<TokenTransfer>;
export interface TraceFrame { traceAddress: number[]; type: "call" | "create" | "suicide"; callType: string; from: string; to: string | null; value: string; gas: number | null; gasUsed: number | null; input: string; inputSize: number; error: string | null; created: string | null }
/** `frameTx` is a frame transaction's frames and statuses (null for any other type; an older cached answer has none): the page works out from them which calls its frames undid. */
export const getTxTrace = async (hash: string) => (await call(`/api/txs/${encodeURIComponent(hash)}/trace`, [200])).body as { frames: TraceFrame[]; truncated: boolean; frameTx?: FrameTxFacts | null };
/** The receipt of a final transaction as reth gave it. */
export const getTxReceipt = async (hash: string) => (await call(`/api/txs/${encodeURIComponent(hash)}?raw=1`, [200])).body as Record<string, unknown>;

/** An address of the list: the balance is the database's copy, as of `balanceBlock`; the page of one address reads reth's own. */
export interface AddressListItem { address: string; kind: "account" | "contract" | "token"; balance: string | null; balanceBlock: number | null; txCount: number }
export type AddressSort = "balance" | "txs";
/** The first transaction that sent an address value: who, which transaction, when and how much. */
export interface AddressFunding { from: string; txHash: string; block: number; timestamp: number; value: string }
/** One address. `balance` is reth's at the final block `balanceBlock`, null when there is no final block to read it at; the counters are the explorer's, complete as far as `derived`. */
export interface AddressDetail {
  address: string; kind: "account" | "contract" | "token"; balance: string | null; balanceBlock: number | null;
  sentCount: number; receivedCount: number; internalCount: number; tokenTransferCount: number; erc20TransferCount?: number | null; nftTransferCount?: number | null; firstSeenBlock: number | null; firstSeenTimestamp: number | null; lastActiveBlock: number | null; lastActiveTimestamp: number | null;
  /** The contracts it made. */
  createdCount: number;
  /** True when `createdCount` stopped at its ceiling: the address made more. */
  createdCountCapped: boolean;
  /** Who sent it its first coin, null when the explorer cannot say (no such transaction held, the address was there before it, or a token transfer reached it first). */
  fundedBy: AddressFunding | null;
  token: { name: string | null; symbol: string | null; decimals: number | null } | null; createdBy: { txHash: string | null; block: number } | null; derived: boolean;
  /** True when the post-quantum account factory made this address: its only signer is an ML-DSA-65 key. Absent from a server older than the Quantum Safe page: read as false. */
  quantumSafe?: boolean;
  /** The address's label by one rule everywhere (quantum-safe, contract or standard); null where it is not known yet. Absent from an older server. */
  accountType?: AccountType | null;
  /** The scheme of a direct-signing quantum account, read from its code (it is then `quantumSafe`); null for any other address. Absent from a server older than direct signing. */
  directSigning?: "ML-DSA-65" | "ML-DSA-87" | null;
}
export interface AddressInternalItem extends InternalCall { txHash: string; block: number; txIndex: number }
export interface AddressTransferItem extends TokenTransfer { txHash: string; block: number; txIndex: number }
/** The indexer's own spelling of a token standard. */
export type TokenStandard = "ERC-20" | "ERC-721" | "ERC-1155";
/** What an address holds of a token: `totalSupply` and `decimals` are the token's, null where it has none. */
export interface Holding { token: string; standard: TokenStandard; name: string | null; symbol: string | null; decimals: number | null; totalSupply: string | null; tokenId: string; value: string; updatedBlock: number; logo?: string | null }
export interface CoinPoint { block: number; balance: string }
const of = (a: string, sub = "") => `/api/addresses/${encodeURIComponent(a)}${sub}`;
export const getAddressList = async (sort: AddressSort, before: string | null, limit = PAGE) => (await call(`/api/addresses?sort=${sort}&limit=${limit}${cursor("before", before)}`, [200])).body as DerivedPage<AddressListItem>;
/** What a token is called and counts in, from the token route, which reads no balance from reth. */
export interface TokenInfo { address: string; standard: TokenStandard; name: string | null; symbol: string | null; decimals: number | null }
export const getTokenInfo = async (a: string) => (await call(`/api/tokens/${encodeURIComponent(a)}`, [200])).body as TokenInfo;
/** A token of the list: counts are the explorer's, complete as far as `derived`. `metadataStatus` is read, pending or failed; name, symbol, decimals and supply are null until the contract has answered. */
export interface TokenListItem extends TokenInfo {
  totalSupply: string | null; holderCount: number; transferCount: number; firstTransferBlock: number; gatewayWrapped: boolean; metadataStatus: "read" | "pending" | "failed";
  /** Who made the token's contract, in which block and when (ISO time): all null for a contract of the genesis state, which no creation made. `verified` is whether its source is. */
  creator: string | null; creationBlock: number | null; createdAt: string | null; verified: boolean;
  /** A warning to show beside the token (it carries the symbol of one of Rome's own and is not it); null for any other token. */
  warning?: string | null;
  /** The path of the token's logo on this site; null or absent where it has none. */
  logo?: string | null;
  /** True for an ERC-3643 token when the server has `EXPLORER_RWA` on; false or absent otherwise. Its `standard` stays ERC-20. */
  erc3643?: boolean;
  /** True where the server has an ERC-3643 view of this token (`/api/rwa/{token}`: the token is in `EXPLORER_RWA_ASSETS`) and `EXPLORER_RWA` is on; false or absent otherwise, and then that view is not asked for. */
  rwaView?: boolean;
}
export type TokenSort = "holders" | "transfers" | "newest";
/** One token: `balanceMode` says whether its balances are summed from the Transfer logs ("derived") or read with balanceOf. */
/**
 * What the gateway holds on Canton of the instrument a token was registered for (`openReceipts` and `openPayouts` are what of it is owed: deposits accepted and not yet claimed, withdrawals burned and not yet paid): `custody` is in base units of `custodyDecimals`, and `supply` the token's own
 * totalSupply (null when it did not answer); both are read at block `supplyBlock` (the custody at the ledger offset `ledgerOffset` of that block's record), at `readAt`.
 */
export interface CantonCustody { instrumentAdmin: string; instrumentId: string; custody: string; custodyDecimals: number; holdings: number; openReceipts: string; openPayouts: string; supply: string | null; supplyBlock: number; ledgerOffset: number; readAt: string }
/** The Canton twin of an ERC-20 a registered vault holds: `supply` is what the twin has in issue (locks less releases), `vaultBalance` what the vaults held at the same block, `through`, both in the token's base units (null where it was not read there); `through` is the block the sums are counted to (null before the first count). */
export interface TwinSupply { supply: string; vaultBalance: string | null; locks: number; releases: number; through: number | null }
/** A pinned twin on the twins page: the token, its decimals, what the twin has in issue next to what the registered vaults held at the block `through` (null where reth did not give it), and the legs. `matched` is true only when both numbers are known and equal. */
export interface TwinLine { token: string; symbol: string | null; name: string | null; decimals: number; supply: string; vaultBalance: string | null; matched: boolean; locks: number; releases: number; through: number | null }
/** A token the gateway wrapped from Canton, as the twins page lists it: the custody on Canton (in `custodyDecimals`) against the wrapped supply, both read at `supplyBlock`; `matched` is null where the supply or the decimals are not known. */
export interface TwinCanton { token: string; symbol: string | null; name: string | null; decimals: number | null; instrumentAdmin: string; instrumentId: string; custody: string; custodyDecimals: number; holdings: number; openReceipts: string; openPayouts: string; supply: string | null; supplyBlock: number; matched: boolean | null; ledgerOffset: number; readAt: string }
/** A lock or release leg: its block, transaction (null where the explorer has not stored it), the leg id, the token and amount in base units, and the Canton update of the block (null until read). */
export interface TwinLeg { block: number; txHash: string | null; legId: string; twin: "lock" | "release"; token: string; symbol: string | null; amount: string; updateId: string | null }
/** The answer of `/api/twins`: the registry's vaults (with their code hash) and pinned twins, the Canton tokens with their custody, the newest lock and release legs, and the twin registry service's public address when the deployment names one. */
export interface TwinsOverview { through: number | null; registryService: string | null; vaults: { address: string; codeHash: string }[]; twins: TwinLine[]; canton: TwinCanton[]; legs: TwinLeg[] }
export interface TokenDetail extends TokenListItem { totalSupplyBlock: number | null; balanceMode: string; derived: boolean; canton: CantonCustody | null; twin: TwinSupply | null }
export interface TokenHolder { holder: string; tokenId: string; value: string; updatedBlock: number }
const tk = (a: string, sub = "") => `/api/tokens/${encodeURIComponent(a)}${sub}`;
/**
 * The token list's page: `total` is the list's own count (of the standard and/or the gateway filter asked, or of all), `counts` is each standard's and `gatewayCount` is the gateway-wrapped
 * tokens' (the From Canton tab), both whatever is asked.
 */
export interface TokenListPage extends DerivedPage<TokenListItem> { total: number; counts: Record<TokenStandard, number>; gatewayCount: number; erc3643Count: number }
/** The tokens in the order of `sort`, a page at a time; of one standard and/or only those the gateway wrapped when asked. */
export const getTokenList = async (sort: TokenSort, before: string | null, limit = PAGE, standard?: TokenStandard, gateway = false, erc3643 = false) => (await call(`/api/tokens?sort=${sort}&limit=${limit}${cursor("before", before)}${standard ? `&standard=${standard}` : ""}${gateway ? "&gateway=true" : ""}${erc3643 ? "&erc3643=true" : ""}`, [200])).body as TokenListPage;
/**
 * The same list from its other end, after a key (`next` of the page before) or from the first: the way to open the list's last page. Open it with `limit` = `total` % size || size
 * (the full size when that is 0), so that the last page does not repeat rows of the page before; then page on with `after` and the normal size. The page is in the order the
 * server gives it, the reverse of the list's.
 */
export const getTokenListOldest = async (sort: TokenSort, after: string | null, limit = PAGE, standard?: TokenStandard, gateway = false, erc3643 = false) => (await call(`/api/tokens?sort=${sort}&order=asc&limit=${limit}${cursor("after", after)}${standard ? `&standard=${standard}` : ""}${gateway ? "&gateway=true" : ""}${erc3643 ? "&erc3643=true" : ""}`, [200])).body as TokenListPage;
export const getToken = async (a: string) => (await call(tk(a), [200])).body as TokenDetail;
export const getTokenHolders = async (a: string, before: string | null, limit = PAGE) => (await call(`${tk(a, "/holders")}?limit=${limit}${cursor("before", before)}`, [200])).body as DerivedPage<TokenHolder>;
export const getTokenTransfers = async (a: string, before: string | null, limit = PAGE) => (await call(`${tk(a, "/transfers")}?limit=${limit}${cursor("before", before)}`, [200])).body as DerivedPage<AddressTransferItem>;
export const getAddressDetail = async (a: string) => (await call(of(a), [200])).body as AddressDetail;
/** Which of an address's transactions a list holds: all, those it sent, or those it received. */
export type TxDirection = "all" | "sent" | "received";
const directionQuery = (d: TxDirection) => (d === "all" ? "" : `&direction=${d}`);
export const getAddressTxs = async (a: string, before: string | null, limit = PAGE, direction: TxDirection = "all") => (await call(`${of(a, "/txs")}?limit=${limit}${cursor("before", before)}${directionQuery(direction)}`, [200])).body as Page<TxListItem>;
/** The newest transactions of an address as a CSV file (up to 1,000), kept to the direction. */
export const addressTxsCsvPath = (a: string, direction: TxDirection = "all") => `${of(a, "/txs")}?format=csv${directionQuery(direction)}`;
export const getAddressInternal = async (a: string, before: string | null, limit = PAGE) => (await call(`${of(a, "/internal")}?limit=${limit}${cursor("before", before)}`, [200])).body as DerivedPage<AddressInternalItem>;
/** An address's transfers also take `nft`: ERC-721 and ERC-1155 together, in one list. */
export interface TransferFilter { token?: string; standard?: TokenStandard | "nft" }
const transferFilter = (f: TransferFilter) => `${f.token ? `&token=${encodeURIComponent(f.token)}` : ""}${f.standard ? `&standard=${f.standard}` : ""}`;
export const getAddressTransfers = async (a: string, before: string | null, limit = PAGE, filter: TransferFilter = {}) => (await call(`${of(a, "/token-transfers")}?limit=${limit}${cursor("before", before)}${transferFilter({ token: filter.token, standard: filter.standard })}`, [200])).body as DerivedPage<AddressTransferItem>;
/** The newest token transfers of an address as a CSV file (up to 1,000), kept to the filter. */
export const addressTransfersCsvPath = (a: string, filter: TransferFilter = {}) => `${of(a, "/token-transfers")}?format=csv${transferFilter(filter)}`;
/** The newest transfers of one token as a CSV file (up to 1,000). */
export const tokenTransfersCsvPath = (a: string) => `${tk(a, "/transfers")}?format=csv`;
/** The transfers of every token, newest first, of one standard when asked. */
export const getAllTokenTransfers = async (before: string | null, limit = PAGE, standard?: TokenStandard) => (await call(`/api/token-transfers?limit=${limit}${cursor("before", before)}${transferFilter({ standard })}`, [200])).body as DerivedPage<AddressTransferItem>;
export const getHoldings = async (a: string, after: string | null, limit = PAGE) => (await call(`${of(a, "/tokens")}?limit=${limit}${cursor("after", after)}`, [200])).body as DerivedPage<Holding>;
/** The contracts an address made, newest first. */
export const getAddressContracts = async (a: string, before: string | null, limit = PAGE) => (await call(`${of(a, "/contracts")}?limit=${limit}${cursor("before", before)}`, [200])).body as DerivedPage<ContractListItem>;
export const getCoinHistory = async (a: string, before: string | null, limit = PAGE) => (await call(`${of(a, "/coin-history")}?limit=${limit}${cursor("before", before)}`, [200])).body as DerivedPage<CoinPoint>;

/** A contract in the list. `origin` is "genesis" for a contract the chain's genesis holds (made by no transaction, so no creator and no creation block) or "create". `matchType` is full, partial, or similar (the same code verified at another address). */
export interface ContractListItem {
  address: string; name: string | null; origin: "genesis" | "create"; creator: string | null; creationBlock: number | null;
  /** When its creation's block was made (ISO), null for a contract the explorer did not see made; `compilerVersion` is its verified source's, null while it has none. */
  createdAt: string | null; compilerVersion: string | null;
  interactionCount: number; verified: boolean; matchType: "full" | "partial" | "similar" | null;
  codeSize: number; destroyedBlock: number | null;
  /** The token standard when the contract is a token. The balance and the counts are the explorer's copy, as of `balanceBlock`; null or 0 for a contract it has not seen move. */
  standard: string | null; balance: string | null; balanceBlock: number | null; txCount: number; internalCount: number;
}
export type VerificationMethod = "etherscan" | "api";
export type VerificationTool = "forge" | "hardhat" | "remix" | "unknown";
/** The contract list's page: `total` is the list's own count (of the `verified` filter asked, or of all), `counts` is each filter's, whatever is asked. */
export interface ContractListPage extends DerivedPage<ContractListItem> { total: number; counts: { all: number; verified: number; notVerified: number } }
export type ContractSort = "interactions" | "newest" | "oldest";
export interface ContractDetail extends ContractListItem {
  creationTxHash: string | null; lastInteractionBlock: number | null; codeHash: string; code: string;
  /** How many logs it wrote, counted up to a ceiling; `eventCountCapped` says the count stopped there. */
  eventCount: number; eventCountCapped: boolean;
  proxy: { kind: string; implementation: string | null; beacon: string | null; checkedBlock: number } | null;
  verification: {
    language: string; compilerVersion: string; codeFormat: string; contractPath: string; contractName: string; optimizerEnabled: boolean | null; optimizerRuns: number | null; evmVersion: string | null;
    license: string | null; verifiedAt: string; matchNote: string | null;
    /** How it was verified and the tool its submitter named; null for a source verified before this was kept. */
    method: VerificationMethod | null; tool: VerificationTool | null;
  } | null;
  derived: boolean;
}
/** The verified source of a contract. Every field after `verified` is empty while nothing is verified. */
export interface ContractSource {
  address: string; verified: boolean; matchType: "full" | "partial" | null; language: string | null; compilerVersion: string | null; codeFormat: string | null; contractPath: string | null; contractName: string | null;
  optimizerEnabled: boolean | null; optimizerRuns: number | null; evmVersion: string | null; license: string | null; settings: unknown; files: { path: string; content: string }[]; abi: unknown;
  constructorArgs: string | null; libraries: unknown; verifiedAt: string | null; matchNote: string | null; method: VerificationMethod | null; tool: VerificationTool | null;
}
const at = (a: string, sub = "") => `/api/contracts/${encodeURIComponent(a)}${sub}`;
export const getContractList = async (sort: ContractSort, verified: boolean | null, before: string | null, limit = PAGE) =>
  (await call(`/api/contracts?sort=${sort}&limit=${limit}${verified === null ? "" : `&verified=${verified}`}${cursor("before", before)}`, [200])).body as ContractListPage;
/**
 * The same list from its other end, after a key (`next` of the page before) or from the first: the way to open the list's last page. Open it with `limit` = `total` % size || size so that the last
 * page does not repeat rows of the page before; then page on with `after` and the normal size. The page is in the order the server gives it, the reverse of the list's.
 */
export const getContractListOldest = async (sort: ContractSort, verified: boolean | null, after: string | null, limit = PAGE) =>
  (await call(`/api/contracts?sort=${sort}&order=asc&limit=${limit}${verified === null ? "" : `&verified=${verified}`}${cursor("after", after)}`, [200])).body as ContractListPage;
export const getContract = async (a: string) => (await call(at(a), [200])).body as ContractDetail;
export const getContractSource = async (a: string) => (await call(at(a, "/source"), [200])).body as ContractSource;

/** A log a contract wrote, with the transaction it is in and that transaction's method id (null when its input is empty). */
export interface ContractEvent { txHash: string; block: number; txIndex: number; logIndex: number; /** The block's time, epoch seconds; absent from a server that does not send it yet. */ timestamp?: number; address: string; topics: string[]; data: string; method: string | null; creation: boolean }
export const getContractEvents = async (a: string, topic0: string | null, before: string | null, limit = PAGE) =>
  (await call(`${at(a, "/events")}?limit=${limit}${topic0 ? `&topic0=${topic0}` : ""}${cursor("before", before)}`, [200])).body as Page<ContractEvent>;

/** What the faucet turned away in a summary window, and why. Only the reason is counted, never who asked. */
export interface StatsTurnedAway { total: number; byReason: { address: number; ip: number; hour: number; captcha: number } }
/** The faucet block of `/api/stats/summary` as the server now serves it. `turnedAway` is null for a window that starts before `turnedAwaySince` (shown as not recorded before that time); both are null where the counting never began. */
export interface StatsSummaryFaucet {
  requests: number; sent: number; final: number; failed: number; timeToFinal: StatsSpread | null;
  turnedAway: StatsTurnedAway | null; turnedAwaySince: string | null;
}

/** One side of a swap's journey that is on the EVM: the payment or the claim, with its block, its transaction (null when the explorer has not stored it) and the Canton update that carried the block. */
export interface SwapStep { block: number; txHash: string | null; legIndex: number; updateId: string; recordTime: string }
/** A swap a Canton venue made with the EVM: a venue's trade settled by a payment (`settled`), or one whose funded claim the buyer has also redeemed (`claimed`). No Canton party is part of it. */
export interface SwapItem {
  payId: string; claimId: string; status: "settled" | "claimed";
  offer: { updateId: string };
  evm: { token: string; symbol: string | null; decimals: number | null; payer: string | null; payee: string; amount: string };
  canton: { amount: string | null; instrument: { admin: string; id: string } | null; recipient: string; updateId: string | null };
  payment: SwapStep; claim: SwapStep | null;
}
export const getSwapPage = async (before: string | null, limit = PAGE) => (await call(`/api/swaps?limit=${limit}${cursor("before", before)}`, [200])).body as Page<SwapItem>;
export const getSwap = async (payId: string) => (await call(`/api/swaps/${encodeURIComponent(payId)}`, [200])).body as SwapItem;

/** The ERC-3643 view of an issuer's token (`/api/rwa/{token}`), as of the newest final block `through`. A field the contract does not answer is null. */
export interface RwaAgent { address: string; label: string | null }
export interface RwaView {
  token: string; through: number; kycProvider: { name: string; url: string | null } | null;
  name: string | null; symbol: string | null; decimals: number | null; totalSupply: string | null; owner: string | null; paused: boolean | null; version: string | null; onchainId: string | null;
  identityRegistry: { address: string | null; owner: string | null; storage: string | null; topicsRegistry: string | null; issuersRegistry: string | null; registered: number; agents: RwaAgent[]; changes: { block: number; txHash: string | null; wallet: string; identity: string; kind: "registered" | "removed" }[] } | null;
  claimTopics: string[]; trustedIssuers: { address: string; topics: string[] }[]; compliance: { address: string | null; modules: string[] };
  agents: RwaAgent[]; frozen: { wallet: string; frozen: boolean; partial: string }[];
  forcedTransfers: { block: number; txHash: string | null; by: string; from: string; to: string; amount: string }[];
  recoveries: { block: number; txHash: string | null; lost: string; wallet: string; identity: string }[];
}
/** The backing card (`/api/rwa/{token}/backing`): each of `checks` is a sum that must hold (`ok` null where it could not be read); `status` is red when one does not hold. */
export interface RwaBacking {
  token: string; through: number; status: "ok" | "red" | "unknown";
  canton: { custody: string; custodyDecimals: number; openReceipts: string; openPayouts: string; fundedClaims: string; net: string; supply: string | null; supplyBlock: number; readAt: string } | null;
  wrapped: { address: string; decimals: number; totalSupply: string; inGate: string } | null;
  chains: { name: string; ostia: boolean; decimals: number | null; supply: string | null; net: string | null; cap: { module: string | null; feed: string | null; channels: string[] | null; answer: string | null } | null; error: string | null }[];
  flights: { chain: string; out: string | null; back: string | null }[];
  ccip: { inFlight: string | null } | null;
  checks: { id: string; ok: boolean | null; text: string }[];
}
export const getRwa = async (a: string) => (await call(`/api/rwa/${encodeURIComponent(a)}`, [200])).body as RwaView;
export const getRwaBacking = async (a: string) => (await call(`/api/rwa/${encodeURIComponent(a)}/backing`, [200])).body as RwaBacking;

/** A post-quantum signature check the chain has as a precompile: its gas now is `baseGas` plus `perWordGas` for each 32-byte word of the message. It went live at `liveSince` and this price began at `priceSince` (ISO times, UTC); `later` are the prices that begin after now. */
export interface QuantumPrecompile { address: string; name: string; baseGas: number; perWordGas: number; liveSince: string; priceSince: string; later: { since: string; baseGas: number; perWordGas: number }[] }
/** An account the post-quantum factory made, with the transaction that made it (null where the explorer has not stored it); `timestamp` is the block's time in seconds. */
export interface QuantumAccount { account: string; owner: string; block: number; timestamp: number | null; txHash: string | null }
/** A frame account: the sender of a frame transaction approved by a post-quantum proof frame, with the scheme, block and transaction of its first one. */
export interface QuantumFrameAccount { account: string; scheme: "ML-DSA-65" | "ML-DSA-87" | "SLH-DSA-SHA2-128s"; block: number; txHash: string | null }
/** An operation of such an account that the EntryPoint ran, with its transaction. */
export interface QuantumOperation { userOpHash: string; sender: string; success: boolean; block: number; timestamp: number | null; txHash: string | null }
/** The answer of `/api/quantum`: the chain's post-quantum deployment, and the accounts and operations the indexer counted up to the block `through` (null before its first pass). */
export interface QuantumOverview {
  through: number | null;
  entryPoint: string; factory: string; validator: string; bundlerUrl: string; docsUrl: string; makeUrl: string;
  /** The ML-DSA and SLH-DSA precompiles in force at the chain's head; `precompilesLiveSince` is when the first of them went live (null where the chain has none). */
  precompiles: QuantumPrecompile[]; precompilesLiveSince: string | null;
  /**
   * `count` is the Quantum Safe accounts the factory made; `total` all quantum-safe accounts, those and the post-quantum frame accounts; `standard` the standard accounts (addresses that have sent at least one transaction other than a frame transaction:
   * an ordinary account an ECDSA key controls), counted by the indexer to the block `standardThrough` and null until its first pass has reached the newest block; `quantumShare` the fraction of `total` and `standard` together that is
   * quantum-safe, null where `standard` is null or both are 0.
   */
  accounts: { count: number; total: number; items: QuantumAccount[]; standard: number | null; standardThrough: number | null; quantumShare: number | null };
  /** The post-quantum frame accounts (`items` are the newest ten by their first transaction) and the frame transactions approved by a post-quantum proof frame. */
  frames: { accounts: { count: number; items: QuantumFrameAccount[] }; transactions: { count: number } };
  /** `last24h` is the operations in blocks of the last 24 hours. */
  operations: { count: number; succeeded: number; last24h: number; items: QuantumOperation[] };
  /** The transactions that carry at least one operation of a Quantum Safe account, against all of the chain's; `total` and `share` (a fraction) are null where the explorer cannot say the total. */
  transactions: { withQuantum: number; total: number | null; share: number | null };
}

/** One user operation of a `handleOps` bundle, with the signature it carries. */
export interface SignatureOperation {
  index: number; sender: string;
  /** True when the account factory made the sender; false when it did not; null when the index has not counted to this transaction's block yet. */
  quantumAccount: boolean | null;
  /** True when this very transaction made the account: its receipt holds the factory's AccountCreated event for the sender. */
  createdHere: boolean;
  /** `ML-DSA-65` for a Quantum Safe account whose signature has that scheme's size; null where the scheme is not known. */
  scheme: "ML-DSA-65" | null; quantumSafe: boolean;
  signatureBytes: number; signature: string;
  userOpHash: string | null;
  /** True when the EntryPoint wrote its event for the operation, which it does only after the account's validator accepted the signature. */
  checkedOnChain: boolean;
  /** Whether the operation's execution succeeded; null where there is no event. */
  success: boolean | null;
}
/** A proof frame of a frame transaction: the frame's place, its scheme and verifier, the public key and the signature (hex, with their sizes), the hash the signature is over, and the frame's outcome from the receipt (1 succeeded; null where there is no receipt). */
export interface SignatureProof {
  frame: number; scheme: "ML-DSA-65" | "ML-DSA-87" | "SLH-DSA-SHA2-128s"; verifier: string; publicKey: string; publicKeyBytes: number; signature: string; signatureBytes: number; signedHash: string; status: number | null;
}
/** What a transaction is signed with: its own ECDSA signature (null for a frame transaction), the operations of a bundle (null when the transaction is not a `handleOps` call on the chain's EntryPoint) and the proof frames of a frame transaction (null for any other). */
export interface TxSignature {
  /** True when an operation carries an ML-DSA-65 signature from a Quantum Safe account, or a proof frame over a frame transaction's own signature hash succeeded; null (not known yet) when none does and an account is not counted or there is no receipt yet. */
  hash: string; quantumSafe: boolean | null;
  transaction: { scheme: string; quantumSafe: false; signer: string; type: number; yParity: number | null; v: string; r: string; s: string } | null;
  bundle: { entryPoint: string; validator: string; through: number | null; operationCount: number; truncated: boolean; operations: SignatureOperation[] } | null;
  proofs: SignatureProof[] | null;
}
export const getTxSignature = async (hash: string) => (await call(`/api/txs/${encodeURIComponent(hash)}/signature`, [200])).body as TxSignature;

/** One precompile the node serves. `quantumSafe` is null for one that does no cryptography of its own. */
export interface PrecompileRow {
  address: string; name: string; what: string; gas: string; quantumSafe: boolean | null; why: string; status: "live" | "to be disabled"; statusNote: string | null; docsUrl: string;
}
export const getPrecompiles = async () => (await call("/api/precompiles", [200])).body as { items: PrecompileRow[] };
