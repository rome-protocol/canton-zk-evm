import { readFileSync, statSync } from "node:fs";
import { isHexBytes } from "./hex.ts";

/**
 * The explorer's whole view of Canton: the JSON Ledger API of the participant that holds the reader party, three calls only, all reads.
 * It asks for the reader party's transactions, filtered to the block record, and keeps nothing else the answer might carry.
 * The custody read (`gatewayTokens` and `holdingPages`) and the venue read (`venuePages`) belong to a second client, made only when the gateway party and a token for it are configured:
 * it is the one place the explorer reads as the gateway, for the registered tokens, the walk of the holdings and the Canton side of the swaps (a venue's trades and the
 * funded claims they leave, without the venue's or the seller's party), and it keeps nothing else the answer carries.
 * The gateway party must be hosted on the participant at the same URL, since the offset it reads at is that participant's.
 */
export const READER_ENDPOINTS: ReadonlySet<string> = new Set(["GET /v2/state/ledger-end", "POST /v2/updates", "GET /v2/parties/participant-id"]);
/** The gateway client reads as the gateway with a token of its own, and may make these two calls: each client may read only with the rights of its own party. */
export const CUSTODY_ENDPOINTS: ReadonlySet<string> = new Set(["POST /v2/state/active-contracts", "POST /v2/updates"]);
/** Every call either client may make (the two lists together), for the check against Canton's own OpenAPI document. */
export const ALLOWED_ENDPOINTS: ReadonlySet<string> = new Set([...READER_ENDPOINTS, ...CUSTODY_ENDPOINTS]);

/** The package is named, not pinned by id, as the demo does; Canton picks the vetted version. */
export const BLOCK_RECORD_TEMPLATE = "#canton-zk-evm:Zk.Chain:BlockRecord";
const RECORD_SUFFIX = ":Zk.Chain:BlockRecord";
/** One per window of blocks (Daml 0.9.0): the folded proof of the window and the keys it was folded under. The reader party is an observer. */
export const CHECKPOINT_RECORD_TEMPLATE = "#canton-zk-evm:Zk.Chain:CheckpointRecord";
const CHECKPOINT_SUFFIX = ":Zk.Chain:CheckpointRecord";
export const GATEWAY_TOKEN_TEMPLATE = "#canton-zk-evm:Zk.Chain:GatewayToken";
export const ZK_CHAIN_TEMPLATE = "#canton-zk-evm:Zk.Chain:ZkChain";
const ZK_CHAIN_SUFFIX = ":Zk.Chain:ZkChain";
const GATEWAY_TOKEN_SUFFIX = ":Zk.Chain:GatewayToken";
/** The Canton side of a swap, as the gateway party sees it (Daml 0.4.0): a venue's trade, and the claim that settling it leaves. */
export const VENUE_TRADE_TEMPLATE = "#canton-zk-evm:Zk.Chain:VenueTrade";
export const FUNDED_CLAIM_TEMPLATE = "#canton-zk-evm:Zk.Chain:FundedClaim";
const VENUE_TRADE_SUFFIX = ":Zk.Chain:VenueTrade";
const FUNDED_CLAIM_SUFFIX = ":Zk.Chain:FundedClaim";
/** The token standard's Holding interface: what a holding shows as its view, whatever template the registry made it with. */
export const HOLDING_INTERFACE = "#splice-api-token-holding-v1:Splice.Api.Token.HoldingV1:Holding";
const HOLDING_SUFFIX = ":Splice.Api.Token.HoldingV1:Holding";
/** The gateway's own records of a deposit it accepted and of a payout it owes (Daml 0.6.0), and the token standard's transfer instruction, which shows a payout that was offered. */
export const RECEIPT_TEMPLATE = "#canton-zk-evm:Zk.Chain:Receipt";
/** A transfer the gateway noted and has not accepted (Daml 0.8.0): the block that records its claim accepts it. */
export const HELD_TEMPLATE = "#canton-zk-evm:Zk.Chain:HeldDeposit";
export const PAYOUT_TEMPLATE = "#canton-zk-evm:Zk.Chain:Payout";
export const INSTRUCTION_INTERFACE = "#splice-api-token-transfer-instruction-v1:Splice.Api.Token.TransferInstructionV1:TransferInstruction";
const RECEIPT_SUFFIX = ":Zk.Chain:Receipt";
const HELD_SUFFIX = ":Zk.Chain:HeldDeposit";
const PAYOUT_SUFFIX = ":Zk.Chain:Payout";
const INSTRUCTION_SUFFIX = ":Splice.Api.Token.TransferInstructionV1:TransferInstruction";
/** The key of a payout's offer that names the payout it pays. */
export const WITHDRAWAL_KEY = "romeprotocol.com/ostia-withdrawal";

export class LedgerError extends Error {
  /** For a refusal by the participant: its HTTP status and the start of its body (it names the cause by a code). */
  readonly status: number | undefined;
  readonly body: string | undefined;
  constructor(message: string, status?: number, body?: string) { super(message); this.status = status; this.body = body; }
}

/**
 * The bearer token of a participant that needs a login, read from the file LEDGER_TOKEN_FILE names. It is read on every call, so a file
 * that a refresh job rewrites is picked up without a restart, and only a file that its owner alone can read is used. Neither the token
 * nor any part of it goes into an error: the messages name the file and say what is wrong with it.
 */
export function readLedgerToken(file: string, setting = "LEDGER_TOKEN_FILE"): string {
  let text: string;
  try {
    if (statSync(file).mode & 0o077) throw new LedgerError(`${setting} ${file} must be readable by its owner only (chmod 600)`);
    text = readFileSync(file, "utf8");
  } catch (e) {
    if (e instanceof LedgerError) throw e;
    throw new LedgerError(`${setting} ${file} cannot be read`);
  }
  const token = text.trim();
  if (!/^[A-Za-z0-9._~+/=-]+$/.test(token)) throw new LedgerError(`${setting} ${file} must hold one token and nothing else`);
  return token;
}

