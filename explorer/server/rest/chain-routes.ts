/**
 * The REST routes of the chain (design 6.1): blocks, transactions and Canton updates. Every answer is built field by field from the allowlists in fields.ts,
 * every list is a keyset page, and every 200 carries the cache rule of what it holds. Stage 2 fields are "not derived yet" (`derived: false`, nulls or an empty
 * page) while the derive cursor is below the block.
 */
import type { Answer } from "../api.ts";
import { cached } from "./cache.ts";
import type { ChainRest, TxListItem, UpdateFilter, UpdateRow } from "./chain-rest.ts";
import { STATS_WINDOWS, traceKey } from "./chain-rest.ts";
import { FIELDS, REST_FIELDS as F, pick, pickTx } from "./fields.ts";
import { BadRequest, aroundOf, cursorOf, isTrace, keyOf, limitOf, pageOf } from "./paging.ts";
import { router } from "./router.ts";
import { traceOf, type CallFrame } from "./trace.ts";
import { decodeFrameTx, frameReceiptFacts } from "../frame-tx.ts";
import { frameFacts } from "../indexer/calls.ts";
import { isHexBytes } from "../hex.ts";
import { RethError, RethTooBig, type Reth } from "../reth.ts";
import type { FrameTxFacts } from "../../src/pages/txFrames.ts";

const HASH = /^0x[0-9a-f]{64}$/, UPDATE = /^1220[0-9a-f]{64}$/;
const ok = (body: unknown): Answer => ({ status: 200, body });
const fail = (status: number, error: string): Answer => ({ status, body: { error } });
export const NOT_FOUND_HERE = "Nothing is held for that. Only blocks that are final on Canton are listed here.";

export interface ChainRouteDeps {
  rest: ChainRest;
  reth: Pick<Reth, "rpc">;
  /** The pages' own block and transaction answers (the routes that exist already), which these routes add to. */
  block: (id: string) => Promise<Answer>;
  transaction: (hash: string) => Promise<Answer>;
}

