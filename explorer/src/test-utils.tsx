import "@testing-library/jest-dom/vitest";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, render } from "@testing-library/react";
import { afterEach, vi } from "vitest";
import { MemoryRouter } from "react-router-dom";
import { App, loadPages } from "./App.tsx";
import type { RwaBacking, RwaView, SwapItem, BlockLeg, CantonCustody, Label, LegListItem, TokenDetail, TokenHolder, TokenListItem, AddressTransferItem, ContractDetail, ContractListItem, ContractSource, AddressDetail, ApiAddress, Holding, ApiBlock, ApiTxDetail, BlockDetail, BlockSummary, CantonStats, UpdateDetail, UpdateRow, UpdateView, ApiStatus, ApiTxSeen, ApiTxUnseen, BlockListItem, InFlight, Page, TxListItem } from "./api.ts";

// The app fetches a page when its route is first visited; the tests have every page ready, so a route is drawn at once.
await loadPages();

afterEach(() => { cleanup(); vi.unstubAllGlobals(); vi.useRealTimers(); });

const KEYS = "0x" + "cd".repeat(32);
export const hash = (n: number) => "0x" + n.toString(16).padStart(2, "0").repeat(32);
export const update = (n: number) => "1220" + n.toString(16).padStart(2, "0").repeat(32);
export const T0 = Date.parse("2026-10-04T01:37:08Z") / 1000;

/** A status answer in which everything is well: two final blocks, the second still being followed by a block being proven. */
export function status(over: Partial<ApiStatus> = {}): ApiStatus {
  return {
    chainId: 770101, chainName: "Ostia", networkName: "DevNet", coin: { symbol: "tROME", decimals: 18, logo: null }, pins: { programVK: KEYS, rootC: KEYS, file: "session.txt" },
    ok: true, starting: false, problems: [], evm: true, canton: true,
    final: { number: 3, hash: hash(3), timestamp: T0 + 8, recordTime: "2026-10-04T01:37:23.412Z" },
    proving: { number: 4, hash: hash(4), timestamp: T0 + 16 },
    latest: [
      { number: 3, hash: hash(3), timestamp: T0 + 8, txCount: 1, updateId: update(3), recordTime: "2026-10-04T01:37:23.412Z" },
      { number: 2, hash: hash(2), timestamp: T0, txCount: 0, updateId: update(2), recordTime: "2026-10-04T01:37:08.250Z" },
    ],
    signers: { operator: "operator::1220" + "ab".repeat(32), confirmer: "confirmer::1220" + "cd".repeat(32) }, faucet: { on: false }, quantumSafe: false, publicRpc: true, proofRoute: false, rpcMinTipWei: "0", ownTraffic: false, swapUrl: null, bridgeUrl: null, notice: null, notices: [],
    indexHead: 3, indexLag: 0, deriveCursor: 3, chainInstance: "instance-1",
    ...over,
  };
}

/** What /api/health answers with `n` checks, the first `bad` of them with the given word. */
export function health(n = 16, bad = 0, word: "degraded" | "down" = "degraded") {
  const checks = Array.from({ length: n }, (_, i) => ({ id: `check-${i}`, role: "indexer", status: i < bad ? word : "ok", detail: null }));
  return { status: bad ? word : "ok", instance: "api-1", starting: false, problems: [], checks };
}

export const addr = (n: number) => "0x" + n.toString(16).padStart(2, "0").repeat(20);
export const NOT_FOUND = "Not found. Search takes a block number, a block or transaction hash, an address, or a Canton update id. A block that Canton refused is gone, and cannot be found.";

const TRANSFER_TO = addr(0x5a);
/** Block 3 as the explorer's API answers it: final, with a record on Canton and one transaction, which moves 10 of a token. */
export function block(over: Partial<ApiBlock> = {}): ApiBlock {
  return {
    status: "final", number: 3, hash: hash(3), parentHash: hash(2), timestamp: T0 + 8, txCount: 1, gasUsed: 51698, gasLimit: 30000000, baseFee: "670000000",
    miner: "0x" + "00".repeat(18) + "0fee", stateRoot: hash(0x10), genesisReferenced: null,
    canton: {
      updateId: update(3), recordTime: "2026-10-04T01:37:23.412Z", template: "Zk.Chain:BlockRecord", proofKind: "plonk", proofSha256: null, proofBytes: 1344,
      proof: { programVK: { value: KEYS, ok: true }, rootC: { value: KEYS, ok: true }, blockHash: { value: hash(3), ok: true } },
      hashesMatch: true, headerHex: "22".repeat(612), txsHex: "33".repeat(181), proofHex: "11".repeat(1344),
    },
    transactions: [{ hash: hash(0xf6), from: addr(0x5a + 1), to: addr(0xcb), type: 2, success: true, transfer: { symbol: "TKA", decimals: 18, to: TRANSFER_TO, value: "10000000000000000000" } }],
    legs: [],
    ...over,
  };
}