/** One block's record on Canton. Hashes are 0x and lowercase; the header, transactions and proof are lowercase hex, exactly as the record holds them. */
export interface BlockRecord {
  updateId: string;
  offset: number;
  /** When Canton recorded the transaction, as Canton writes it (UTC). */
  recordTime: string;
  chainId: number;
  number: number;
  blockHash: string;
  parentHash: string;
  headerHex: string;
  txsHex: string;
  /** The wrapped PLONK proof, as hex. Empty for a block proven with the STARK, whose record names the proof by `proofSha256` instead. */
  proofHex: string;
  /** The SHA-256 of the block's STARK proof (64 lowercase hex digits, no prefix); null for a block with a PLONK proof. The proof is fetched by this hash and checked against it. */
  proofSha256: string | null;
  /** The two signers of the record: the chain's root of trust. The builder's and the reader's party ids are read and dropped. */
  operator: string;
  confirmer: string;
  /** What the reader's update says about itself, kept for the Canton view of a block. The observers are never read. */
  synchronizerId: string;
  /** When the transaction takes effect, as Canton writes it (UTC); the record time when Canton sends none. */
  effectiveAt: string;
  contractId: string;
  /** The record's template as the update names it: package id, module and entity. */
  template: { packageId: string; module: string; entity: string };
  /** The party ids that signed the record's creation: the operator and the confirmer, and no one else. */
  signatories: string[];
}

/**
 * One checkpoint on Canton: the blocks `firstNumber` to `lastNumber` (`count` of them), covered by one folded proof under the keys the record names. The keys and the hash chain
 * are 0x and lowercase; the proof is lowercase hex, as the record holds it. The window's block hashes are not in the record: they are the indexed blocks' own.
 */
export interface CheckpointRecord {
  updateId: string;
  offset: number;
  recordTime: string;
  contractId: string;
  chainId: number;
  firstNumber: number;
  lastNumber: number;
  count: number;
  startHashChain: string;
  endHashChain: string;
  programVK: string;
  rootC: string;
  foldRoot: string;
  proofHex: string;
}

type Json = Record<string, unknown>;

const obj = (v: unknown, what: string): Json => (typeof v === "object" && v !== null && !Array.isArray(v) ? (v as Json) : fail(what));
const fail = (what: string): never => { throw new LedgerError(`Canton sent ${what} that is not valid`); };

function field(args: Json, name: string, update: string): unknown {
  const v = args[name];
  if (v === undefined || v === null) throw new LedgerError(`the block record in update ${update} has no ${name}`);
  return v;
}
function text(args: Json, name: string, update: string, ok: (s: string) => boolean = (s) => s !== ""): string {
  const v = field(args, name, update);
  if (typeof v !== "string" || !ok(v)) throw new LedgerError(`the block record in update ${update} has a ${name} that is not valid`);
  return v;
}
/** A Daml Int comes as a string in the JSON API. */
function whole(args: Json, name: string, update: string): number {
  const v = field(args, name, update);
  const n = typeof v === "string" && /^\d+$/.test(v) ? Number(v) : v;
  if (typeof n !== "number" || !Number.isSafeInteger(n)) throw new LedgerError(`the block record in update ${update} has a ${name} that is not a whole number`);
  return n;
}
const HASH = (s: string) => /^(0x)?[0-9a-f]{64}$/.test(s);
const HEX = (s: string) => isHexBytes(s, { prefix: "none", empty: false });
/** Hex that may be empty: a block with no transactions has a txsHex of "", which Daml accepts and the record keeps. */
const HEX_OR_EMPTY = (s: string) => isHexBytes(s, { prefix: "none" });
const SHA256 = (s: string) => /^[0-9a-f]{64}$/.test(s);

/**
 * The proof of a record, as one of its two kinds. A record under the older package has no `proofSha256` (it is absent, or null), and its `proofHex` is the PLONK proof. A record with
 * `proofSha256` is a STARK block: the hash is 64 lowercase hex digits and `proofHex` is empty, because Daml sends it empty (a record with both has two proofs and is refused).
 */
function proofOf(a: Json, updateId: string): { proofHex: string; proofSha256: string | null } {
  const sha = a.proofSha256;
  if (sha === undefined || sha === null) return { proofHex: text(a, "proofHex", updateId, HEX), proofSha256: null };
  if (typeof sha !== "string" || !SHA256(sha)) throw new LedgerError(`the block record in update ${updateId} has a proofSha256 that is not 64 lowercase hex digits`);
  if (text(a, "proofHex", updateId, HEX_OR_EMPTY) !== "") throw new LedgerError(`the block record in update ${updateId} has a proofSha256 and also proof bytes: a record holds one proof`);
  return { proofHex: "", proofSha256: sha };
}

function record(tx: Json, event: Json): BlockRecord {
  const updateId = text(tx, "updateId", "?"), recordTime = text(tx, "recordTime", updateId, (s) => Number.isFinite(Date.parse(s)));
  const a = obj(event.createArgument, "a createArgument");
  const hash = (name: string) => "0x" + text(a, name, updateId, HASH).replace(/^0x/, "");
  text(a, "builder", updateId); text(a, "reader", updateId);
  const [packageId, module, entity, ...rest] = text(event, "templateId", updateId, (t) => t.split(":").length === 3 && !t.startsWith("#")).split(":");
  if (rest.length > 0 || !packageId || !module || !entity) fail("a template id");
  const signatories = field(event, "signatories", updateId);
  if (!Array.isArray(signatories) || signatories.length === 0 || signatories.some((x) => typeof x !== "string" || x === "")) {
    throw new LedgerError(`the block record in update ${updateId} has signatories that are not valid`);
  }
  return {
    updateId, offset: whole(tx, "offset", updateId), recordTime, chainId: whole(a, "chainId", updateId), number: whole(a, "number", updateId),
    blockHash: hash("blockHash"), parentHash: hash("parentHash"),
    headerHex: text(a, "headerHex", updateId, HEX), txsHex: text(a, "txsHex", updateId, HEX_OR_EMPTY), ...proofOf(a, updateId),
    operator: text(a, "operator", updateId), confirmer: text(a, "confirmer", updateId),
    synchronizerId: text(tx, "synchronizerId", updateId),
    effectiveAt: tx.effectiveAt === undefined ? recordTime : text(tx, "effectiveAt", updateId, (s) => Number.isFinite(Date.parse(s))),
    contractId: text(event, "contractId", updateId), template: { packageId: packageId!, module: module!, entity: entity! }, signatories: signatories as string[],
  };
}

