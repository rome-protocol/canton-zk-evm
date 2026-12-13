/**
 * The REST routes of accounts, contracts, tokens and gateway legs, and the search (design 6.1 and 7). Every answer is built field by field from the allowlists
 * in fields.ts, every list is a keyset page, and every 200 carries the cache rule of what it holds.
 *
 * Most of what these routes list is written by stage 2, which may be behind stage 1: every page and every composite answer carries `derived`, true when the derive
 * cursor has reached the newest final block, and false while newer blocks have not been counted yet (what is listed is then true as of the cursor, not as of the head).
 * An address's balance is never the database's copy: it is read from reth at the newest final block.
 */
import type { Answer } from "../api.ts";
import { cached } from "./cache.ts";
import { TOKEN_STANDARDS, TX_DIRECTIONS, type AccountRest, type AddressSort, type ContractSort, type NftGroup, type TokenSort, type TokenStandard, type TokenTransferItem, type SwapItem, type TxDirection } from "./account-rest.ts";
import { FIELDS, REST_FIELDS as F, pick, pickTx } from "./fields.ts";
import { BadRequest, cursorOf, keyOf, limitOf, pageOf } from "./paging.ts";
import { router } from "./router.ts";
import { directSchemeOf } from "../direct-account.ts";
import type { Reth } from "../reth.ts";

const TOPIC = /^0x[0-9a-f]{64}$/, ADDRESS = /^0x[0-9a-f]{40}$/, LEG_ID = /^0x[0-9a-f]{64}$/;
const ok = (body: unknown): Answer => ({ status: 200, body });
const fail = (status: number, error: string): Answer => ({ status, body: { error } });
const sortHelp = (allowed: readonly string[]) => `sort is one of ${allowed.join(", ")}.`;

/** The orders each list can be read in; the first is the default. */
export const SORTS = { addresses: ["balance", "txs"], contracts: ["interactions", "newest", "oldest"], tokens: ["holders", "transfers", "newest"] } as const;

export const NO_ADDRESS = "An address is 0x and 40 hex digits.";
export const NO_CONTRACT = "No contract is held at that address.";
export const NO_TOKEN = "No token is held at that address.";
export const NO_LEG = "No gateway leg has that id.";
export const NO_SWAP = "No swap has that payment id.";
export const NO_PAYOUT = "No payout has that id.";
/** Most addresses one request may ask the labels of. */
export const MAX_LABELS = 100;
/** What the first part of a name search may be: it is matched as text, never as a pattern, and a very short or very long one is not a name. */
const NAME = /^.{2,64}$/s;

export interface AccountRouteDeps {
  accounts: AccountRest;
  /** reth, for the balance of an address at the newest final block, and its code (a direct-signing account is known by it). */
  reth: Pick<Reth, "balanceAt" | "code">;
  /** The search as it stood before names: a block, a hash, an address or a Canton update id. Its answer for a text that is none of them is the 404. */
  search: (q: string) => Promise<Answer>;
  /** The public address of the twin registry service when the deployment names one; null (the default) when not. The twins answer carries it for the page's "registry service" line. */
  twinRegistryUrl?: string | null;
}