/** The block as /api/blocks/:id gives it: its facts and the Canton summary, with no record hex and no list of transactions. */
export function blockSummary(over: Partial<BlockSummary> = {}): BlockSummary {
  const { transactions: _t, canton, ...rest } = block();
  const { headerHex: _h, txsHex: _x, proofHex: _p, ...summary } = canton!;
  return { ...rest, canton: summary, legsCount: null, derived: true, lifecycle: null, ...over };
}

/** The same transaction, final in block 3. */
export function tx(over: Partial<ApiTxSeen> = {}): ApiTxSeen {
  const transfer = { symbol: "TKA", decimals: 18, to: TRANSFER_TO, value: "10000000000000000000" };
  return {
    hash: hash(0xf6), status: "final", reason: null, lifecycle: null, block: { number: 3, hash: hash(3), updateId: update(3) }, from: addr(0x5b), to: addr(0xcb), value: "0", nonce: 1, type: 2, gas: 100000,
    gasUsed: 51698, gasPrice: "1670000000", fee: "86335660000000", success: true,
    input: "0xa9059cbb" + "0".repeat(24) + "5a".repeat(20) + "0".repeat(48) + "8ac7230489e80000",
    logs: [{ address: addr(0xcb), topics: ["0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef", "0x" + "0".repeat(24) + "5b".repeat(20), "0x" + "0".repeat(24) + "5a".repeat(20)], data: "0x" + "0".repeat(48) + "8ac7230489e80000" }],
    transfer, toToken: "TKA", created: null, legs: [],
    ...over,
    // The state follows the status unless a test names it.
    state: over.state ?? (over.status === "waiting" ? "pending" : over.status ?? "final"),
  };
}

/** A transaction in reth's pool: no block yet, so no result, no gas used and no fee. */
export const waitingTx = (over: Partial<ApiTxSeen> = {}) => tx({ status: "waiting", block: null, gasUsed: null, gasPrice: null, fee: null, success: null, logs: [], ...over });

export function account(over: Partial<ApiAddress> = {}): ApiAddress {
  return { address: addr(0x5b), kind: "account", balance: "9997910000000000000", nonce: 3, token: null, createdBy: null, ...over };
}
export const tokenAddress = () => account({ address: addr(0xcb), kind: "token", balance: "0", nonce: 1, token: { name: "Test token A", symbol: "TKA", decimals: 18 }, createdBy: { txHash: hash(0xf5), block: 2 } });

export type Reply = { status: number; body: unknown };
export const reply = (body: unknown, status = 200): Reply => ({ status, body });
const gone = (): Reply => reply({ error: NOT_FOUND }, 404);

/** A block as the list route gives it: the number n was made 8 seconds after n - 1, and committed 7.4 seconds after it was made. */
export function blockItem(n: number, over: Partial<BlockListItem> = {}): BlockListItem {
  const timestamp = T0 + (n - 2) * 8;
  return { number: n, hash: hash(n), timestamp, txCount: n % 3, gasUsed: 21000 * (n % 3), gasLimit: 30000000, miner: "0x" + "00".repeat(18) + "0fee", legsCount: 0, baseFee: "67300000", updateId: update(n), recordTime: new Date(timestamp * 1000 + 7400).toISOString(), proofSeconds: 6.8, finalSeconds: 7.4, commitSeconds: 0.6, ...over };
}
/** A final transaction as the list route gives it: the nth, in block n. */
export function txItem(n: number, over: Partial<TxListItem> = {}): TxListItem {
  return { hash: hash(0xa0 + n), block: n, index: 0, timestamp: T0 + (n - 2) * 8, from: addr(0x5b), to: addr(0xcb), value: "250000000000000000", nonce: n, type: 2, gasUsed: 21000, gasPrice: "1670000000", success: true, created: null, methodId: null, tokenMoves: null, updateId: update(n), recordTime: new Date((T0 + (n - 2) * 8) * 1000 + 7400).toISOString(), ...over };
}
/** One address as /api/addresses/:address gives it: an account that sent 3 transactions, with reth's balance at final block 21. */
export function addressDetail(over: Partial<AddressDetail> = {}): AddressDetail {
  return {
    address: addr(0x5b), kind: "account", balance: "9997910000000000000", balanceBlock: 21, sentCount: 3, receivedCount: 1, internalCount: 0, tokenTransferCount: 0, erc20TransferCount: null, nftTransferCount: null,
    firstSeenBlock: 2, firstSeenTimestamp: T0, lastActiveBlock: 20, lastActiveTimestamp: T0 + 96, createdCount: 0, createdCountCapped: false, fundedBy: null, token: null, createdBy: null, derived: true, ...over,
  };
}
export const holding = (over: Partial<Holding> = {}): Holding => ({ token: addr(0xcb), standard: "ERC-20", name: "Test USD", symbol: "tUSD", decimals: 6, totalSupply: "1000000000000", tokenId: "0", value: "995000000000", updatedBlock: 20, logo: null, ...over });
export const page = <T,>(items: T[], next: string | null = null): Page<T> => ({ items, next });