const KEY64 = (s: string) => /^[0-9a-f]{64}$/.test(s);

/** A checkpoint record as the walk reads it; the field readers speak of block records, so a refusal is reworded here. */
function checkpointRecord(tx: Json, event: Json): CheckpointRecord {
  try {
    return readCheckpoint(tx, event);
  } catch (e) {
    throw e instanceof LedgerError ? new LedgerError(e.message.replace("the block record", "the checkpoint record")) : e;
  }
}

function readCheckpoint(tx: Json, event: Json): CheckpointRecord {
  const updateId = text(tx, "updateId", "?"), recordTime = text(tx, "recordTime", updateId, (s) => Number.isFinite(Date.parse(s)));
  const a = obj(event.createArgument, "a createArgument");
  const bad = (what: string): never => { throw new LedgerError(`the checkpoint record in update ${updateId} ${what}`); };
  const key = (name: string) => "0x" + text(a, name, updateId, KEY64);
  const firstNumber = whole(a, "firstNumber", updateId), lastNumber = whole(a, "lastNumber", updateId), count = whole(a, "count", updateId);
  if (count < 2 || lastNumber !== firstNumber + count - 1) bad("does not hold a window of at least two blocks, first to last");
  return {
    updateId, offset: whole(tx, "offset", updateId), recordTime, contractId: text(event, "contractId", updateId), chainId: whole(a, "chainId", updateId), firstNumber, lastNumber, count,
    startHashChain: key("startHashChain"), endHashChain: key("endHashChain"), programVK: key("programVK"), rootC: key("rootC"), foldRoot: key("foldRoot"),
    proofHex: text(a, "proofHex", updateId, HEX),
  };
}

/** The block records, and the checkpoint records, an update created. An update of another kind has none; other contracts and archived events are not read. */
function recordsIn(item: unknown): { offset: number; records: BlockRecord[]; checkpoints: CheckpointRecord[] } {
  const [kind, body] = Object.entries(obj(obj(item, "an update").update, "an update"))[0] ?? fail("an empty update");
  const value = obj(obj(body, "an update").value, "an update");
  const offset = value.offset;
  if (typeof offset !== "number") fail("an update with no offset");
  if (kind !== "Transaction") return { offset: offset as number, records: [], checkpoints: [] };
  const events = Array.isArray(value.events) ? value.events : fail("a transaction with no events");
  const created = (events as unknown[]).flatMap((e) => {
    const c = obj(e, "an event").CreatedEvent;
    return c === undefined ? [] : [obj(c, "an event")];
  });
  const named = (suffix: string) => created.filter((c) => typeof c.templateId === "string" && c.templateId.endsWith(suffix));
  return { offset: offset as number, records: named(RECORD_SUFFIX).map((c) => record(value, c)), checkpoints: named(CHECKPOINT_SUFFIX).map((c) => checkpointRecord(value, c)) };
}

/** How long the walk leaves the checkpoint template out of its request after a participant refused it (the package that has it is not vetted there): then it asks again. */
const CHECKPOINTS_RETRY_MS = 10 * 60_000;
// The participant's codes for a template it cannot resolve: by package name (what the explorer sends) or by package id.
const TEMPLATE_NOT_FOUND_CODES = ["NO_TEMPLATES_FOR_PACKAGE_NAME_AND_QUALIFIED_NAME", "PACKAGE_NAMES_NOT_FOUND", "TEMPLATES_OR_INTERFACES_NOT_FOUND"];

/** One registered token (a `GatewayToken` of the gateway): its contract, which the gateway's receipts and payouts name, the EVM token and the Canton instrument it stands for. */
export interface RegisteredToken { contractId: string; evmToken: string; instrumentAdmin: string; instrumentId: string }
/** One entry of the chain record's registry of EVM contracts (`ZkChain.contracts`): a gateway whose legs Canton reads, or a vault that holds the ERC-20s behind Canton twins. */
export interface RegisteredEntry { address: string; codeHash: string; kind: "gateway" | "vault" }
/** The registry as the chain record holds it, with the gateway party that administers the twins (their instrument's admin). */
export interface ChainRegistry { gatewayParty: string; contracts: RegisteredEntry[]; twins: PinnedTwinEntry[] }
/** One twin the chain record pins (`ZkChain.twins`): the ERC-20 (0x and 40 hex digits) and the decimals its twin is minted with on Canton. The rules' contract id is not kept. */
export interface PinnedTwinEntry { token: string; decimals: number }

/** The most chain records one registry read takes: the gateway party sees one record per chain it serves. */
const REGISTRY_LIMIT = 50;
const custodyFail = (what: string): never => { throw new LedgerError(`the gateway's custody cannot be read: ${what}`); };
const SCALE = 10;
/** A Daml Numeric(10) as the JSON API writes it, in base units. A negative amount, an exponent or more than 10 decimals is not one. */
function baseUnits(amount: unknown): bigint {
  const m = typeof amount === "string" ? /^(\d+)(?:\.(\d{1,10}))?$/.exec(amount) : null;
  if (!m) return custodyFail("a holding's amount is not a decimal of at most 10 places");
  return BigInt(m[1]!) * 10n ** BigInt(SCALE) + BigInt((m[2] ?? "").padEnd(SCALE, "0"));
}
const instrumentOf = (v: unknown, what: string): { admin: string; id: string } => {
  const i = typeof v === "object" && v !== null ? (v as Json) : null;
  if (!i || typeof i.admin !== "string" || i.admin === "" || typeof i.id !== "string" || i.id === "") return custodyFail(`${what} has no instrument`);
  return { admin: i.admin, id: i.id };
};

/**
 * The registered tokens (the gateway's `GatewayToken` contracts), from the active contracts of one party's view at one offset. A token registered twice or an instrument shared by two tokens fails the whole read:
 * a total counted for two tokens is worse than none.
 */