/** The routes of the chain: a router for a request's path, with the list of the paths it serves. */
export function chainRoutes({ rest, reth, block, transaction }: ChainRouteDeps) {
  const page = <T extends object, K extends keyof T>(rows: T[], limit: number, key: (r: T) => string, fields: readonly K[], derived?: boolean) => {
    const p = pageOf(rows, limit, key);
    const items = p.items.map((r) => pick(r, fields));
    return derived === undefined ? pick({ items, next: p.next }, F.page) : pick({ derived, items, next: p.next }, F.derivedPage);
  };
  /** A page of transactions: each in the fields of its allowlist, token moves included. */
  const txPage = (rows: TxListItem[], limit: number, key: (r: TxListItem) => string) => {
    const p = pageOf(rows, limit, key);
    return pick({ items: p.items.map(pickTx), next: p.next }, F.page);
  };
  const blockKey = (id: string): number | string => {
    if (HASH.test(id)) return id;
    if (/^\d+$/.test(id) && Number.isSafeInteger(Number(id))) return Number(id);
    throw new BadRequest("A block is named by its number or its 0x hash.");
  };
  async function finalBlock(id: string): Promise<number | undefined> {
    return rest.numberOf(blockKey(id));
  }
  async function finalTx(hash: string) {
    if (!HASH.test(hash)) throw new BadRequest("A transaction is named by its 0x hash.");
    const at = await rest.placeOf(hash);
    return at && { at, derived: at.block <= (await rest.deriveCursor()) };
  }
  /** `after` of an ascending list inside one block or transaction. */
  const afterOf = (q: URLSearchParams, shape: Parameters<typeof cursorOf>[1]) => cursorOf(q.get("after"), shape);

  const FILTERS = ["all", "transactions", "empty"] as const;
  /** The most blocks one CSV holds. */
  const CSV_MAX = 1000;
  const csvCell = (v: string | number | null) => (v === null ? "" : String(v));

  async function blocks(q: URLSearchParams): Promise<Answer> {
    const f = q.get("filter") ?? "all", format = q.get("format");
    if (!(FILTERS as readonly string[]).includes(f)) throw new BadRequest(`filter is one of ${FILTERS.join(", ")}.`);
    if (format !== null && format !== "csv") throw new BadRequest("format is csv, or left out for JSON.");
    const filter = f as (typeof FILTERS)[number];
    if (format === "csv") return blocksCsv(q, filter);
    const limit = limitOf(q.get("limit")), before = cursorOf(q.get("before"), ["int"]);
    const rows = await rest.blocks((before?.[0] as number | undefined) ?? null, limit, filter);
    return cached(ok(page(rows, limit, (b) => keyOf(b.number), F.blockItem)), "list");
  }

  /** The newest blocks as a file, with the columns of the list: a bounded export, not a way to walk the chain. */
  async function blocksCsv(q: URLSearchParams, filter: (typeof FILTERS)[number]): Promise<Answer> {
    const raw = q.get("limit"), limit = raw === null ? CSV_MAX : Math.min(CSV_MAX, Math.max(limitOf(raw), Number(raw)));
    const rows = (await rest.blocks(null, limit, filter)).slice(0, limit);
    const lines = ["block,time,transactions,gas_used,gas_limit,proof_seconds,seconds_to_final,canton_update_id,stage"];
    for (const b of rows) {
      lines.push([b.number, new Date(b.timestamp * 1000).toISOString(), b.txCount, b.gasUsed, b.gasLimit, b.proofSeconds === null ? null : b.proofSeconds.toFixed(3), b.finalSeconds === null ? null : b.finalSeconds.toFixed(3), b.updateId, "final"].map(csvCell).join(","));
    }
    const answer = ok(lines.join("\r\n") + "\r\n");
    return cached({ ...answer, headers: { "content-type": "text/csv; charset=utf-8", "content-disposition": 'attachment; filename="blocks.csv"' } }, "list");
  }

  async function oneBlock(id: string): Promise<Answer> {
    const a = await block(id);
    if (a.status !== 200) return a;
    const body = a.body as { status: string; number: number; canton: Record<string, unknown> | null };
    const final = body.status === "final";
    const [extras, cursor] = final ? await Promise.all([rest.blockExtras(body.number), rest.deriveCursor()]) : ([undefined, 0] as const);
    const derived = final && body.number <= cursor;
    // The record's hex is kept apart (/record): a block's page is small.
    const canton = body.canton && pick(body.canton, F.cantonSummary);
    return cached(ok(pick({ ...body, canton, legsCount: extras?.legsCount ?? null, derived, lifecycle: extras?.lifecycle ? pick(extras.lifecycle, F.blockLifecycle) : null, checkpoint: extras?.checkpoint ? pick(extras.checkpoint, F.checkpointRef) : null } as Record<string, unknown>, F.blockDetail)), "composite");
  }

  async function blockTxs(id: string, q: URLSearchParams): Promise<Answer> {
    const limit = limitOf(q.get("limit")), after = afterOf(q, ["int4"]), n = await finalBlock(id);
    if (n === undefined) return fail(404, NOT_FOUND_HERE);
    return cached(ok(txPage(await rest.blockTxs(n, (after?.[0] as number | undefined) ?? null, limit), limit, (t) => keyOf(t.index))), "composite");
  }

  async function blockLegs(id: string, q: URLSearchParams): Promise<Answer> {
    const limit = limitOf(q.get("limit")), after = afterOf(q, ["int4"]), n = await finalBlock(id);
    if (n === undefined) return fail(404, NOT_FOUND_HERE);
    // The Canton side of a swap is picked by its own allowlists, as in a block's answer.
    const legs = (await rest.blockLegs(n, (after?.[0] as number | undefined) ?? null, limit)).map((l) => ({
      ...l, canton: l.canton && { ...pick(l.canton, FIELDS.legCanton), instrument: l.canton.instrument && pick(l.canton.instrument, FIELDS.legInstrument) },
    }));
    return cached(ok(page(legs, limit, (l) => keyOf(l.legIndex), F.leg)), "composite");
  }

  /** The record is a chain fact that never changes: header, transactions and proof, as hex. */
  async function record(id: string): Promise<Answer> {
    const n = await finalBlock(id), r = n === undefined ? undefined : await rest.record(n);
    if (!r) return fail(404, NOT_FOUND_HERE);
    return cached(ok(pick({ number: r.number, hash: r.hash, contractId: r.contractId, header: r.headerHex, txs: r.txsHex, proof: r.proofHex, proofSha256: r.proofSha256 }, F.record)), "immutable");
  }

  /** A checkpoint never changes once Canton holds it: its window, keys, folded proof and the hashes of the window's blocks, which Verify checks the proof against. */
  async function oneCheckpoint(first: string): Promise<Answer> {
    if (!/^\d{1,15}$/.test(first)) throw new BadRequest("A checkpoint is named by its first block's number.");
    const c = await rest.checkpoint(Number(first));
    if (!c) return fail(404, "No checkpoint starts at that block, or the blocks of its window are not all indexed yet.");
    return cached(ok(pick({ ...c, proof: c.proofHex }, F.checkpoint)), "immutable");
  }

  const TX_FILTERS = ["all", "failed", "calls"] as const;

  async function txs(q: URLSearchParams): Promise<Answer> {
    const f = q.get("filter") ?? "all", format = q.get("format");
    if (!(TX_FILTERS as readonly string[]).includes(f)) throw new BadRequest(`filter is one of ${TX_FILTERS.join(", ")}.`);
    if (format !== null && format !== "csv") throw new BadRequest("format is csv, or left out for JSON.");
    const filter = f as (typeof TX_FILTERS)[number];
    const order = q.get("order") ?? "desc";
    if (order !== "desc" && order !== "asc") throw new BadRequest("order is desc (newest first) or asc (oldest first).");
    if (format === "csv") {
      if (order === "asc") throw new BadRequest("the file is the newest transactions: order=asc pages the list, not the file.");
      return txsCsv(q, filter);
    }
    // A key belongs to the way it was given: `before` pages newest first, `after` pages oldest first, and a key of the other way is a mistake, not a page.
    if (order === "asc" && q.has("before")) throw new BadRequest("before pages the newest first; with order=asc the key is after.");
    if (order === "desc" && q.has("after")) throw new BadRequest("after pages the oldest first, with order=asc; the key of the newest first is before.");
    const limit = limitOf(q.get("limit")), before = cursorOf(q.get(order === "asc" ? "after" : "before"), ["int", "int4"]);
    const [rows, count] = await Promise.all([rest.txs(before, limit, filter, true, order), filter === "all" ? rest.txTotal() : null]);
    const p = pageOf(rows, limit, (t) => keyOf(t.block, t.index));
    return cached(ok(pick({ items: p.items.map(pickTx), next: p.next, total: count?.total ?? null, totalAsOfBlock: count?.asOfBlock ?? null, totalAsOf: count ? new Date(count.asOf).toISOString() : null }, F.txPage)), "list");
  }

  /** The newest transactions as a file, with the columns of the list: a bounded export, not a way to walk the chain. */
  async function txsCsv(q: URLSearchParams, filter: (typeof TX_FILTERS)[number]): Promise<Answer> {
    const raw = q.get("limit"), limit = raw === null ? CSV_MAX : Math.min(CSV_MAX, Math.max(limitOf(raw), Number(raw)));
    const rows = (await rest.txs(null, limit, filter, false)).slice(0, limit);
    const lines = ["hash,block,index,time,from,to,created_contract,method_id,value_wei,gas_used,gas_price_wei,success"];
    for (const t of rows) {
      lines.push([t.hash, t.block, t.index, new Date(t.timestamp * 1000).toISOString(), t.from, t.to, t.created, t.methodId, t.value, t.gasUsed, t.gasPrice, t.success ? "true" : "false"].map(csvCell).join(","));
    }
    const answer = ok(lines.join("\r\n") + "\r\n");
    return cached({ ...answer, headers: { "content-type": "text/csv; charset=utf-8", "content-disposition": 'attachment; filename="transactions.csv"' } }, "list");
  }

  async function oneTx(hash: string, q: URLSearchParams): Promise<Answer> {
    if (q.get("raw") === "1") return rawReceipt(hash);
    // The answer and the transaction's place are read side by side: the place is one read of an index, all that a 404 or a transaction still waiting adds. The rest is read
    // only for a final transaction (the cursor and the fee caps, then the trace), so a route holds at most four connections at once (the answer's three and the place), then two, then one.
    const [a, placed] = await Promise.all([transaction(hash), HASH.test(hash) ? rest.placeOf(hash) : undefined]);
    if (a.status !== 200) return a;
    const body = a.body as { status: string };
    // A transaction the indexer wrote between the two reads is final in the answer and not yet in its place: read the place again.
    const at = body.status === "final" ? placed ?? (await rest.placeOf(hash)) : undefined;
    // The derive cursor only grows, so one read of it beside the fee caps is at worst a moment older, and says "not derived yet" a moment longer.
    const [cursor, caps] = await Promise.all([at ? rest.deriveCursor() : 0, at ? rest.feeCapsOf(at) : { maxFeePerGas: null, maxPriorityFeePerGas: null }]);
    const derived = !!at && at.block <= cursor;
    // Stage 2 keeps a row only for a transaction that made calls or reverted: past the derive cursor, no row means no calls and no revert reason.
    const trace = derived && at ? await rest.traceOf(at) : undefined;
    return cached(ok(pick({ ...body, derived, callCount: derived ? trace?.callCount ?? 0 : null, revertReason: trace?.revertReason ?? null, index: at?.index ?? null, ...caps } as Record<string, unknown>, F.txDetail)), "composite");
  }

  /** The receipt of a final transaction as reth gave it: a chain fact that never changes. */
  async function rawReceipt(hash: string): Promise<Answer> {
    if (!(await finalTx(hash))) return fail(404, NOT_FOUND_HERE);
    const receipt = await reth.rpc("eth_getTransactionReceipt", [hash]);
    if (receipt === null || typeof receipt !== "object") return fail(404, "reth holds no receipt of that transaction.");
    return cached(ok(receipt), "immutable");
  }

  async function logs(hash: string, q: URLSearchParams): Promise<Answer> {
    const limit = limitOf(q.get("limit")), after = afterOf(q, ["int4"]), raw = q.get("raw") === "1", here = await finalTx(hash);
    if (!here) return fail(404, NOT_FOUND_HERE);
    const rows = await rest.txLogs(here.at, (after?.[0] as number | undefined) ?? null, limit);
    // Logs are decoded once a contract is verified; until then `decoded` is null. The raw form has no such field, and a final transaction's raw logs never change.
    const withDecoded = rows.map((l) => ({ ...l, decoded: null }));
    return cached(ok(page(withDecoded, limit, (l) => keyOf(l.logIndex), raw ? F.rawLog : F.log)), raw ? "immutable" : "composite");
  }

  async function internal(hash: string, q: URLSearchParams): Promise<Answer> {
    const limit = limitOf(q.get("limit")), raw = q.get("raw") === "1", after = q.get("after");
    if (after !== null && !isTrace(after)) throw new BadRequest('after is "t" and a trace address, such as t0-1.');
    const here = await finalTx(hash);
    if (!here) return fail(404, NOT_FOUND_HERE);
    if (!here.derived) return cached(ok(pick({ derived: false, items: [], next: null }, F.derivedPage)), "composite");
    const rows = await rest.txInternal(here.at, after, limit);
    return cached(ok(page(rows, limit, (c) => traceKey(c.traceAddress), F.internal, true)), raw ? "immutable" : "composite");
  }

  async function transfers(hash: string, q: URLSearchParams): Promise<Answer> {
    const limit = limitOf(q.get("limit")), raw = q.get("raw") === "1", after = afterOf(q, ["int4", "int4"]), here = await finalTx(hash);
    if (!here) return fail(404, NOT_FOUND_HERE);
    if (!here.derived) return cached(ok(pick({ derived: false, items: [], next: null }, F.derivedPage)), "composite");
    const rows = await rest.txTransfers(here.at, after, limit);
    return cached(ok(page(rows, limit, (t) => keyOf(t.logIndex, t.batchIndex), F.transfer, true)), raw ? "immutable" : "composite");
  }

  /** The full call tree, asked of reth for a transaction of a final block. */
  /** Frame inputs are served up to this many bytes (the selector and the first arguments); `inputSize` is the whole size, and `?raw=1` serves them whole. */
  const INPUT_MAX_BYTES = 1024;
  const cut = (input: string): string => (input.length > 2 + 2 * INPUT_MAX_BYTES ? input.slice(0, 2 + 2 * INPUT_MAX_BYTES) : input);

  /** A frame transaction's frames and statuses, read from reth as the signature route reads them: an answer reth cannot give is an error, never an answer without them. */
  async function frameTxOf(hash: string): Promise<FrameTxFacts> {
    const tx = (await reth.rpc("eth_getTransactionByHash", [hash])) as { input?: unknown } | null;
    const receipt = await reth.rpc("eth_getTransactionReceipt", [hash]);
    const statuses = receipt !== null && typeof receipt === "object" ? frameReceiptFacts(receipt as Record<string, unknown>).statuses : null;
    if (typeof tx?.input !== "string" || !isHexBytes(tx.input, { upper: true }) || statuses === null) throw new RethError("the frames of the transaction cannot be read");
    return frameFacts(decodeFrameTx(Buffer.from(tx.input.slice(2), "hex")), statuses);
  }

  async function trace(hash: string, q: URLSearchParams): Promise<Answer> {
    const raw = q.get("raw") === "1", here = await finalTx(hash);
    if (!here) return fail(404, NOT_FOUND_HERE);
    let t;
    try {
      t = await traceOf(reth, hash);
    } catch (e) {
      if (e instanceof RethTooBig) return fail(502, "the trace is too big to serve");
      throw e;
    }
    if (!t) return fail(404, "reth holds no trace of that transaction.");
    const frames = t.frames.map((f: CallFrame) => pick({ ...f, input: raw ? f.input : cut(f.input), inputSize: (f.input.length - 2) / 2 }, F.frame));
    // A frame transaction's trace has no empty root (traceOf leaves it out), and its calls follow each frame's own result, which the page needs the frames and statuses for.
    const frameTx = t.frames.some((f) => f.traceAddress.length === 0) ? null : await frameTxOf(hash);
    // The trace of a transaction in a final block is a chain fact that never changes.
    return cached(ok(pick({ frames, truncated: t.truncated, frameTx }, F.trace)), "immutable");
  }

  const UPDATE_FILTERS = ["all", "first", "retried", "refused", "legs"] as const;

  /** An update in the fields of the list: its legs by kind in a block of their own. */
  const updateOut = (u: UpdateRow) => ({ ...pick(u, F.updateItem), legs: u.legs && pick(u.legs, F.updateLegs) });

  async function updates(q: URLSearchParams): Promise<Answer> {
    const f = q.get("filter") ?? "all", format = q.get("format"), order = q.get("order") ?? "desc";
    if (!(UPDATE_FILTERS as readonly string[]).includes(f)) throw new BadRequest(`filter is one of ${UPDATE_FILTERS.join(", ")}.`);
    if (format !== null && format !== "csv") throw new BadRequest("format is csv, or left out for JSON.");
    if (order !== "desc" && order !== "asc") throw new BadRequest("order is desc (newest first) or asc (oldest first).");
    const filter = f as UpdateFilter;
    if (format === "csv") return updatesCsv(q, filter, order === "asc");
    // A key belongs to the way it was given: `before` pages newest first, `after` pages oldest first.
    if (order === "asc" && q.has("before")) throw new BadRequest("before pages the newest first; with order=asc the key is after.");
    if (order === "desc" && q.has("after")) throw new BadRequest("after pages the oldest first, with order=asc; the key of the newest first is before.");
    const limit = limitOf(q.get("limit")), before = cursorOf(q.get(order === "asc" ? "after" : "before"), ["int", "text"]);
    const p = pageOf(await rest.updates(before, limit, filter, order === "asc"), limit, (u) => keyOf(u.micros, u.updateId));
    return cached(ok(pick({ items: p.items.map(updateOut), next: p.next }, F.page)), "list");
  }

  /** The newest (or oldest) updates of the filter as a file, with the columns of the list: a bounded export, not a way to walk the chain. */
  async function updatesCsv(q: URLSearchParams, filter: UpdateFilter, asc: boolean): Promise<Answer> {
    const raw = q.get("limit"), limit = raw === null ? CSV_MAX : Math.min(CSV_MAX, Math.max(limitOf(raw), Number(raw)));
    const rows = (await rest.updates(null, limit, filter, asc)).slice(0, limit);
    const lines = ["block,time,transactions,status,attempts,refused_attempts,settlement_seconds,settlement_from,choice,legs,deposits,withdrawals,payments,locks,releases,canton_update_id"];
    const secs = (n: number | null) => (n === null ? null : n.toFixed(3));
    for (const u of rows) {
      const choice = u.submittedTemplate === null || u.submittedChoice === null ? null : `${u.submittedTemplate.split(":").pop()} ${u.submittedChoice}`;
      lines.push([u.block, u.recordTime, u.txCount, u.status, u.attempts, u.refused, secs(u.settleSeconds), u.settleFrom, choice, u.legs?.total ?? null, u.legs?.deposit ?? null, u.legs?.withdrawal ?? null, u.legs?.payment ?? null, u.legs?.lock ?? null, u.legs?.release ?? null, u.updateId].map(csvCell).join(","));
    }
    const answer = ok(lines.join("\r\n") + "\r\n");
    return cached({ ...answer, headers: { "content-type": "text/csv; charset=utf-8", "content-disposition": 'attachment; filename="canton-updates.csv"' } }, "list");
  }

  async function cantonStats(q: URLSearchParams): Promise<Answer> {
    const w = q.get("window") ?? "24h";
    if (!(w in STATS_WINDOWS)) throw new BadRequest(`window is one of ${Object.keys(STATS_WINDOWS).join(", ")}.`);
    const s = await rest.cantonStats(w as keyof typeof STATS_WINDOWS);
    return cached(ok(pick({ ...s, attempts: pick(s.attempts, F.cantonStatsAttempts), settlement: pick(s.settlement, F.cantonStatsSettlement) }, F.cantonStats)), "list");
  }

  async function oneUpdate(id: string): Promise<Answer> {
    if (!UPDATE.test(id)) return fail(400, "A Canton update is named by its id, 1220 and 64 hex digits.");
    const u = await rest.update(id);
    if (!u) return fail(404, NOT_FOUND_HERE);
    const view = pick({ attempts: u.view.attempts.map((a) => pick(a, F.updateAttempt)), timeline: u.view.timeline.map((t) => pick(t, F.updateStep)), proofCheck: pick(u.view.proofCheck, F.updateProofCheck) }, F.updateView);
    return cached(ok(pick({ ...u, template: pick(u.template, F.updateTemplate), signatories: u.signatories.map((s) => pick(s, F.signatory)), producerRecord: u.producerRecord && pick(u.producerRecord, F.producerRecord), legs: u.legs && pick(u.legs, F.updateLegs), view }, F.updateDetail)), "composite");
  }

  /** The EVM transactions an update settled: its block's, in order. */
  async function updateTxs(id: string, q: URLSearchParams): Promise<Answer> {
    if (!UPDATE.test(id)) return fail(400, "A Canton update is named by its id, 1220 and 64 hex digits.");
    const limit = limitOf(q.get("limit")), after = afterOf(q, ["int4"]), n = await rest.updateBlock(id);
    if (n === undefined) return fail(404, NOT_FOUND_HERE);
    return cached(ok(txPage(await rest.blockTxs(n, (after?.[0] as number | undefined) ?? null, limit), limit, (t) => keyOf(t.index))), "composite");
  }

  /** The updates just newer and just older than one, by the list's key: a window of the list, so a newer update can still join it. */
  async function around(id: string, q: URLSearchParams): Promise<Answer> {
    const n = aroundOf(q.get("n"));
    if (!UPDATE.test(id)) return fail(400, "A Canton update is named by its id, 1220 and 64 hex digits.");
    const here = await rest.aroundOne(id);
    if (!here) return fail(404, NOT_FOUND_HERE);
    const { newer, older } = await rest.around(here.micros, id, n);
    const items = [...newer, here, ...older];
    return cached(ok(pick({ items: items.map((u) => pick(u, F.updateAroundItem)) }, F.updateAround)), "list");
  }

  return router([
    ["/api/blocks", (_, q) => blocks(q)],
    ["/api/blocks/{id}", (id) => oneBlock(id)],
    ["/api/blocks/{id}/transactions", (id, q) => blockTxs(id, q)],
    ["/api/blocks/{id}/legs", (id, q) => blockLegs(id, q)],
    ["/api/blocks/{id}/record", (id) => record(id)],
    ["/api/checkpoints/{first}", (first) => oneCheckpoint(first)],
    ["/api/txs", (_, q) => txs(q)],
    ["/api/txs/{hash}", (hash, q) => oneTx(hash, q)],
    ["/api/txs/{hash}/logs", (hash, q) => logs(hash, q)],
    ["/api/txs/{hash}/internal", (hash, q) => internal(hash, q)],
    ["/api/txs/{hash}/token-transfers", (hash, q) => transfers(hash, q)],
    ["/api/txs/{hash}/trace", (hash, q) => trace(hash, q)],
    ["/api/canton/updates", (_, q) => updates(q)],
    ["/api/canton/stats", (_, q) => cantonStats(q)],
    ["/api/canton/updates/{updateId}", (id) => oneUpdate(id)],
    ["/api/canton/updates/{updateId}/transactions", (id, q) => updateTxs(id, q)],
    ["/api/canton/updates/{updateId}/around", (id, q) => around(id, q)],
  ]);
}