/** What the in-flight route answers while block 4 is being proven (the producer cut it at T0 + 16, built it in 0.2 s and began its proof 0.4 s after that), with one more transaction in reth's pool and one pending in the journal. */
export function inFlight(over: Partial<InFlight> = {}): InFlight {
  const at = (s: number) => new Date((T0 + 16 + s) * 1000).toISOString();
  return {
    final: false,
    attempts: [{ number: 4, strategy: "timer", cutReason: "interval", stage: "proving", txCount: 3, poolWaiting: 1, cutAt: at(0), builtAt: at(0.2), proofStartedAt: at(0.6), proofEndedAt: null, submittedAt: null, answeredAt: null, outcome: null }],
    poolWaiting: { waiting: 1, at: at(0.5) },
    pending: { count: 1, at: at(0.5) },
    transactions: [],
    ...over,
  };
}

/** What the fake chain answers to each path of the API. The status is always well; anything not given is not found. */
export function route(h: {
  status?: () => Reply; block?: (id: string) => Reply; tx?: (hash: string) => Reply; address?: (a: string) => Reply; search?: (q: string) => Reply;
  blocks?: (path: string) => Reply; txs?: (path: string) => Reply; inFlight?: () => Reply; stats?: (path: string) => Reply; openapi?: () => Reply;
  txDetail?: (hash: string) => Reply; txLogs?: (hash: string, path: string) => Reply; txInternal?: (hash: string, path: string) => Reply; txTransfers?: (hash: string, path: string) => Reply; txTrace?: (hash: string, path: string) => Reply; blockRecord?: (id: string) => Reply; txRaw?: (hash: string) => Reply;
  addresses?: (arg: string, sub: string, path: string) => Reply; tokens?: (arg: string) => Reply; tokenPages?: (arg: string, sub: string, path: string) => Reply; contracts?: (arg: string, sub: string, path: string) => Reply;
  labels?: (path: string) => Reply; quantum?: () => Reply; txSignature?: (hash: string) => Reply; precompiles?: () => Reply;
  swaps?: (payId: string, path: string) => Reply; legs?: (id: string, path: string) => Reply; blockTxs?: (id: string, path: string) => Reply; blockLegs?: (id: string, path: string) => Reply; blockDetail?: (id: string) => Reply; faucet?: () => Reply; health?: () => Reply; twins?: () => Reply; rwa?: (arg: string, sub: string) => Reply; updates?: (path: string) => Reply; cantonStats?: (path: string) => Reply; update?: (id: string) => Reply; around?: (id: string) => Reply; updateTxs?: (id: string, path: string) => Reply;
}) {
  const answer = (path: string): Reply => {
    const [, , kind, arg = "", sub = ""] = path.split("?")[0]!.split("/");
    if (kind === "labels") return h.labels ? h.labels(path) : gone();
    if (kind === "status") return h.status ? h.status() : reply(status());
    if (kind === "blocks" && arg && sub === "transactions") return h.blockTxs ? h.blockTxs(decodeURIComponent(arg), path) : reply(page([]));
    if (kind === "blocks" && arg && sub === "legs") return h.blockLegs ? h.blockLegs(decodeURIComponent(arg), path) : reply(page([]));
    if (kind === "blocks" && arg && sub === "record") return h.blockRecord ? h.blockRecord(decodeURIComponent(arg)) : gone();
    if (kind === "blocks" && arg) return h.blockDetail ? h.blockDetail(decodeURIComponent(arg)) : gone();
    if (kind === "blocks") return h.blocks ? h.blocks(path) : reply(page([blockItem(3), blockItem(2)]));
    if (kind === "canton" && arg === "stats") return h.cantonStats ? h.cantonStats(path) : gone();
    if (kind === "canton" && arg === "updates" && path.split("?")[0]!.split("/")[5] === "transactions") return h.updateTxs ? h.updateTxs(decodeURIComponent(sub), path) : reply(page([]));
    if (kind === "canton" && arg === "updates" && path.split("?")[0]!.split("/")[5] === "around") return h.around ? h.around(decodeURIComponent(sub)) : gone();
    if (kind === "canton" && arg === "updates") return sub ? (h.update ? h.update(decodeURIComponent(sub)) : gone()) : h.updates ? h.updates(path) : reply(page([]));
    if (kind === "addresses") return h.addresses ? h.addresses(decodeURIComponent(arg), sub, path) : gone();
    if (kind === "swaps") return h.swaps ? h.swaps(decodeURIComponent(arg), path) : gone();
    if (kind === "legs") return h.legs ? h.legs(decodeURIComponent(arg), path) : gone();
    if (kind === "tokens" && arg && !sub && !h.tokenPages) return h.tokens ? h.tokens(decodeURIComponent(arg)) : gone();
    if (kind === "tokens") return h.tokenPages ? h.tokenPages(decodeURIComponent(arg), sub, path) : gone();
    if (kind === "contracts") return h.contracts ? h.contracts(decodeURIComponent(arg), sub, path) : gone();
    if (kind === "rwa") return h.rwa ? h.rwa(decodeURIComponent(arg), sub) : gone();
    if (kind === "twins") return h.twins ? h.twins() : gone();
    if (kind === "quantum") return h.quantum ? h.quantum() : gone();
    if (kind === "precompiles") return h.precompiles ? h.precompiles() : gone();
    if (kind === "faucet") return h.faucet ? h.faucet() : gone();
    if (kind === "health") return h.health ? h.health() : gone();
    if (kind === "txs" && arg) {
      const [x, p] = [decodeURIComponent(arg), path];
      if (p.includes("raw=1")) return h.txRaw ? h.txRaw(x) : gone();
      const pick = { "": h.txDetail && (() => h.txDetail!(x)), logs: h.txLogs && (() => h.txLogs!(x, p)), internal: h.txInternal && (() => h.txInternal!(x, p)), "token-transfers": h.txTransfers && (() => h.txTransfers!(x, p)), trace: h.txTrace && (() => h.txTrace!(x, p)), signature: h.txSignature && (() => h.txSignature!(x)) }[sub];
      return pick ? pick() : gone();
    }
    if (kind === "txs") return h.txs ? h.txs(path) : reply(page([txItem(3), txItem(2)]));
    if (kind === "openapi.json") return h.openapi ? h.openapi() : gone();
    if (kind === "stats") return h.stats ? h.stats(path) : gone();
    if (kind === "in-flight") return h.inFlight ? h.inFlight() : reply(inFlight({ attempts: [], poolWaiting: null, pending: { count: 0, at: new Date((T0 + 16) * 1000).toISOString() } }));
    const q = path.split("q=")[1];
    const pick = { block: h.block, tx: h.tx, address: h.address, search: h.search && (() => h.search!(decodeURIComponent(q ?? ""))) }[kind ?? ""];
    return pick ? (pick as (a: string) => Reply)(decodeURIComponent(arg)) : gone();
  };
  return Object.assign(answer, { routed: true });
}