export function registeredFrom(items: unknown[]): RegisteredToken[] {
  const out: RegisteredToken[] = [];
  for (const item of items) {
    const entry = obj(obj(obj(item, "an active contract").contractEntry, "an active contract").JsActiveContract, "an active contract");
    const e = obj(entry.createdEvent, "an active contract"), template = typeof e.templateId === "string" ? e.templateId : "";
    if (!template.endsWith(GATEWAY_TOKEN_SUFFIX)) continue;
    const a = obj(e.createArgument, "a registered token");
    const evm = typeof a.evmToken === "string" ? a.evmToken.replace(/^0x/, "").toLowerCase() : "";
    if (!/^[0-9a-f]{40}$/.test(evm)) custodyFail("a registered token's evmToken is not an address");
    const { admin, id } = instrumentOf(a.instrumentId, "a registered token");
    const contractId = typeof e.contractId === "string" && e.contractId !== "" ? e.contractId : custodyFail("a registered token has no contract id");
    out.push({ contractId, evmToken: "0x" + evm, instrumentAdmin: admin, instrumentId: id });
  }
  const seen = new Set<string>(), instruments = new Set<string>();
  for (const r of out) {
    if (seen.has(r.evmToken)) custodyFail(`token ${r.evmToken} is registered twice`);
    seen.add(r.evmToken);
    const key = JSON.stringify([r.instrumentAdmin, r.instrumentId]);
    if (instruments.has(key)) custodyFail(`instrument ${r.instrumentId} is registered twice, for two tokens`);
    instruments.add(key);
  }
  return out.sort((a, b) => (a.evmToken < b.evmToken ? -1 : 1));
}

/**
 * A change to what the gateway keeps on Canton that one update made: a holding it owns (and the instrument's admin signed) was created; a `Receipt` (a deposit it accepted) or a `Payout` (a withdrawal it owes) was created, each naming its
 * registered token's contract and with no party; an offer of a payout (a transfer instruction of the gateway's that names the payout) was created; or a contract was archived, at the record time `at` (any archived contract of the filtered
 * stream: one that was never kept is a no-op). `offset` is the ledger offset of the update that made the change; the walk always sets it (a page's own offset stands in where it is absent).
 */
export type HoldingChange = { offset?: number } & (
  | { kind: "created"; contractId: string; instrumentAdmin: string; instrumentId: string; amount: bigint }
  | { kind: "receipt"; contractId: string; gatewayToken: string; depositId: string; recipient: string; amount: bigint; createdAt: string }
  | { kind: "held"; contractId: string; gatewayToken: string; depositId: string; recipient: string; destination: string | null; amount: bigint; createdAt: string }
  | { kind: "payout"; contractId: string; gatewayToken: string; payoutId: string; amount: bigint; createdAt: string }
  | { kind: "offer"; contractId: string; payoutId: string; executeBefore: string }
  | { kind: "archived"; contractId: string; at: string });

const DECIMAL = "(?:0|[1-9][0-9]*)";
const ROUTE_LABEL = new RegExp(`^r1:(${DECIMAL}):0x([0-9a-f]{40}):(${DECIMAL}):(${DECIMAL})$`), HOLDER_LABEL = new RegExp(`^h1:0x([0-9a-f]{40}):(${DECIMAL})$`);
/**
 * Where a held deposit is going, from its label (the label is not kept, only this address): a route label `r1:<network>:0x<address>:<most fee>:<nonce>` (a plain address memo is held for the router with its user's address only here)
 * names that address, and a holder label `h1:0x<holder>:<nonce>` the holder, each as 40 lowercase hex digits. The router reads the numbers as 32, 256 and 64 bits and a label with one that does not fit is not a route, and an all-zero route address is no destination. Anything else, however near,
 * is null: the destination is never guessed.
 */
export function destinationOf(label: unknown): string | null {
  if (typeof label !== "string") return null;
  const route = ROUTE_LABEL.exec(label);
  if (route) return BigInt(route[1]!) < 2n ** 32n && BigInt(route[3]!) < 2n ** 256n && BigInt(route[4]!) < 2n ** 64n && !/^0+$/.test(route[2]!) ? route[2]! : null;
  const holder = HOLDER_LABEL.exec(label);
  return holder && BigInt(holder[2]!) < 2n ** 64n ? holder[1]! : null;
}

const need = (v: unknown, what: string): string => (typeof v === "string" && v !== "" ? v : custodyFail(`${what} is missing`));
const hexOf = (v: unknown, digits: number, what: string): string => (typeof v === "string" && new RegExp(`^[0-9a-f]{${digits}}$`).test(v) ? v : custodyFail(`${what} is not ${digits} hex digits`));

/**
 * What one item of the `/v2/updates` answer (ACS delta, the Holding interface's views, the gateway's receipts and payouts, and its transfer instructions) did to what the gateway keeps. A holding counts only where the gateway owns it (the view may show others it is a
 * stakeholder of; a locked holding counts, as a lock does not move the coin) and the instrument's admin signed it, so a template of someone else's cannot claim the registry; a receipt or a payout counts only where the gateway signed it. A holding with no readable
 * view, an amount that is not a decimal or a receipt or payout that is not what its contract says fails the walk: a total that might be short is worse than none. No owner, sender or paid party is kept.
 */