/** The routes of accounts, contracts, tokens and legs: a router for a request's path, with the list of the paths it serves. */
export function accountRoutes({ accounts, reth, search, twinRegistryUrl = null }: AccountRouteDeps) {
  /** A page of rows in the fields of an allowlist. `derived` is the pages' own word on stage 2, and is always given: these lists are all derived. */
  const page = <T extends object, K extends keyof T>(rows: T[], limit: number, key: (r: T) => string, fields: readonly K[], derived: boolean) => {
    const p = pageOf(rows, limit, key);
    return pick({ derived, items: p.items.map((r) => pick(r, fields)), next: p.next }, F.derivedPage);
  };
  /** A swap in the fields of its allowlists, each part picked on its own. */
  const swapOf = (s: SwapItem) => pick({
    ...s, offer: pick(s.offer, F.swapOffer), evm: pick(s.evm, F.swapEvm), canton: pick({ ...s.canton, instrument: s.canton.instrument && pick(s.canton.instrument, FIELDS.legInstrument) }, F.swapCanton),
    payment: pick(s.payment, F.swapPayment), claim: s.claim && pick(s.claim, F.swapClaim),
  }, F.swap);
  const isDerived = async (): Promise<boolean> => {
    const { head, cursor } = await accounts.derivedThrough();
    return head === null || cursor >= head;
  };
  /**
   * Nothing is held at an address: a final 404 when stage 2 has caught up. While it is behind, the contract or the token may be in a block that it has not
   * reached, so the answer is the same 404 `{ error }` with where stage 2 is in its text, not a final no.
   */
  const missing = async (none: string): Promise<Answer> => {
    const { head, cursor } = await accounts.derivedThrough();
    if (head === null || cursor >= head) return fail(404, none);
    return { status: 404, body: { error: `${none} It may be in a block that is not counted yet: stage 2 is at block ${cursor} of ${head}.` } };
  };
  const addressOf = (a: string): string => {
    if (!ADDRESS.test(a)) throw new BadRequest(NO_ADDRESS);
    return a;
  };
  const verifiedOf = (raw: string | null): boolean | null => {
    if (raw === null || raw === "") return null;
    if (raw !== "true" && raw !== "false") throw new BadRequest("verified is true or false.");
    return raw === "true";
  };
  const sort = <T extends string>(q: URLSearchParams, allowed: readonly T[]): T => {
    const raw = q.get("sort");
    if (raw !== null && !(allowed as readonly string[]).includes(raw)) throw new BadRequest(sortHelp(allowed));
    return (raw ?? allowed[0]) as T;
  };

  async function addressList(q: URLSearchParams): Promise<Answer> {
    const by = sort<AddressSort>(q, SORTS.addresses), limit = limitOf(q.get("limit"));
    const before = cursorOf(q.get("before"), by === "balance" ? ["uint", "addr"] : ["int", "addr"]);
    const rows = await accounts.addresses(by, before, limit);
    return cached(ok(page(rows, limit, (a) => keyOf(by === "balance" ? (a.balance as string) : a.txCount, a.address), F.addressItem, await isDerived())), "list");
  }

  async function oneAddress(a: string): Promise<Answer> {
    addressOf(a);
    const { head } = await accounts.derivedThrough();
    // The balance a tool acts on is reth's at the newest final block, never the database's copy; with no final block yet there is nothing to read it at.
    const [held, balance, code] = await Promise.all([accounts.address(a), head === null ? Promise.resolve(null) : reth.balanceAt(a, head), reth.code(a)]);
    const direct = directSchemeOf(code);
    const body = {
      quantumSafe: false, accountType: null, directSigning: null,
      address: a, kind: "account", sentCount: 0, receivedCount: 0, internalCount: 0, tokenTransferCount: 0, erc20TransferCount: 0, nftTransferCount: 0, firstSeenBlock: null, firstSeenTimestamp: null, lastActiveBlock: null, lastActiveTimestamp: null, createdCount: 0, createdCountCapped: false, fundedBy: null, token: null, createdBy: null, ...held,
      balance: balance === null ? null : balance.toString(), balanceBlock: head, derived: await isDerived(),
      ...(direct ? { quantumSafe: true, accountType: "quantum-safe", directSigning: direct } : {}),
    };
    return cached(ok(pick({ ...body, fundedBy: body.fundedBy && pick(body.fundedBy, F.funding) }, F.addressDetail)), "composite");
  }

  const CSV_MAX = 1000;
  const csvCell = (v: string | number | null) => (v === null ? "" : String(v));
  const directionOf = (q: URLSearchParams): TxDirection => {
    const d = q.get("direction") ?? "all";
    if (!(TX_DIRECTIONS as readonly string[]).includes(d)) throw new BadRequest(`direction is one of ${TX_DIRECTIONS.join(", ")}.`);
    return d as TxDirection;
  };

  async function addressTxs(a: string, q: URLSearchParams): Promise<Answer> {
    addressOf(a);
    const direction = directionOf(q), format = q.get("format");
    if (format !== null && format !== "csv") throw new BadRequest("format is csv, or left out for JSON.");
    if (format === "csv") return addressTxsCsv(a, q, direction);
    const limit = limitOf(q.get("limit")), before = cursorOf(q.get("before"), ["int", "int4"]);
    const rows = await accounts.addressTxs(a, before, limit, direction);
    const p = pageOf(rows, limit, (t) => keyOf(t.block, t.index));
    return cached(ok(pick({ items: p.items.map(pickTx), next: p.next }, F.page)), "list");
  }

  /** The newest transactions of an address as a file, with the columns of the list and which way each went: a bounded export (the cap of the other CSVs), not a way to walk its history. */
  async function addressTxsCsv(a: string, q: URLSearchParams, direction: TxDirection): Promise<Answer> {
    const raw = q.get("limit"), limit = raw === null ? CSV_MAX : Math.min(CSV_MAX, Math.max(limitOf(raw), Number(raw)));
    const rows = (await accounts.addressTxs(a, null, limit, direction, false)).slice(0, limit);
    const lines = ["hash,block,index,time,from,to,created_contract,method_id,value_wei,gas_used,gas_price_wei,success,direction"];
    for (const t of rows) {
      lines.push([t.hash, t.block, t.index, new Date(t.timestamp * 1000).toISOString(), t.from, t.to, t.created, t.methodId, t.value, t.gasUsed, t.gasPrice, t.success ? "true" : "false", direction === "all" ? (t.from === a ? "sent" : "received") : direction].map(csvCell).join(","));
    }
    const answer = ok(lines.join("\r\n") + "\r\n");
    return cached({ ...answer, headers: { "content-type": "text/csv; charset=utf-8", "content-disposition": `attachment; filename="transactions-${a}.csv"` } }, "list");
  }

  async function addressInternal(a: string, q: URLSearchParams): Promise<Answer> {
    addressOf(a);
    const limit = limitOf(q.get("limit")), before = cursorOf(q.get("before"), ["int", "int4", "trace"]);
    const rows = await accounts.addressInternal(a, before, limit);
    return cached(ok(page(rows, limit, (c) => keyOf(c.block, c.txIndex, "t" + c.traceAddress.join("-")), F.addressInternal, await isDerived())), "list");
  }

  async function contractEvents(a: string, q: URLSearchParams): Promise<Answer> {
    addressOf(a);
    const limit = limitOf(q.get("limit")), before = cursorOf(q.get("before"), ["int", "int4"]), topic = q.get("topic0");
    if (topic !== null && !TOPIC.test(topic)) throw new BadRequest("topic0 is 0x and 64 hex digits.");
    const rows = await accounts.contractEvents(a, topic, before, limit);
    const p = pageOf(rows, limit, (e) => keyOf(e.block, e.logIndex));
    return cached(ok(pick({ items: p.items.map((e) => pick(e, F.contractEvent)), next: p.next }, F.page)), "list");
  }

  /** A key belongs to the way it was given: `before` pages newest first (or most first), `after` pages from the other end, with order=asc; a key of the other way is a mistake, not a page. */
  const orderOf = (q: URLSearchParams): "desc" | "asc" => {
    const order = q.get("order") ?? "desc";
    if (order !== "desc" && order !== "asc") throw new BadRequest("order is desc (the list's own order) or asc (from the other end).");
    if (order === "asc" && q.has("before")) throw new BadRequest("before pages the list's own way; with order=asc the key is after.");
    if (order === "desc" && q.has("after")) throw new BadRequest("after pages from the other end, with order=asc; the key of the list's own way is before.");
    return order;
  };

  /** `standard` is one of the three, spelt as the lists spell it; a value that is none of them is a mistake, not an empty list. */
  const standardOf = (q: URLSearchParams): TokenStandard | null => {
    const v = q.get("standard");
    if (v === null) return null;
    if (!(TOKEN_STANDARDS as readonly string[]).includes(v)) throw new BadRequest(`standard is one of ${TOKEN_STANDARDS.join(", ")}.`);
    return v as TokenStandard;
  };
  /** An address's transfers also take the NFT group: `nft` (or `NFT`) is ERC-721 and ERC-1155 together. */
  const transferStandardOf = (q: URLSearchParams): TokenStandard | NftGroup | null => {
    const v = q.get("standard");
    if (v !== null && v.toLowerCase() === "nft") return "nft";
    try { return standardOf(q); } catch { throw new BadRequest(`standard is one of ${TOKEN_STANDARDS.join(", ")}, or nft for ERC-721 and ERC-1155 together.`); }
  };

  async function addressTransfers(a: string, q: URLSearchParams): Promise<Answer> {
    addressOf(a);
    const format = formatOf(q), standard = transferStandardOf(q), token = q.get("token");
    if (token !== null) addressOf(token);
    if (format === "csv") return transfersCsv(`token-transfers-${a}.csv`, csvLimitOf(q), (limit) => accounts.addressTransfers(a, null, limit, { token, standard }));
    const limit = limitOf(q.get("limit")), before = cursorOf(q.get("before"), ["int", "int4", "int4"]);
    const rows = await accounts.addressTransfers(a, before, limit, { token, standard });
    return cached(ok(page(rows, limit, (t) => keyOf(t.block, t.logIndex, t.batchIndex), F.tokenTransferItem, await isDerived())), "list");
  }

  /** The most rows of a file: the limit asked up to the cap of the CSVs, the cap when none is. */
  const csvLimitOf = (q: URLSearchParams): number => {
    const raw = q.get("limit");
    return raw === null ? CSV_MAX : Math.min(CSV_MAX, Math.max(limitOf(raw), Number(raw)));
  };
  const formatOf = (q: URLSearchParams): "csv" | null => {
    const f = q.get("format");
    if (f !== null && f !== "csv") throw new BadRequest("format is csv, or left out for JSON.");
    return f;
  };

  /**
   * Token transfers as a file, newest first, with the columns of the list: a bounded export (the cap of the other CSVs), not a way to walk the history. Transfers are
   * stage 2's, and a file has no `derived` field, so the header `x-derived` says whether stage 2 had caught up: when it says false, the file may lack the newest rows.
   */
  async function transfersCsv(name: string, limit: number, read: (limit: number) => Promise<TokenTransferItem[]>): Promise<Answer> {
    const [rows, derived] = [(await read(limit)).slice(0, limit), await isDerived()];
    const lines = ["tx_hash,block,log_index,batch_index,time,method_id,creation,token,standard,from,to,amount,token_id"];
    for (const t of rows) {
      lines.push([t.txHash, t.block, t.logIndex, t.batchIndex, new Date(t.timestamp * 1000).toISOString(), t.methodId, String(t.creation), t.token, t.standard, t.from, t.to, t.amount, t.tokenId].map(csvCell).join(","));
    }
    const answer = ok(lines.join("\r\n") + "\r\n");
    return cached({ ...answer, headers: { "content-type": "text/csv; charset=utf-8", "content-disposition": `attachment; filename="${name}"`, "x-derived": String(derived) } }, "list");
  }

  /** The transfers of every token, newest first. */
  async function allTransfers(q: URLSearchParams): Promise<Answer> {
    const limit = limitOf(q.get("limit")), before = cursorOf(q.get("before"), ["int", "int4", "int4"]), standard = standardOf(q);
    const rows = await accounts.allTransfers(standard, before, limit);
    return cached(ok(page(rows, limit, (t) => keyOf(t.block, t.logIndex, t.batchIndex), F.tokenTransferItem, await isDerived())), "list");
  }

  async function addressTokens(a: string, q: URLSearchParams): Promise<Answer> {
    addressOf(a);
    const limit = limitOf(q.get("limit")), after = cursorOf(q.get("after"), ["addr", "uint"]);
    const rows = await accounts.holdings(a, after, limit);
    return cached(ok(page(rows, limit, (h) => keyOf(h.token, h.tokenId), F.holding, await isDerived())), "composite");
  }

  async function addressContracts(a: string, q: URLSearchParams): Promise<Answer> {
    addressOf(a);
    const limit = limitOf(q.get("limit")), before = cursorOf(q.get("before"), ["int", "int4", "addr"]);
    const rows = await accounts.contractsMadeBy(a, before, limit);
    return cached(ok(page(rows, limit, (c) => keyOf(c.creationBlock ?? 0, c.creationTxIndex ?? 0, c.address), F.contractItem, await isDerived())), "list");
  }

  async function coinHistory(a: string, q: URLSearchParams): Promise<Answer> {
    addressOf(a);
    const limit = limitOf(q.get("limit")), before = cursorOf(q.get("before"), ["int"]);
    const rows = await accounts.coinHistory(a, (before?.[0] as number | undefined) ?? null, limit);
    return cached(ok(page(rows, limit, (c) => keyOf(c.block), F.coinPoint, await isDerived())), "list");
  }

  async function contractList(q: URLSearchParams): Promise<Answer> {
    const by = sort<ContractSort>(q, SORTS.contracts), limit = limitOf(q.get("limit")), verified = verifiedOf(q.get("verified"));
    const order = orderOf(q);
    const before = cursorOf(q.get(order === "asc" ? "after" : "before"), by === "interactions" ? ["int", "addr"] : ["int", "int4", "addr"]);
    const [rows, counts] = await Promise.all([accounts.contracts(by, verified, before, limit, order), accounts.contractCounts()]);
    const key = (c: (typeof rows)[number]) => (by === "interactions" ? keyOf(c.interactionCount, c.address) : keyOf(c.creationBlock ?? 0, c.creationTxIndex ?? 0, c.address));
    const total = verified === null ? counts.all : verified ? counts.verified : counts.notVerified;
    return cached(ok(pick({ ...page(rows, limit, key, F.contractItem, await isDerived()), total, counts }, F.contractPage)), "list");
  }

  async function oneContract(a: string): Promise<Answer> {
    addressOf(a);
    const c = await accounts.contract(a);
    if (!c) return missing(NO_CONTRACT);
    return cached(ok(pick({ ...c, proxy: c.proxy && pick(c.proxy, F.proxy), verification: c.verification && pick(c.verification, F.verification), derived: await isDerived() }, F.contractDetail)), "composite");
  }

  async function contractSource(a: string): Promise<Answer> {
    addressOf(a);
    const { held, source } = await accounts.source(a);
    if (!held) return missing(NO_CONTRACT);
    const empty = { address: a, verified: false, matchType: null, language: null, compilerVersion: null, codeFormat: null, contractPath: null, contractName: null, optimizerEnabled: null, optimizerRuns: null, evmVersion: null, license: null, settings: null, files: [], abi: null, constructorArgs: null, matchNote: null, libraries: null, verifiedAt: null, method: null, tool: null };
    const body = source ? { ...source, address: a, verified: true, files: source.files.map((f) => pick(f, F.sourceFile)) } : empty;
    return cached(ok(pick(body, F.source)), "composite");
  }

  async function tokenList(q: URLSearchParams): Promise<Answer> {
    const by = sort<TokenSort>(q, SORTS.tokens), limit = limitOf(q.get("limit")), standard = standardOf(q);
    const wrapped = q.get("gateway");
    if (wrapped !== null && wrapped !== "true") throw new BadRequest("gateway is true, for the tokens the gateway wrapped, or left out.");
    const gateway = wrapped === "true", order = orderOf(q);
    const rwaAsked = q.get("erc3643");
    if (rwaAsked !== null && rwaAsked !== "true") throw new BadRequest("erc3643 is true, for the ERC-3643 tokens, or left out.");
    const rwa = rwaAsked === "true";
    if (rwa && gateway) throw new BadRequest("erc3643 and gateway cannot be asked together.");
    const before = cursorOf(q.get(order === "asc" ? "after" : "before"), ["int", "addr"]);
    const [rows, { counts, gateway: wrappedCounts, erc3643: rwaCounts }] = await Promise.all([accounts.tokens(by, before, limit, standard, gateway, order, rwa), accounts.tokenCounts()]);
    const key = (t: (typeof rows)[number]) => keyOf(by === "holders" ? t.holderCount : by === "transfers" ? t.transferCount : t.firstTransferBlock, t.address);
    // `counts`, `gatewayCount` and `erc3643Count` are every standard's, whatever is asked (they label the tabs); `total` is the list's own.
    const own = gateway ? wrappedCounts : rwa ? rwaCounts : counts, sum = (c: Record<TokenStandard, number>) => c["ERC-20"] + c["ERC-721"] + c["ERC-1155"];
    const total = standard === null ? sum(own) : own[standard], gatewayCount = sum(wrappedCounts), erc3643Count = sum(rwaCounts);
    return cached(ok(pick({ ...page(rows, limit, key, F.tokenItem, await isDerived()), total, counts, gatewayCount, erc3643Count }, F.tokenPage)), "list");
  }

  async function oneToken(a: string): Promise<Answer> {
    addressOf(a);
    const t = await accounts.token(a);
    if (!t) return missing(NO_TOKEN);
    return cached(ok(pick({ ...t, canton: t.canton && pick(t.canton, F.cantonCustody), twin: t.twin && pick(t.twin, F.twinSupply), derived: await isDerived() }, F.tokenDetail)), "composite");
  }

  async function tokenHolders(a: string, q: URLSearchParams): Promise<Answer> {
    addressOf(a);
    const limit = limitOf(q.get("limit")), before = cursorOf(q.get("before"), ["uint", "addr", "uint"]);
    if (!(await accounts.token(a))) return missing(NO_TOKEN);
    const rows = await accounts.holders(a, before, limit);
    return cached(ok(page(rows, limit, (h) => keyOf(h.value, h.holder, h.tokenId), F.holder, await isDerived())), "list");
  }

  async function tokenTransfers(a: string, q: URLSearchParams): Promise<Answer> {
    addressOf(a);
    const csv = formatOf(q) === "csv", limit = csv ? csvLimitOf(q) : limitOf(q.get("limit")), before = csv ? null : cursorOf(q.get("before"), ["int", "int4", "int4"]);
    if (!(await accounts.token(a))) return missing(NO_TOKEN);
    if (csv) return transfersCsv(`token-transfers-${a}.csv`, limit, (n) => accounts.tokenTransfers(a, null, n));
    const rows = await accounts.tokenTransfers(a, before, limit);
    return cached(ok(page(rows, limit, (t) => keyOf(t.block, t.logIndex, t.batchIndex), F.tokenTransferItem, await isDerived())), "list");
  }

  // The legs are stage 1 facts: they are complete as soon as their block is final.
  async function legList(q: URLSearchParams): Promise<Answer> {
    const limit = limitOf(q.get("limit")), before = cursorOf(q.get("before"), ["int", "int4"]);
    const p = pageOf(await accounts.legs(before, limit), limit, (l) => keyOf(l.block, l.legIndex));
    return cached(ok(pick({ items: p.items.map((l) => pick(l, F.legItem)), next: p.next }, F.page)), "list");
  }

  async function oneLeg(id: string): Promise<Answer> {
    if (!LEG_ID.test(id)) throw new BadRequest("A leg is named by its id, 0x and 64 hex digits.");
    const l = await accounts.leg(id);
    return l ? cached(ok(pick(l, F.legItem)), "composite") : fail(404, NO_LEG);
  }

  // The twins page is made of what the indexer keeps (the chain record, the per-token sums, the custody read, the legs): no chain or ledger is read for a request.
  async function twinsPage(): Promise<Answer> {
    const t = await accounts.twins();
    return cached(ok(pick({
      ...t, registryService: twinRegistryUrl, vaults: t.vaults.map((v) => pick(v, F.twinVault)), twins: t.twins.map((x) => pick(x, F.twinLine)), canton: t.canton.map((c) => pick(c, F.twinCanton)), legs: t.legs.map((l) => pick(l, F.twinLeg)),
    }, F.twins)), "composite");
  }

  // The swaps are stage 1 facts too: a trade, its payment and its claim are read without stage 2.
  async function swapList(q: URLSearchParams): Promise<Answer> {
    const limit = limitOf(q.get("limit")), before = cursorOf(q.get("before"), ["int", "int4"]);
    const p = pageOf(await accounts.swaps(before, limit), limit, (s) => keyOf(s.payment.block, s.payment.legIndex));
    return cached(ok(pick({ items: p.items.map(swapOf), next: p.next }, F.page)), "list");
  }

  async function oneSwap(id: string): Promise<Answer> {
    if (!LEG_ID.test(id)) throw new BadRequest("A swap is named by its payment id, 0x and 64 hex digits.");
    const s = await accounts.swap(id);
    return s ? cached(ok(swapOf(s)), "composite") : fail(404, NO_SWAP);
  }

  // The gateway's open receipts for one address, and one payout by its id: read from what the indexer keeps.
  async function depositList(q: URLSearchParams): Promise<Answer> {
    const recipient = q.get("recipient") ?? "";
    if (!ADDRESS.test(recipient)) throw new BadRequest("recipient is an EVM address: lowercase 0x and 40 hex digits.");
    return cached(ok(pick({ items: (await accounts.deposits(recipient)).map((d) => pick(d, F.deposit)) }, F.deposits)), "list");
  }

  async function onePayout(id: string): Promise<Answer> {
    if (!LEG_ID.test(id)) throw new BadRequest("A payout is named by its id, 0x and 64 hex digits.");
    const p = await accounts.payout(id);
    return p ? cached(ok(pick(p, F.payout)), "composite") : fail(404, NO_PAYOUT);
  }

  /** The names of up to MAX_LABELS addresses at once, for the pages that show a contract or a token by name. Each address is answered once, in the order it was first asked. */
  async function labelList(q: URLSearchParams): Promise<Answer> {
    const raw = q.get("addresses");
    const asked = raw === null || raw === "" ? [] : raw.split(",");
    if (asked.length === 0 || asked.length > MAX_LABELS || !asked.every((a) => ADDRESS.test(a))) throw new BadRequest(`addresses is 1 to ${MAX_LABELS} lowercase 0x addresses of 40 hex digits, joined by ",".`);
    const items = (await accounts.labels([...new Set(asked)])).map((l) => pick(l, F.label));
    return cached(ok(pick({ items }, F.labels)), "list");
  }

  /** What was typed, as a place to open. A block, a hash, an address or a Canton update id go the way they always did; the start of a token's or a verified contract's name lists its matches. */
  async function find(q: string): Promise<Answer> {
    const text = q.trim().toLowerCase();
    const found = await search(text);
    if (found.status === 200) return cached(ok(pick({ path: (found.body as { path: string }).path, matches: [] }, F.search)), "list");
    if (!NAME.test(text)) return found;
    const matches = await accounts.byName(text, 10);
    if (matches.length === 0) return found;
    const items = matches.map((m) => pick({ ...m, path: m.kind === "token" ? `/token/${m.address}` : `/address/${m.address}` }, F.searchMatch));
    return cached(ok(pick({ path: items[0]!.path, matches: items }, F.search)), "list");
  }

  return router([
    ["/api/addresses", (_, q) => addressList(q)],
    ["/api/addresses/{address}", (a) => oneAddress(a)],
    ["/api/addresses/{address}/txs", (a, q) => addressTxs(a, q)],
    ["/api/addresses/{address}/internal", (a, q) => addressInternal(a, q)],
    ["/api/addresses/{address}/token-transfers", (a, q) => addressTransfers(a, q)],
    ["/api/addresses/{address}/tokens", (a, q) => addressTokens(a, q)],
    ["/api/addresses/{address}/contracts", (a, q) => addressContracts(a, q)],
    ["/api/addresses/{address}/coin-history", (a, q) => coinHistory(a, q)],
    ["/api/contracts", (_, q) => contractList(q)],
    ["/api/contracts/{address}", (a) => oneContract(a)],
    ["/api/contracts/{address}/source", (a) => contractSource(a)],
    ["/api/contracts/{address}/events", (a, q) => contractEvents(a, q)],
    ["/api/tokens", (_, q) => tokenList(q)],
    ["/api/tokens/{address}", (a) => oneToken(a)],
    ["/api/tokens/{address}/holders", (a, q) => tokenHolders(a, q)],
    ["/api/tokens/{address}/transfers", (a, q) => tokenTransfers(a, q)],
    ["/api/token-transfers", (_, q) => allTransfers(q)],
    ["/api/labels", (_, q) => labelList(q)],
    ["/api/legs", (_, q) => legList(q)],
    ["/api/legs/{id}", (id) => oneLeg(id)],
    ["/api/twins", () => twinsPage()],
    ["/api/canton/deposits", (_, q) => depositList(q)],
    ["/api/canton/payouts/{id}", (id) => onePayout(id)],
    ["/api/swaps", (_, q) => swapList(q)],
    ["/api/swaps/{payId}", (id) => oneSwap(id)],
    ["/api/search", (_, q) => find(q.get("q") ?? "")],
  ]);
}