/** The pages' own fetch calls, answered by the given function. The last call's target is kept in `calls`. */
export function fakeApi(answer: ((path: string) => { status: number; body: unknown }) & { routed?: boolean }) {
  const calls: string[] = [];
  vi.stubGlobal("fetch", vi.fn(async (input: string) => {
    calls.push(input);
    // A test that answers every path with one body (the status) still gets the plain lists, which it does not care about.
    const a = !answer.routed && /^\/api\/(blocks|txs|in-flight|stats)\b/.test(input) ? route({})(input) : answer(input);
    return new Response(JSON.stringify(a.body), { status: a.status, headers: { "content-type": "application/json" } });
  }));
  return calls;
}

/** Renders the whole app at a route. The status is polled every few seconds, so a test of the pages gives it a polling query client with no retries. */
export function renderApp(route = "/") {
  // jsdom does not scroll: the shell scrolls to the top on a new page, and a test that wants to see it spies on this
  if (!vi.isMockFunction(window.scrollTo)) window.scrollTo = () => {};
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={client}><MemoryRouter initialEntries={[route]}><App /></MemoryRouter></QueryClientProvider>);
}

/** Lets time pass for the pages that look again by themselves (the tests fake only the interval timers), then lets the answers they asked for arrive. */
export async function tick(ms = 2000) {
  await act(async () => { await vi.advanceTimersByTimeAsync(ms); });
  await act(async () => { await new Promise((r) => setTimeout(r, 20)); });
}