export function holdingsIn(item: unknown, party: string): { offset: number; changes: HoldingChange[] } {
  const [kind, body] = Object.entries(obj(obj(item, "an update").update, "an update"))[0] ?? fail("an empty update");
  const value = obj(obj(body, "an update").value, "an update");
  const offset = value.offset;
  if (typeof offset !== "number") fail("an update with no offset");
  const changes: HoldingChange[] = [];
  if (kind !== "Transaction") return { offset: offset as number, changes };
  for (const ev of (Array.isArray(value.events) ? value.events : fail("a transaction with no events")) as unknown[]) {
    const o = obj(ev, "an event");
    if (o.ArchivedEvent !== undefined) {
      const contractId = obj(o.ArchivedEvent, "an event").contractId;
      changes.push({ kind: "archived", contractId: typeof contractId === "string" && contractId !== "" ? contractId : fail("an event with no contract id"), at: need(value.recordTime, "a transaction's record time") });
    }
    if (o.CreatedEvent === undefined) continue;
    const e = obj(o.CreatedEvent, "an event");
    const template = typeof e.templateId === "string" ? e.templateId : "";
    if ((template.endsWith(RECEIPT_SUFFIX) || template.endsWith(HELD_SUFFIX) || template.endsWith(PAYOUT_SUFFIX)) && (Array.isArray(e.signatories) ? e.signatories : []).includes(party)) {
      const a = obj(e.createArgument, "a receipt, a held deposit or a payout"), common = { contractId: need(e.contractId, "an event's contract id"), gatewayToken: need(a.gatewayToken, "a receipt's token"), amount: baseUnits(a.amount), createdAt: need(e.createdAt, "an event's time") };
      if (template.endsWith(RECEIPT_SUFFIX)) changes.push({ kind: "receipt", ...common, depositId: hexOf(a.depositId, 64, "a receipt's deposit id"), recipient: hexOf(a.recipient, 40, "a receipt's recipient") });
      else if (template.endsWith(HELD_SUFFIX)) changes.push({ kind: "held", ...common, depositId: hexOf(a.depositId, 64, "a held deposit's deposit id"), recipient: hexOf(a.recipient, 40, "a held deposit's recipient"), destination: destinationOf(a.label) });
      else changes.push({ kind: "payout", ...common, payoutId: hexOf(a.payoutId, 64, "a payout's id") });
      continue;
    }
    for (const v of Array.isArray(e.interfaceViews) ? (e.interfaceViews as Json[]) : []) {
      if (typeof v.interfaceId === "string" && v.interfaceId.endsWith(INSTRUCTION_SUFFIX)) {
        // An offer of a payout: a transfer of the gateway's whose meta names the payout. Any other instruction is not read.
        const t = (v.viewValue as Json | undefined)?.transfer as Json | undefined, named = ((t?.meta as Json | undefined)?.values as Json | undefined)?.[WITHDRAWAL_KEY];
        if (t?.sender === party && typeof named === "string" && /^[0-9a-f]{64}$/.test(named)) changes.push({ kind: "offer", contractId: need(e.contractId, "an event's contract id"), payoutId: named, executeBefore: need(t.executeBefore, "an offer's time limit") });
        continue;
      }
      if (typeof v.interfaceId !== "string" || !v.interfaceId.endsWith(HOLDING_SUFFIX)) continue;
      const status = (v.viewStatus as Json | undefined)?.code ?? 0;
      if (status !== 0 || typeof v.viewValue !== "object" || v.viewValue === null) custodyFail("a holding has no readable view");
      const view = v.viewValue as Json;
      if (view.owner !== party) continue;
      const instrument = instrumentOf(view.instrumentId, "a holding");
      if (!(Array.isArray(e.signatories) ? e.signatories : []).includes(instrument.admin)) continue;
      const contractId = typeof e.contractId === "string" && e.contractId !== "" ? e.contractId : fail("an event with no contract id");
      changes.push({ kind: "created", contractId, instrumentAdmin: instrument.admin, instrumentId: instrument.id, amount: baseUnits(view.amount) });
    }
  }
  return { offset: offset as number, changes: changes.map((c) => ({ ...c, offset: offset as number })) };
}

/**
 * The registry of EVM contracts in the chain record (`ZkChain.contracts`, an optional list: absent or null is an empty registry, as on a chain made before package 0.5.0), from the active contracts
 * of the gateway's view. The chain record of `chainId` is the one the explorer follows; one chain with two active records, an address that is not 40 hex digits, a code hash that is not 64 or a kind
 * that is neither Gateway nor Vault fails the read, because a registry that might be wrong is worse than none. No record of the chain is a null, not an empty registry.
 */
export function registryFrom(items: unknown[], chainId: number): ChainRegistry | null {
  let found: ChainRegistry | null = null;
  for (const item of items) {
    const e = obj(obj(obj(item, "an active contract").contractEntry, "an active contract").JsActiveContract, "an active contract");
    const created = obj(e.createdEvent, "an active contract");
    if (typeof created.templateId !== "string" || !created.templateId.endsWith(ZK_CHAIN_SUFFIX)) continue;
    const a = obj(created.createArgument, "the chain record");
    if (Number(a.chainId) !== chainId) continue;
    if (found) custodyFail(`the chain ${chainId} has two active chain records`);
    if (typeof a.gateway !== "string" || a.gateway === "") custodyFail("the chain record has no gateway party");
    const list = a.contracts === undefined || a.contracts === null ? [] : Array.isArray(a.contracts) ? a.contracts : custodyFail("the chain record's contracts are not a list");
    const seen = new Set<string>();
    const pinned = a.twins === undefined || a.twins === null ? [] : Array.isArray(a.twins) ? a.twins : custodyFail("the chain record's twins are not a list");
    const pinnedSeen = new Set<string>();
    const twins = pinned.map((v): PinnedTwinEntry => {
      const t = obj(v, "a pinned twin");
      const token = typeof t.twinToken === "string" ? t.twinToken.replace(/^0x/, "") : "", decimals = Number(t.twinDecimals);
      if (!/^[0-9a-f]{40}$/.test(token)) custodyFail("a pinned twin's token is not 40 lowercase hex digits");
      if (!Number.isInteger(decimals) || decimals < 0 || decimals > 36) custodyFail("a pinned twin's decimals are not a whole number from 0 to 36");
      if (pinnedSeen.has(token)) custodyFail(`the twin ${token} is pinned twice`);
      pinnedSeen.add(token);
      return { token: "0x" + token, decimals };
    }).sort((x, y) => (x.token < y.token ? -1 : 1));
    found = { gatewayParty: a.gateway as string, twins, contracts: list.map((v): RegisteredEntry => {
      const c = obj(v, "a registered contract");
      const address = typeof c.contractAddress === "string" ? c.contractAddress.replace(/^0x/, "") : "", codeHash = typeof c.contractCodeHash === "string" ? c.contractCodeHash.replace(/^0x/, "") : "";
      if (!/^[0-9a-f]{40}$/.test(address)) custodyFail("a registered contract's address is not 40 lowercase hex digits");
      if (!/^[0-9a-f]{64}$/.test(codeHash)) custodyFail("a registered contract's code hash is not 64 lowercase hex digits");
      if (c.contractKind !== "Gateway" && c.contractKind !== "Vault") custodyFail("a registered contract is neither a Gateway nor a Vault");
      if (seen.has(address)) custodyFail(`the contract ${address} is registered twice`);
      seen.add(address);
      return { address: "0x" + address, codeHash: "0x" + codeHash, kind: c.contractKind === "Gateway" ? "gateway" : "vault" };
    }).sort((x, y) => (x.address < y.address ? -1 : 1)) };
  }
  return found;
}

/**
 * What the gateway party's read of one Canton update shows of the Canton side of a swap. Of a venue's trade only what the EVM side knows is kept (the payment's id,
 * token, payee and amount, the claim it leaves and the EVM address of the claim's buyer); the venue and the seller are Canton parties and are read and dropped here.
 */
export interface VenueTradeFact { payId: string; claimId: string; token: string; payee: string; recipient: string; amount: bigint; gatewayToken: string }
/** A claim a settled trade left, redeemed once by the deposit line of `claimId`. The amount is in base units of 10 decimals (a Canton amount's own). */
export interface FundedClaimFact { claimId: string; recipient: string; amount: bigint; gatewayToken: string }
/** A registered token's contract: which EVM token it is and which instrument it wraps. */
export interface GatewayTokenFact { contractId: string; evmToken: string; instrumentAdmin: string; instrumentId: string }
export interface VenueUpdate { updateId: string; offset: number; tokens: GatewayTokenFact[]; trades: VenueTradeFact[]; claims: FundedClaimFact[] }

const venueFail = (what: string): never => { throw new LedgerError(`the gateway's venue trades cannot be read: ${what}`); };
const hexField = (a: Json, name: string, digits: number, what: string): string => {
  const v = typeof a[name] === "string" ? (a[name] as string).replace(/^0x/, "").toLowerCase() : "";
  return new RegExp(`^[0-9a-f]{${digits}}$`).test(v) ? v : venueFail(`${what} has a ${name} that is not ${digits} hex digits`);
};
const cidField = (a: Json, what: string): string => (typeof a.gatewayToken === "string" && a.gatewayToken !== "" ? a.gatewayToken : venueFail(`${what} names no registered token`));

/** The chain a contract is for, as a number: Canton writes an Int as a string. */
const chainOfContract = (a: Json, what: string): number => {
  const v = typeof a.chainId === "string" && /^\d+$/.test(a.chainId) ? Number(a.chainId) : a.chainId;
  return typeof v === "number" && Number.isSafeInteger(v) ? v : venueFail(`${what} has a chainId that is not a whole number`);
};

/**
 * The GatewayToken, VenueTrade and FundedClaim contracts of chain `chainId` that one update created, as the gateway party sees them: the party sees the contracts of every chain it
 * serves, and only this chain's are the explorer's. Other contracts and archived events are not read, and no party is kept.
 */
export function venueIn(item: unknown, chainId: number): { offset: number; update: VenueUpdate | null } {
  const [kind, body] = Object.entries(obj(obj(item, "an update").update, "an update"))[0] ?? fail("an empty update");
  const value = obj(obj(body, "an update").value, "an update");
  const offset = value.offset;
  if (typeof offset !== "number") fail("an update with no offset");
  if (kind !== "Transaction") return { offset: offset as number, update: null };
  const updateId = typeof value.updateId === "string" && value.updateId !== "" ? value.updateId : fail("an update with no id");
  const events = Array.isArray(value.events) ? value.events : fail("a transaction with no events");
  const update: VenueUpdate = { updateId, offset: offset as number, tokens: [], trades: [], claims: [] };
  for (const e of events as unknown[]) {
    const created = obj(e, "an event").CreatedEvent;
    if (created === undefined) continue;
    const c = obj(created, "an event"), template = typeof c.templateId === "string" ? c.templateId : "";
    if (!template.endsWith(GATEWAY_TOKEN_SUFFIX) && !template.endsWith(VENUE_TRADE_SUFFIX) && !template.endsWith(FUNDED_CLAIM_SUFFIX)) continue;
    const contractId = typeof c.contractId === "string" && c.contractId !== "" ? c.contractId : fail("an event with no contract id");
    const a = obj(c.createArgument, "a createArgument");
    if (chainOfContract(a, template.endsWith(GATEWAY_TOKEN_SUFFIX) ? "a registered token" : template.endsWith(VENUE_TRADE_SUFFIX) ? "a venue trade" : "a funded claim") !== chainId) continue;
    if (template.endsWith(GATEWAY_TOKEN_SUFFIX)) {
      const { admin, id } = instrumentOf(a.instrumentId, "a registered token");
      update.tokens.push({ contractId, evmToken: "0x" + hexField(a, "evmToken", 40, "a registered token"), instrumentAdmin: admin, instrumentId: id });
    } else if (template.endsWith(VENUE_TRADE_SUFFIX)) {
      // The venue and the sender are named in the argument and are not read.
      update.trades.push({
        payId: hexField(a, "payId", 64, "a venue trade"), claimId: hexField(a, "claimId", 64, "a venue trade"), token: "0x" + hexField(a, "token", 40, "a venue trade"),
        payee: "0x" + hexField(a, "payee", 40, "a venue trade"), recipient: "0x" + hexField(a, "recipient", 40, "a venue trade"),
        amount: BigInt("0x" + hexField(a, "amount", 64, "a venue trade")), gatewayToken: cidField(a, "a venue trade"),
      });
    } else {
      update.claims.push({ claimId: hexField(a, "claimId", 64, "a funded claim"), recipient: "0x" + hexField(a, "recipient", 40, "a funded claim"), amount: baseUnits(a.amount), gatewayToken: cidField(a, "a funded claim") });
    }
  }
  return { offset: offset as number, update: update.tokens.length + update.trades.length + update.claims.length > 0 ? update : null };
}