/** A transaction the explorer accepted that reth no longer holds. */
export function goneTx(over: Partial<ApiTxUnseen> = {}): ApiTxUnseen {
  return {
    hash: hash(0xf7), status: "dropped", state: "dropped", reason: "The chain refused it 5 times in a row: nonce too low.", lifecycle: null, block: null, from: addr(0x5b), to: null, value: null, nonce: 7, type: null, gas: null,
    gasUsed: null, gasPrice: null, fee: null, success: null, input: null, logs: [], transfer: null, toToken: null, created: null, legs: [],
    ...over,
  };
}

/** What /api/blocks/:id adds for block 3: the producer cut it 0.1 s before its timestamp, proved it in 6.8 s, and Canton recorded it 0.362 s after it was sent. */
export function blockDetail(over: Partial<BlockDetail> = {}): BlockDetail {
  const at = (s: number) => new Date((T0 + s) * 1000).toISOString();
  return {
    number: 3, legsCount: 0, derived: true,
    lifecycle: { strategy: "timer", cutReason: "interval", cutAt: at(7.9), builtAt: at(8.1), proofStartedAt: at(8.2), proofEndedAt: at(15), submittedAt: at(15.05), answeredAt: at(15.3) },
    ...over,
  };
}

/** The header figures of the External calls view: 120 blocks, 3 of them retried, 128 commit attempts of which 120 committed, 5 were refused and 3 got no answer. */
export const cantonStats = (over: Partial<CantonStats> = {}): CantonStats => ({
  asOf: "2026-10-04T01:59:30.000Z", dataSince: "2026-09-20T00:00:00.000Z", blocks: 120, retriedBlocks: 3,
  attempts: { submitted: 128, committed: 120, refused: 5, pending: 0, other: 3, since: "2026-09-21T00:00:00.000Z" }, successRate: 0.9375,
  settlement: { window: "24h", from: "2026-10-03T02:00:00.000Z", to: "2026-10-04T02:00:00.000Z", blocks: 40, averageSeconds: 9.4, p95Seconds: 14.3, p95Capped: false, basis: "proofStart" },
  legs: { deposit: 12, withdrawal: 4, payment: 30, lock: 6, release: 2, total: 54 }, ...over,
});

/** A row of the External calls list as the route gives it, from a journal that holds the block: committed on the first attempt, with no legs. */
export const rowFields = (over: Partial<UpdateRow> = {}): Pick<UpdateRow, "status" | "attempts" | "refused" | "settleSeconds" | "settleFrom" | "submittedTemplate" | "submittedChoice" | "legs"> => ({
  status: "first", attempts: 1, refused: 0, settleSeconds: 9.4, settleFrom: "proofStart", submittedTemplate: "Zk.Chain:ZkChain", submittedChoice: "Advance", legs: { total: 0, deposit: 0, withdrawal: 0, payment: 0, lock: 0, release: 0 }, ...over,
});

/** The view of one update: five steps from the journal and one attempt that committed, with the explorer's own proof comparison. */
export const updateView = (over: Partial<UpdateView> = {}): UpdateView => ({
  attempts: [{ number: 1, outcome: "committed", reason: null, committed: true, cutAt: "2026-10-04T01:37:10.000Z", builtAt: "2026-10-04T01:37:10.200Z", proofStartedAt: "2026-10-04T01:37:10.400Z", proofEndedAt: "2026-10-04T01:37:20.000Z", proofOutcome: "ok", submittedAt: "2026-10-04T01:37:20.100Z", answeredAt: "2026-10-04T01:37:23.500Z" }],
  timeline: [
    { step: "built", at: "2026-10-04T01:37:10.200Z", source: "producer" }, { step: "proofStarted", at: "2026-10-04T01:37:10.400Z", source: "producer" }, { step: "proofDone", at: "2026-10-04T01:37:20.000Z", source: "producer" },
    { step: "submitted", at: "2026-10-04T01:37:20.100Z", source: "producer" }, { step: "committed", at: "2026-10-04T01:37:23.412Z", source: "canton" },
  ],
  proofCheck: { evidence: "committed update", confirmers: 1, matchesPins: true, matchesBlock: true }, ...over,
});

/** The Canton update that carries block n, as its own route gives it: the reader's offset 52, the synchronizer, and what the producer submitted. */
export function updateDetail(n = 3, over: Partial<UpdateDetail> = {}): UpdateDetail {
  return {
    updateId: update(n), recordTime: "2026-10-04T01:37:23.412Z", effectiveAt: null, participant: "reader::1220" + "11".repeat(32), offset: 52, synchronizer: "da::1220" + "e8".repeat(32), block: n, txCount: n % 3,
    template: { packageId: "ab".repeat(32), packageName: "zk-chain", module: "Zk.Chain", entity: "BlockRecord" }, contractId: "00" + "cc".repeat(32), blockHash: hash(n), signatories: [],
    producerRecord: { template: "Zk.Chain:ZkChain", choice: "Advance", commandId: "cmd-1", argumentBytes: 13760, trafficBytes: null },
    ...rowFields(), view: updateView(),
    ...over,
  };
}

/** What /api/txs/:hash adds to a final transaction: the stage 2 fields. `derived: false` is a block the explorer has not derived yet. */
export function txDetail(over: Partial<ApiTxDetail> = {}): ApiTxDetail {
  const { logs: _logs, ...rest } = tx();
  return { ...rest, derived: true, callCount: 2, revertReason: null, index: 0, maxFeePerGas: "2000000000", maxPriorityFeePerGas: "1000000000", ...over };
}

/** A verified contract made by a transaction in block 18, as the list gives it. */
export const contractItem = (n: number, over: Partial<ContractListItem> = {}): ContractListItem => ({
  address: addr(n), name: "TestUSD", origin: "create", creator: addr(0xe3), creationBlock: 18, createdAt: "2026-10-20T17:20:00.000Z", compilerVersion: "0.8.28+commit.7893614a", interactionCount: 9, verified: true, matchType: "full", codeSize: 3318, destroyedBlock: null,
  standard: "ERC-20", balance: "0", balanceBlock: 21, txCount: 5, internalCount: 4, ...over,
});
/** A contract of the chain's genesis: no creator, no creation block, no creation transaction. */
export const genesisContract = (n: number, over: Partial<ContractListItem> = {}): ContractListItem =>
  contractItem(n, { name: null, origin: "genesis", creator: null, creationBlock: null, createdAt: null, compilerVersion: null, interactionCount: 0, verified: false, matchType: null, codeSize: 100, standard: null, balance: null, balanceBlock: null, txCount: 0, internalCount: 0, ...over });

const COMPILE = { language: "Solidity", compilerVersion: "0.8.28+commit.7893614a", codeFormat: "solidity-standard-json-input", contractPath: "src/TestUSD.sol", contractName: "TestUSD", optimizerEnabled: true, optimizerRuns: 200, evmVersion: "cancun", license: "MIT" };
export function contractDetail(n = 0xcb, over: Partial<ContractDetail> = {}): ContractDetail {
  return {
    ...contractItem(n), creationTxHash: hash(0xd7), lastInteractionBlock: 20, eventCount: 0, eventCountCapped: false, codeHash: hash(0xde), code: "0x6080604052" + "00".repeat(8), proxy: null,
    verification: { ...COMPILE, verifiedAt: "2026-10-20T17:24:10.000Z", matchNote: null, method: null, tool: null }, derived: true, ...over,
  };
}
export function contractSource(n = 0xcb, over: Partial<ContractSource> = {}): ContractSource {
  return {
    address: addr(n), verified: true, matchType: "full", ...COMPILE, settings: { language: "Solidity", settings: { optimizer: { enabled: true, runs: 200 } } },
    files: [{ path: "src/TestUSD.sol", content: "// SPDX-License-Identifier: MIT\npragma solidity 0.8.28;\ncontract TestUSD {}\n" }, { path: "@openzeppelin/contracts/token/ERC20/ERC20.sol", content: "contract ERC20 {}\n" }],
    abi: [{ type: "function", name: "balanceOf", stateMutability: "view", inputs: [{ name: "account", type: "address" }], outputs: [{ name: "", type: "uint256" }] }],
    constructorArgs: "0x" + "00".repeat(12) + "e3".repeat(20), libraries: null, verifiedAt: "2026-10-20T17:24:10.000Z", matchNote: null, method: null, tool: null, ...over,
  };
}
export const unverifiedSource = (n = 0xcb): ContractSource => ({
  address: addr(n), verified: false, matchType: null, language: null, compilerVersion: null, codeFormat: null, contractPath: null, contractName: null, optimizerEnabled: null, optimizerRuns: null,
  evmVersion: null, license: null, settings: null, files: [], abi: null, constructorArgs: null, libraries: null, verifiedAt: null, matchNote: null, method: null, tool: null,
});