export function createLedger(url: string, timeoutMs: number, readerParty: string | null, pageSize = 100, tokenFile?: string | null, endpoints: ReadonlySet<string> = READER_ENDPOINTS, heldDeposits = false) {
  async function call(method: "GET" | "POST", path: string, body?: unknown): Promise<unknown> {
    const route = `${method} ${path.split("?")[0]}`;
    if (!endpoints.has(route)) throw new LedgerError(`${route} is not on the list of calls the explorer may make`);
    const headers: Record<string, string> = { "content-type": "application/json" };
    if (tokenFile) headers.authorization = `Bearer ${readLedgerToken(tokenFile)}`;
    try {
      const res = await fetch(url + path, {
        method, headers, body: body === undefined ? undefined : JSON.stringify(body), signal: AbortSignal.timeout(timeoutMs),
      });
      if (!res.ok) {
        const text = await res.text().catch(() => "");
        throw new LedgerError(`HTTP ${res.status}`, res.status, text.slice(0, 2000));
      }
      return await res.json();
    } catch (e) {
      throw new LedgerError(`${route}: cannot read Canton (${(e as Error).message})`, e instanceof LedgerError ? e.status : undefined, e instanceof LedgerError ? e.body : undefined);
    }
  }

  /** The ledger's newest offset; 0 for a ledger with nothing in it. */
  async function ledgerEnd(): Promise<number> {
    const offset = obj(await call("GET", "/v2/state/ledger-end"), "a ledger end").offset;
    return offset === undefined ? 0 : typeof offset === "number" ? offset : fail("a ledger end");
  }

  const updatesRequest = (party: string, begin: number, end: number, checkpoints: boolean) => ({
    beginExclusive: begin, endInclusive: end,
    updateFormat: { includeTransactions: {
      eventFormat: { filtersByParty: { [party]: { cumulative: [BLOCK_RECORD_TEMPLATE, ...(checkpoints ? [CHECKPOINT_RECORD_TEMPLATE] : [])].map((templateId) => ({ identifierFilter: { TemplateFilter: { value: { templateId, includeCreatedEventBlob: false } } } })) } }, verbose: false },
      transactionShape: "TRANSACTION_SHAPE_ACS_DELTA",
    } },
  });

  /** The participant's own id, as it reports it. Offsets are local to one participant, so every stored offset says whose it is. */
  async function participantId(): Promise<string> {
    const id = obj(await call("GET", "/v2/parties/participant-id"), "a participant id").participantId;
    return typeof id === "string" && id !== "" ? id : fail("a participant id");
  }

  /**
   * The block records Canton committed after offset `after`, up to and including `upTo` (a ledger end read first), oldest first, one page of
   * the walk at a time: a caller that indexes each page before it asks for the next keeps its memory to one page, and a read that fails
   * on a later page does not take back what the earlier pages gave.
   *
   * The walk also reads the checkpoint records that come with the pages and hands each page's to `onCheckpoints`, before the page's block records are given (so that the cursor,
   * which moves with the block records, cannot pass a checkpoint that was not handed over); a page of checkpoints alone gives no block page. Without `onCheckpoints` they are dropped.
   */
  async function* recordPages(after: number, upTo: number, onCheckpoints?: (rows: CheckpointRecord[]) => Promise<void>): AsyncGenerator<BlockRecord[]> {
    if (!readerParty) throw new LedgerError("READER_PARTY is not set: the explorer reads Canton as the reader party only");
    // The gateway's client shares the updates call but never reads the block records: those are the reader's.
    if (endpoints === CUSTODY_ENDPOINTS) throw new LedgerError("the block records are read with the reader's client, not the gateway's");
    for (let begin = after; begin < upTo; ) {
      const items = await updates(begin, upTo);
      if (!Array.isArray(items)) return fail("an answer that is not a list");
      let last = begin;
      const page: BlockRecord[] = [];
      const checkpoints: CheckpointRecord[] = [];
      for (const item of items) {
        const r = recordsIn(item);
        last = Math.max(last, r.offset);
        page.push(...r.records);
        checkpoints.push(...r.checkpoints);
      }
      // Only an empty answer ends the walk: Canton may cap `limit` below ours, or close a list early, so a short page proves nothing.
      if (items.length === 0) break;
      if (last <= begin) throw new LedgerError("Canton's updates did not move forward");
      begin = last;
      if (checkpoints.length > 0) await onCheckpoints?.(checkpoints);
      if (page.length > 0) yield page;
    }
  }

  /**
   * The reader's updates after `begin`. A participant that has not vetted the package with the checkpoint template refuses a request that names it with its not-found code for the template: the walk
   * then reads without it for a while. Any other failure, whatever its status, stops the walk: a pause that read on without the template would let the cursor pass a checkpoint record for good.
   */
  let noCheckpointsUntil = 0, leftOut = false;
  async function updates(begin: number, upTo: number): Promise<unknown> {
    const party = readerParty as string, path = `/v2/updates?limit=${pageSize}`;
    if (Date.now() < noCheckpointsUntil) return call("POST", path, updatesRequest(party, begin, upTo, false));
    try {
      const withCheckpoints = await call("POST", path, updatesRequest(party, begin, upTo, true));
      leftOut = false;
      return withCheckpoints;
    } catch (e) {
      if (!(e instanceof LedgerError) || !TEMPLATE_NOT_FOUND_CODES.some((code) => (e.body ?? "").includes(code))) throw e;
      const without = await call("POST", path, updatesRequest(party, begin, upTo, false));
      noCheckpointsUntil = Date.now() + CHECKPOINTS_RETRY_MS;
      if (!leftOut) console.warn("the participant has not vetted the checkpoint template (Daml before 0.9.0): reading the block records without it, and asking again every 10 minutes");
      leftOut = true;
      return without;
    }
  }

  /** The whole walk of `recordPages`, in one list (for a short range; the indexer reads page by page). */
  async function records(after: number, upTo: number): Promise<BlockRecord[]> {
    const out: BlockRecord[] = [];
    for await (const page of recordPages(after, upTo)) out.push(...page);
    return out;
  }

  /**
   * The chain record's registry at `offset`, in a request of its own (the chain record only, a handful of contracts at most), so that the holdings, which grow with every user, can neither cut it
   * short nor make it fail: the registry must be read for the gateways and vaults it names to be seen at all.
   */
  async function chainRegistry(chainId: number, offset: number): Promise<ChainRegistry | null> {
    if (!readerParty) throw new LedgerError("the gateway party is not set: the custody read is for the gateway party only");
    const items = await call("POST", `/v2/state/active-contracts?limit=${REGISTRY_LIMIT}`, {
      eventFormat: { filtersByParty: { [readerParty]: { cumulative: [{ identifierFilter: { TemplateFilter: { value: { templateId: ZK_CHAIN_TEMPLATE, includeCreatedEventBlob: false } } } }] } }, verbose: false },
      activeAtOffset: offset,
    });
    if (!Array.isArray(items)) return fail("an answer that is not a list");
    if (items.length >= REGISTRY_LIMIT) throw new LedgerError(`the chain record's registry cannot be read: Canton sent ${items.length} chain records, the limit asked`);
    return registryFrom(items, chainId);
  }

  /**
   * The gateway's registered tokens, read as the gateway at `offset` (the caller's choice, so that it can set the answer against the EVM at the block that offset records). One request, filtered to the
   * GatewayToken template: a handful of contracts, however many holdings there are. `limit` is asked of Canton and must be at or below the participant's list maximum: a list as long as the limit may have
   * been cut, so it is refused.
   */
  async function gatewayTokens(limit: number, offset: number): Promise<RegisteredToken[]> {
    if (!readerParty) throw new LedgerError("the gateway party is not set: the custody read is for the gateway party only");
    const items = await call("POST", `/v2/state/active-contracts?limit=${limit}`, {
      eventFormat: { filtersByParty: { [readerParty]: { cumulative: [{ identifierFilter: { TemplateFilter: { value: { templateId: GATEWAY_TOKEN_TEMPLATE, includeCreatedEventBlob: false } } } }] } }, verbose: false },
      activeAtOffset: offset,
    });
    if (!Array.isArray(items)) return fail("an answer that is not a list");
    if (items.length >= limit) throw new LedgerError(`the gateway's registered tokens cannot be read: Canton sent ${items.length} contracts, the limit asked, so the list may be cut short (CUSTODY_LIMIT must stay at or below the participant's list maximum, and above the number of registered tokens)`);
    return registeredFrom(items);
  }

  /**
   * The changes to what the gateway keeps that Canton committed after offset `after`, up to and including `upTo`, oldest first, one page of the walk at a time (like `recordPages`): the Holding and TransferInstruction interfaces'
   * views, and the Receipt and Payout templates (and HeldDeposit, only with `heldDeposits`: a participant that has not vetted Daml 0.8.0 refuses a request that names it), as the gateway, in the ACS delta. The holdings are read by walking the updates and not as one list of the active contracts, so that no number of holdings (the gateway sees the twin holdings of every
   * user too) can cut or fail the read. `offset` of a page is how far the walk has got.
   */
  async function* holdingPages(after: number, upTo: number): AsyncGenerator<{ changes: HoldingChange[]; offset: number }> {
    if (!readerParty) throw new LedgerError("the gateway party is not set: the custody read is for the gateway party only");
    for (let begin = after; begin < upTo; ) {
      const items = await call("POST", `/v2/updates?limit=${pageSize}`, {
        beginExclusive: begin, endInclusive: upTo,
        updateFormat: { includeTransactions: {
          eventFormat: { filtersByParty: { [readerParty]: { cumulative: [
            ...[HOLDING_INTERFACE, INSTRUCTION_INTERFACE].map((interfaceId) => ({ identifierFilter: { InterfaceFilter: { value: { interfaceId, includeInterfaceView: true, includeCreatedEventBlob: false } } } })),
            ...[RECEIPT_TEMPLATE, PAYOUT_TEMPLATE, ...(heldDeposits ? [HELD_TEMPLATE] : [])].map((templateId) => ({ identifierFilter: { TemplateFilter: { value: { templateId, includeCreatedEventBlob: false } } } })),
          ] } }, verbose: false },
          transactionShape: "TRANSACTION_SHAPE_ACS_DELTA",
        } },
      });
      if (!Array.isArray(items)) return fail("an answer that is not a list");
      // Only an empty answer ends the walk, as for the block records.
      if (items.length === 0) break;
      let last = begin;
      const changes: HoldingChange[] = [];
      for (const item of items) {
        const r = holdingsIn(item, readerParty);
        last = Math.max(last, r.offset);
        changes.push(...r.changes);
      }
      if (last <= begin) throw new LedgerError("Canton's updates did not move forward");
      begin = last;
      yield { changes, offset: last };
    }
  }

  /**
   * The Canton side of the swaps, as the gateway sees it: the registered tokens, the venue trades and the funded claims that Canton committed after offset `after`, up to
   * and including `upTo`, for chain `chainId`, oldest first, one page of the walk at a time (like `recordPages`). The call is filtered to those three templates; a trade's venue and seller are never read.
   * `offset` of a page is how far the walk has got.
   */
  async function* venuePages(after: number, upTo: number, chainId: number): AsyncGenerator<{ updates: VenueUpdate[]; offset: number }> {
    if (!readerParty) throw new LedgerError("the gateway party is not set: the venue read is for the gateway party only");
    const filter = (templateId: string) => ({ identifierFilter: { TemplateFilter: { value: { templateId, includeCreatedEventBlob: false } } } });
    for (let begin = after; begin < upTo; ) {
      const items = await call("POST", `/v2/updates?limit=${pageSize}`, {
        beginExclusive: begin, endInclusive: upTo,
        updateFormat: { includeTransactions: {
          eventFormat: { filtersByParty: { [readerParty]: { cumulative: [filter(GATEWAY_TOKEN_TEMPLATE), filter(VENUE_TRADE_TEMPLATE), filter(FUNDED_CLAIM_TEMPLATE)] } }, verbose: false },
          transactionShape: "TRANSACTION_SHAPE_ACS_DELTA",
        } },
      });
      if (!Array.isArray(items)) return fail("an answer that is not a list");
      // Only an empty answer ends the walk, as for the block records.
      if (items.length === 0) break;
      let last = begin;
      const updates: VenueUpdate[] = [];
      for (const item of items) {
        const r = venueIn(item, chainId);
        last = Math.max(last, r.offset);
        if (r.update) updates.push(r.update);
      }
      if (last <= begin) throw new LedgerError("Canton's updates did not move forward");
      begin = last;
      yield { updates, offset: last };
    }
  }

  return { call, ledgerEnd, records, recordPages, participantId, gatewayTokens, holdingPages, chainRegistry, venuePages, heldDeposits };
}

export type Ledger = ReturnType<typeof createLedger>;