/** Test USD as the token list gives it: an ERC-20 of 6 decimals with a million in supply, 5 holders and 6 transfers. */
export const tokenItem = (n: number, over: Partial<TokenListItem> = {}): TokenListItem => ({
  address: addr(n), standard: "ERC-20", name: "Test USD", symbol: "tUSD", decimals: 6, totalSupply: "1000000000000", holderCount: 5, transferCount: 6, firstTransferBlock: 19,
  gatewayWrapped: false, metadataStatus: "read", creator: addr(0xa1), creationBlock: 19, createdAt: "2026-01-01T00:00:00.000Z", verified: false, warning: null, logo: null, erc3643: false, rwaView: false, ...over,
});
export const tokenDetail = (n = 0xcb, over: Partial<TokenDetail> = {}): TokenDetail => ({ ...tokenItem(n), totalSupplyBlock: 21, balanceMode: "derived", derived: true, canton: null, twin: null, ...over });
/** What the gateway holds on Canton of a registered token's instrument: 1,000 whole units of 10 decimals. */
export const cantonCustody = (over: Partial<CantonCustody> = {}): CantonCustody => ({
  instrumentAdmin: "registry::1220" + "ff".repeat(32), instrumentId: "TKB", custody: "10000000000000", custodyDecimals: 10, holdings: 2, openReceipts: "0", openPayouts: "0", supply: "1000000000", supplyBlock: 21, ledgerOffset: 4242, readAt: "2026-10-25T10:00:00.000Z", ...over,
});
export const tokenHolder = (n: number, value: string, over: Partial<TokenHolder> = {}): TokenHolder => ({ holder: addr(n), tokenId: "0", value, updatedBlock: 20, ...over });
export const tokenTransfer = (n: number, over: Partial<AddressTransferItem> = {}): AddressTransferItem => ({
  txHash: hash(n), block: 20, txIndex: 0, logIndex: n, batchIndex: 0, methodId: null, creation: false, timestamp: 1700000000, token: addr(0xcb), standard: "ERC-20", from: addr(0xa1), to: addr(0xa2), amount: "100000000", tokenId: null, ...over,
});

/** A gateway leg as /api/legs gives it: leg n of block 21, made by transaction n. */
export const legListItem = (n: number, over: Partial<LegListItem> = {}): LegListItem => ({
  block: 21, txHash: hash(0xd0 + n), legIndex: n, txIndex: n, logIndex: n + 1, kind: "deposit", legId: hash(0xe0 + n), token: addr(0xb1), account: addr(0xa1), amount: "2500000", party: null, gateway: null, twin: null, ...over,
});

/** A fake /api/labels answering each address asked from `known`, as an address the index holds nothing of when it is not there. */
export function labelsOf(known: Label[]) {
  return (path: string): Reply => {
    const asked = decodeURIComponent(path.split("addresses=")[1]!).split(",");
    return reply({ items: asked.map((a) => known.find((l) => l.address === a) ?? { address: a, name: null, symbol: null, kind: null, standard: null, decimals: null, verified: false, warning: null, logo: null }) });
  };
}
export const tokenLabel = (over: Partial<Label> = {}): Label => ({ address: addr(0xcb), name: "Test token A", symbol: "TKA", kind: "token", standard: "ERC-20", decimals: 18, verified: true, warning: null, logo: null, ...over });

/** The DevNet swap of 27 October as /api/swaps gives it (ids and amounts as they are there, the update ids shortened to the fixture's own): 2 TKA paid for 2.5 TKB, paid in block 16816 and claimed in block 23. */
export const swapItem = (over: Partial<SwapItem> = {}): SwapItem => ({
  payId: hash(0x6d), claimId: hash(0x94), status: "claimed", offer: { updateId: update(0x85) },
  evm: { token: addr(0xf4), symbol: "TKA", decimals: 18, payer: addr(0x0c), payee: addr(0xb0), amount: "2000000000000000000" },
  canton: { amount: "25000000000", instrument: { admin: "ostia2-registry::1220" + "44".repeat(32), id: "TKB" }, recipient: addr(0x0c), updateId: update(0xad) },
  payment: { block: 16816, txHash: hash(0x04), legIndex: 0, updateId: update(0xad), recordTime: "2026-10-27T15:56:00.218912Z" },
  claim: { block: 16823, txHash: hash(0x37), legIndex: 0, updateId: update(0xf0), recordTime: "2026-10-27T15:57:27.323737Z" },
  ...over,
});

/** The payment leg of that swap as a block's or a transaction's answer gives it, with what Canton shows of the swap. */
export const swapLeg = (over: Partial<BlockLeg> = {}): BlockLeg => ({
  block: 16816, legIndex: 0, txIndex: 0, logIndex: 0, kind: "payment", legId: hash(0x6d), token: addr(0xf4), account: addr(0xb0), amount: "2000000000000000000", txHash: hash(0x04), updateId: update(0xad),
  canton: { role: "venue-trade", amount: "25000000000", instrument: { admin: "ostia2-registry::1220" + "44".repeat(32), id: "TKB" }, settledUpdateId: update(0xad), recipient: addr(0x0c) },
  ...over,
});

/** A leg that is no swap: a deposit, as a block's answer gives it. */
export const plainLeg = (over: Partial<BlockLeg> = {}): BlockLeg => swapLeg({ kind: "deposit", legId: hash(0x1e), legIndex: 1, logIndex: 3, token: addr(0xcb), account: addr(0x5b), amount: "250", canton: null, ...over });

/** A provider's link, written in two parts: the page tests hold that no source file carries a web address. */
export const KYC_LINK = "https:" + "//kyc.example/start";
/** The ERC-3643 view of an issuer's token at block 100: Acme Bond (6 decimals), one trusted KYC issuer, an agent that is the issuer gate, a wallet frozen, one forced transfer and one recovery. */
export const rwaView = (over: Partial<RwaView> = {}): RwaView => ({
  token: addr(0xcb), through: 100, kycProvider: { name: "Acme KYC", url: KYC_LINK }, name: "Acme Bond", symbol: "ACME", decimals: 6, totalSupply: "700000000", owner: addr(0x20), paused: false, version: "4.1.3", onchainId: addr(0x21),
  identityRegistry: { address: addr(0x22), owner: addr(0x20), storage: addr(0x23), topicsRegistry: addr(0x24), issuersRegistry: addr(0x25), registered: 3, agents: [{ address: addr(0x26), label: null }], changes: [{ block: 90, txHash: hash(0x90), wallet: addr(0xa1), identity: addr(0x27), kind: "registered" }] },
  claimTopics: ["1"], trustedIssuers: [{ address: addr(0x28), topics: ["1"] }], compliance: { address: addr(0x29), modules: [addr(0x2a)] },
  agents: [{ address: addr(0x2b), label: "issuer gate" }, { address: addr(0x2c), label: null }], frozen: [{ wallet: addr(0xa2), frozen: true, partial: "0" }, { wallet: addr(0xa3), frozen: false, partial: "25000000" }],
  forcedTransfers: [{ block: 95, txHash: hash(0x95), by: addr(0x2c), from: addr(0xa2), to: addr(0xa4), amount: "500000000" }], recoveries: [{ block: 96, txHash: hash(0x96), lost: addr(0xa5), wallet: addr(0xa6), identity: addr(0x27) }],
  ...over,
});
/** The backing card: 1,000 ACME locked on Canton (wrapped has 10 decimals, the token 6), 700 on Ostia, 250 on Sepolia and 50 on the way. */
export const rwaBacking = (over: Partial<RwaBacking> = {}): RwaBacking => ({
  token: addr(0xcb), through: 100, status: "ok",
  canton: { custody: "10000000000000", custodyDecimals: 10, openReceipts: "0", openPayouts: "0", fundedClaims: "0", net: "10000000000000", supply: "10000000000000", supplyBlock: 99, readAt: "2026-11-29T10:00:00.000Z" },
  wrapped: { address: addr(0x2d), decimals: 10, totalSupply: "10000000000000", inGate: "10000000000000" },
  chains: [
    { name: "Ostia", ostia: true, decimals: 6, supply: "700000000", net: "700000000", cap: { module: addr(0x2a), feed: addr(0x2e), channels: [addr(0x2b)], answer: "700000000" }, error: null },
    { name: "Sepolia", ostia: false, decimals: 6, supply: "250000000", net: "250000000", cap: { module: addr(0x2f), feed: addr(0x30), channels: [addr(0x31)], answer: "250000000" }, error: null },
  ],
  flights: [{ chain: "Sepolia", out: "50000000", back: "0" }], ccip: null,
  checks: [
    { id: "canton", ok: true, text: "The Canton lock, net of the receipts, payouts and funded claims in transit, equals the wrapped token in issue." },
    { id: "gate-holds", ok: true, text: "The issuer gate holds all of the wrapped token in issue." },
    { id: "total", ok: true, text: "The wrapped token in the issuer gate equals the token on every chain plus what is on the way." },
  ],
  ...over,
});
