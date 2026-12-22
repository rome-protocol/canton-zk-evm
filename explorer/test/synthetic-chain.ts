/**
 * A made-up chain for the indexer's tests: blocks of any size with valid hashes, transaction lists, receipts and proofs, served through a
 * fake of reth's final reads and a fake of the Ledger API. Nothing here is a real transaction; every hash and every link is checked the way
 * the indexer checks a real one, so the checks can be broken one at a time.
 */
import { createHash } from "node:crypto";
import { encodeAbiParameters, keccak256, serializeTransaction } from "viem";
import type { Pins } from "../server/config.ts";
import type { BlockRecord, CheckpointRecord, Ledger } from "../server/ledger.ts";
import { LEG_TOPIC } from "../server/indexer/legs.ts";
import { RethError } from "../server/reth.ts";
import { readFileSync } from "node:fs";
import { anchors, decodeFrameTx, encodeFrameTx, frameTxFromJson, txHash as frameTxHash } from "../server/frame-tx.ts";
import { SENDER as RESULTS_SENDER, WB_STATUSES, wbFrames } from "./frame-results.ts";
import { answerOfCall, type FinalBlock, type FinalReads, type FinalReceipt, type FinalTx, type TraceFrame, type TxTrace } from "../server/indexer/reads.ts";

export const GATEWAY = "0x" + "9a".repeat(20);
const PIN_VK = "0x" + "a1".repeat(32), PIN_ROOT = "0x" + "b2".repeat(32);
export const PINS: Pins = { programVK: PIN_VK, rootC: PIN_ROOT, file: "test-pins.txt", keys: [{ fromBlock: 0, programVK: PIN_VK, rootC: PIN_ROOT, zisk: "1.3.1", kind: "plonk" }], foldKeys: [] };
export const GENESIS_HASH = "0x" + "00".repeat(31) + "01";
export const PARTICIPANT = "PAR::participant::1220" + "aa".repeat(32);
export const OPERATOR = "operator::1220" + "cd".repeat(32);
export const CONFIRMER = "confirmer::1220" + "ef".repeat(32);
export const CHAIN_ID = 770101;
const TRANSFER_TOPIC = keccak256(new TextEncoder().encode("Transfer(address,address,uint256)"));
const hex = (n: number, bytes = 20) => "0x" + n.toString(16).padStart(bytes * 2, "0");

export interface BlockShape {
  /** How many transactions. They cycle through: a transfer, an ERC-20 transfer, a contract creation, a call with many logs, a failed call. */
  txs: number;
  /** The gateway records a Leg of this kind (1 to 3) in the first transaction. */
  leg?: number;
  /** The id of that Leg (32 bytes of 0x01 when absent). */
  legId?: string;
  /** The token, the account and the amount of that Leg (an address at 0xd000, one at 0xa11ce and 42 when absent). */
  legToken?: string;
  legAccount?: string;
  legAmount?: bigint;
  /** Legs that other contracts (a registered gateway) record in the first transaction, after the first gateway's: each is a `Leg` log of `gateway`. */
  extra?: { gateway: string; kind: number; id: string; token: string; account: string; amount: bigint; party?: string }[];
  /** Other logs of the first transaction, after the legs (a vault's `Released` event). */
  extraLogs?: { address: string; topics: string[]; data?: string }[];
  /** The sender of every `hotEvery`th transaction (an address with a long history: the load test's one address with a million). */
  hot?: string;
  /** Every how many transactions the hot address sends one: 10 when absent. */
  hotEvery?: number;
  /** The block header's gas limit (30,000,000 when absent) and gas used (the receipts' sum when absent). */
  gasLimit?: number;
  gasUsed?: number;
  /** When the block's record became readable, as an ISO time. Fixed by the block's number when absent; a load test gives the time of the writing. */
  at?: string;
  /** This many type 0x06 (frame) transactions after the others: the EIP's first hash vector with this block's number as its nonce (a hash of its own in every block), a sender of 0x1111…, no `to`, no input. Each has a receipt with a payer and one status per frame. */
  frameTxs?: number;
  /** The crate's other frame transactions, after the plain ones: `proofs` (proof frames, the payer another account), `batch` (an atomic batch) and `skipped` (the batch's second frame failed, so its third has status 2: statuses [1, 0, 2]) and `results` (test/frame-results.ts: five frames, the fourth failed, statuses [1, 1, 1, 0, 1]). The ML-DSA ones are the crate's claims vectors, each from a sender of its own: `claim65` and `claim87` (a valid proof frame to 0x7713 and to 0x7714, sender 0x1111… and 0x2222…), `claim65-failed` (the same as `claim65` from 0x4444…, every frame failed) `claim65-contract` (a proof frame to a contract, not a verifier, from 0x3333…) and `claim65-explicit` (a valid proof frame over an explicit message, not the transaction's own hash, from 0x5555…). Each takes the block's number as its nonce. */
  frameVariants?: ("proofs" | "batch" | "skipped" | "results" | "claim65" | "claim87" | "claim65-failed" | "claim65-contract" | "claim65-explicit")[];
  /** The block is proven with the STARK: its record names the proof by the SHA-256 that this block's number makes, and holds no proof bytes. */
  stark?: boolean;
}

/** The leg hash of README.md's formula, written out here on its own so that a mistake in the indexer's copy shows up as a failing test. */
export function expectedLegHash(kind: number, id: string, token: string, account: string, amount: bigint, party: string): string {
  const words = [("0x" + "00".repeat(32)), hex(kind, 32), id, hex(0, 12) + token.slice(2), hex(0, 12) + account.slice(2), hex(Number(amount), 32), keccak256(new TextEncoder().encode(party))];
  return keccak256(("0x" + words.map((w) => w.slice(2)).join("")) as `0x${string}`);
}

export interface SyntheticBlock {
  block: FinalBlock;
  receipts: FinalReceipt[];
  traces: TxTrace[];
  record: BlockRecord;
  legsHash: string | null;
}

function proofHex(blockHash: string, pins: Pins): string {
  const b = Buffer.alloc(1344);
  Buffer.from(pins.programVK.slice(2), "hex").copy(b, 768);
  Buffer.from(pins.rootC.slice(2), "hex").copy(b, 800);
  const words = Buffer.alloc(256);
  words[0] = 0x20;
  Buffer.from(blockHash.slice(2), "hex").copy(words, 1);
  for (let slot = 0; slot < 64; slot++) words.copy(b, 832 + slot * 8, slot * 4, slot * 4 + 4);
  return b.toString("hex");
}

/** The SHA-256 a made-up STARK block names: of its number and instance, so every block has its own. */
export const starkSha = (number: number, instance: number): string => createHash("sha256").update(`stark ${number} ${instance}`).digest("hex");

/** The RLP list of the transactions, a typed one as a byte string, as a block record holds it. */
function txList(serialized: string[]): string {
  const head = (base: number, n: number) =>
    n < 56 ? Buffer.from([base + n]) : n < 256 ? Buffer.from([base + 55 + 1, n]) : n < 65536 ? Buffer.from([base + 55 + 2, n >> 8, n & 255]) : Buffer.from([base + 55 + 3, n >> 16, (n >> 8) & 255, n & 255]);
  const items = serialized.map((s) => {
    const b = Buffer.from(s.slice(2), "hex");
    return Buffer.concat([head(0x80, b.length), b]);
  });
  const body = Buffer.concat(items);
  return body.length === 0 ? "" : Buffer.concat([head(0xc0, body.length), body]).toString("hex");
}

/**
 * The signature's `r`, which is what tells the same transaction in two blocks apart. A byte repeated, taken from the block number modulo 250, as it always was
 * (the hashes of the first 250 blocks do not change); from block 250 on, the last four bytes also carry the number divided by 250, so that no two blocks of any length of chain make the same hash.
 */
function signatureR(number: number): `0x${string}` {
  const byte = (number % 250 + 1).toString(16).padStart(2, "0"), round = Math.floor(number / 250);
  return `0x${byte.repeat(round === 0 ? 32 : 28)}${round === 0 ? "" : round.toString(16).padStart(8, "0")}`;
}

/** `instance` tells two chains from the same genesis apart: a reset of the network gives the same genesis, chain id and pins, and different blocks. */
export function makeBlock(number: number, parentHash: string, shape: BlockShape, pins: Pins = PINS, instance = 0): SyntheticBlock {
  const txs: FinalTx[] = [], receipts: FinalReceipt[] = [], traces: TxTrace[] = [], serialized: string[] = [];
  let cumulative = 0;
  const senderOf = (k: number) => (shape.hot && k % (shape.hotEvery ?? 10) === 0 ? shape.hot : hex(0xf000 + (k % 53)));
  for (let k = 0; k < shape.txs; k++) {
    const kind = k % 5;
    const to = kind === 2 ? null : hex(0xc000 + (k % 97));
    const input = kind === 1 ? "0xa9059cbb" + "00".repeat(64) : kind === 2 ? "0x6080" + "60".repeat(30) : kind === 3 ? "0x12345678" + "ab".repeat(100) : "0x";
    const ser = serializeTransaction({
      type: "eip1559", chainId: CHAIN_ID, nonce: k, maxFeePerGas: 9n, maxPriorityFeePerGas: 1n, gas: 100000n, to: (to ?? undefined) as `0x${string}` | undefined,
      value: BigInt(k), data: input as `0x${string}`,
    }, { r: signatureR(number), s: ("0x" + "22".repeat(32)) as `0x${string}`, yParity: k % 2 as 0 | 1 });
    const hash = keccak256(ser);
    serialized.push(ser);
    const failed = kind === 4;
    const logs: FinalReceipt["logs"] = [];
    if (kind === 1) logs.push({ address: hex(0xd000), topics: [TRANSFER_TOPIC, "0x" + "00".repeat(12) + "11".repeat(20), "0x" + "00".repeat(12) + "22".repeat(20)], data: "0x" + "00".repeat(31) + "05" });
    if (kind === 3) for (let l = 0; l < 6; l++) logs.push({ address: hex(0xe000 + l), topics: ["0x" + "77".repeat(32)], data: "0x" + "00".repeat(32) });
    if (k === 0 && shape.leg) {
      const data = encodeAbiParameters([{ type: "uint8" }, { type: "bytes32" }, { type: "address" }, { type: "address" }, { type: "uint256" }, { type: "string" }],
        [shape.leg, (shape.legId ?? "0x" + "01".repeat(32)) as `0x${string}`, (shape.legToken ?? hex(0xd000)) as `0x${string}`, (shape.legAccount ?? hex(0xa11ce)) as `0x${string}`, shape.legAmount ?? 42n, "alice::1220" + "ab".repeat(32)]);
      logs.push({ address: GATEWAY, topics: [LEG_TOPIC], data });
    }
    if (k === 0) {
      for (const e of shape.extra ?? []) {
        logs.push({ address: e.gateway, topics: [LEG_TOPIC], data: encodeAbiParameters([{ type: "uint8" }, { type: "bytes32" }, { type: "address" }, { type: "address" }, { type: "uint256" }, { type: "string" }],
          [e.kind, e.id as `0x${string}`, e.token as `0x${string}`, e.account as `0x${string}`, e.amount, e.party ?? ""]) });
      }
    }
    if (k === 0) for (const l of shape.extraLogs ?? []) logs.push({ address: l.address, topics: l.topics, data: l.data ?? "0x" });
    const gasUsed = failed ? 30000 : kind === 3 ? 90000 : 21000 + (kind === 2 ? 50000 : 0);
    cumulative += gasUsed;
    txs.push({ hash, type: 2, from: senderOf(k), to, nonce: k, value: BigInt(k), gas: 100000, gasPrice: null, maxFeePerGas: 9n, maxPriorityFeePerGas: 1n, input, accessList: [], authorizationList: null });
    receipts.push({ transactionHash: hash, status: failed ? 0 : 1, gasUsed, cumulativeGasUsed: cumulative, effectiveGasPrice: 8n, contractAddress: kind === 2 && !failed ? hex(0xcafe00 + k) : null, logs });
    const reason = "0x08c379a0" + encodeAbiParameters([{ type: "string" }], ["not allowed"]).slice(2);
    const sender = senderOf(k);
    const top: TraceFrame = kind === 2
      ? { traceAddress: [], type: "create", callType: "create", from: sender, to: failed ? null : hex(0xcafe00 + k), value: BigInt(k), gas: 100000, gasUsed, input, error: null,
          created: failed ? null : { address: hex(0xcafe00 + k), code: "0x6001600055" } }
      : { traceAddress: [], type: "call", callType: "call", from: sender, to, value: BigInt(k), gas: 100000, gasUsed, input, error: failed ? "Reverted" : null, created: null };
    // A transaction of kind 3 makes three calls that move no value, so none is stored as an internal call.
    const subs: TraceFrame[] = kind === 3 ? [0, 1, 2].map((i) => ({ traceAddress: [i], type: "call", callType: "staticcall", from: to as string, to: hex(0xe000 + i), value: 0n, gas: 5000, gasUsed: 100, input: "0x", error: null, created: null })) : [];
    traces.push({ transactionHash: hash, output: failed ? reason : "0x", calls: 1 + subs.length, error: failed ? "Reverted" : null, frames: [top, ...subs] });
  }
  const vectors = JSON.parse(readFileSync(new URL("./fixtures/frames/eip8141-transaction-hash-vectors.json", import.meta.url), "utf8")) as { name: string; rawTransaction: string }[];
  const crate = JSON.parse(readFileSync(new URL("./fixtures/frames/frames.json", import.meta.url), "utf8")) as { static: { name: string; tx: string }[] };
  const decoded = (hex: string) => decodeFrameTx(Buffer.from(hex.slice(2), "hex"));
  const noProofs = shape.frameTxs || shape.frameVariants?.length ? decoded(vectors[0]!.rawTransaction) : null;
  const OTHER = "0x" + "22".repeat(20);
  const claim = (file: string, name: string, sender: string) => ({ ...decoded((JSON.parse(readFileSync(new URL(`../../guest/frames/vectors/${file}`, import.meta.url), "utf8")) as { claims: { name: string; tx: string }[] }).claims.find((x) => x.name === name)!.tx), sender });
  const all = (n: number, status: number) => Array.from({ length: n }, () => status);
  // The crate's other transactions, each with the receipt that shows what it adds: proof frames paid by another account, an atomic batch, and the same batch with its second frame failed, so its third was skipped (statuses [1, 0, 2]).
  const variants = {
    proofs: { base: () => decoded(vectors.find((v) => v.name === "mixed")!.rawTransaction), payer: OTHER, statuses: (n: number) => Array.from({ length: n }, () => 1) },
    batch: { base: () => decoded(crate.static.find((x) => x.name === "c11-a-batch")!.tx), payer: null, statuses: (n: number) => Array.from({ length: n }, () => 1) },
    skipped: { base: () => decoded(crate.static.find((x) => x.name === "c11-a-batch")!.tx), payer: null, statuses: (n: number) => Array.from({ length: n }, (_, i) => (i === 0 ? 1 : i === 1 ? 0 : 2)) },
    results: { base: () => ({ ...noProofs!, sender: RESULTS_SENDER, frames: wbFrames() }), payer: null, statuses: () => WB_STATUSES },
    claim65: { base: () => claim("claims65.json", "c16-65-valid", "0x" + "11".repeat(20)), payer: null, statuses: (n: number) => all(n, 1) },
    claim87: { base: () => claim("claims87.json", "c16-87-valid", "0x" + "22".repeat(20)), payer: null, statuses: (n: number) => all(n, 1) },
    "claim65-failed": { base: () => claim("claims65.json", "c16-65-valid", "0x" + "44".repeat(20)), payer: null, statuses: (n: number) => all(n, 0) },
    "claim65-contract": { base: () => claim("claims65.json", "c16-65-target-is-a-contract", "0x" + "33".repeat(20)), payer: null, statuses: (n: number) => all(n, 1) },
    "claim65-explicit": { base: () => claim("claims65.json", "c16-65-explicit-message-signed", "0x" + "55".repeat(20)), payer: null, statuses: (n: number) => all(n, 1) },
  };
  const wanted = [...Array.from({ length: shape.frameTxs ?? 0 }, () => "plain" as const), ...(shape.frameVariants ?? [])];
  for (const [f, kind] of wanted.entries()) {
    const spec = kind === "plain" ? { base: () => noProofs!, payer: null, statuses: (n: number) => Array.from({ length: n }, () => 1) } : variants[kind];
    const frameTx = { ...spec.base(), nonce: BigInt(number * 100 + f) };
    const raw = "0x" + Buffer.from(encodeFrameTx(frameTx)).toString("hex");
    const hash = frameTxHash(frameTx);
    serialized.push(raw);
    const gas = Number(anchors(frameTx).maxGas), used = 21000;
    cumulative += used;
    const view = frameTxFromJson({ from: frameTx.sender, nonce: "0x" + frameTx.nonce.toString(16), frames: frameTx.frames.map((x) => ({ mode: x.mode, flags: x.flags, target: x.target, gasLimit: "0x" + x.execLimit.toString(16), stateGasLimit: "0x" + x.stateLimit.toString(16), value: "0x" + x.value.toString(16), data: "0x" + Buffer.from(x.data).toString("hex") })) });
    const statuses = spec.statuses(frameTx.frames.length);
    txs.push({ hash, type: 6, from: view.from, to: null, nonce: view.nonce, value: view.value, gas, gasPrice: null, maxFeePerGas: null, maxPriorityFeePerGas: frameTx.maxPriorityFeePerGas, input: "0x", accessList: null, authorizationList: null });
    receipts.push({ transactionHash: hash, status: statuses.includes(0) ? 0 : 1, gasUsed: used, cumulativeGasUsed: cumulative, effectiveGasPrice: 8n, contractAddress: null, logs: [], payer: spec.payer ?? view.from, frameStatuses: statuses });
    const target = frameTx.frames.find((x) => x.target !== null)?.target ?? view.from;
    traces.push({ transactionHash: hash, output: "0x", calls: 1, error: null, frames: [{ traceAddress: [], type: "call", callType: "call", from: view.from, to: target, value: 0n, gas, gasUsed: used, input: "0x", error: null, created: null }] });
  }
  const legsHash = shape.leg ? expectedLegHash(shape.leg, shape.legId ?? "0x" + "01".repeat(32), shape.legToken ?? hex(0xd000), shape.legAccount ?? hex(0xa11ce), shape.legAmount ?? 42n, "alice::1220" + "ab".repeat(32)) : null;
  const headerHex = number.toString(16).padStart(8, "0") + instance.toString(16).padStart(2, "0") + "f9".repeat(39);
  const hash = keccak256(`0x${headerHex}`);
  const block: FinalBlock = {
    number, hash, parentHash, timestamp: 1_790_000_000 + number * 3, gasLimit: shape.gasLimit ?? 30_000_000, gasUsed: shape.gasUsed ?? cumulative, baseFeePerGas: 7n, miner: hex(0xbeef),
    stateRoot: "0x" + "01".repeat(32), transactionsRoot: "0x" + "02".repeat(32), receiptsRoot: "0x" + "03".repeat(32), extraData: "0x", size: 1000 + shape.txs * 150, transactions: txs,
  };
  const at = shape.at ?? new Date(Date.UTC(2026, 9, 21, 0, 0, 0) + number * 3000).toISOString();
  const record: BlockRecord = {
    updateId: `1220${number.toString(16).padStart(8, "0")}${instance.toString(16).padStart(2, "0")}${"ee".repeat(27)}`, offset: number * 10, recordTime: at, chainId: CHAIN_ID, number, blockHash: hash, parentHash,
    headerHex, txsHex: txList(serialized), proofHex: shape.stark ? "" : proofHex(hash, pins), proofSha256: shape.stark ? starkSha(number, instance) : null, operator: OPERATOR, confirmer: CONFIRMER, synchronizerId: "sync::1220" + "99".repeat(32),
    effectiveAt: at, contractId: "00" + number.toString(16).padStart(8, "0"), template: { packageId: "abc123def456", module: "Zk.Chain", entity: "BlockRecord" },
    signatories: [OPERATOR, CONFIRMER],
  };
  return { block, receipts, traces, record, legsHash };
}

export interface SyntheticChain {
  blocks: SyntheticBlock[];
  /** reth, serving blocks 0 to `rethHead`. */
  reads: FinalReads & { calls: Record<string, number>; rethHead: number; rethFinalized: number | null; /** The code at block 0, by lowercase address; an account not named has none. */ codes: Record<string, string>; storage: Record<string, string>; liveCode: Record<string, string>; callResults: Record<string, string>; /** The coin balance of an account at a block, by "address:block"; else by the address alone, else 0. */ balances: Record<string, bigint> };
  /** The Ledger API, serving the records of blocks 1 to `ledgerHead`. */
  ledger: Ledger & { ledgerHead: number; pageSize: number; failAfterPages: number | null; /** The checkpoint records Canton holds: the walk hands over those in its range before its first page. */ checkpoints: CheckpointRecord[] };
  genesisHash: string;
}

/** A checkpoint record for the window `first` to `last` (at least two blocks), at the ledger offset `offset` (which the walk's range decides on), with the keys and proof a test may change. */
export function makeCheckpoint(first: number, last: number, offset: number, over: Partial<CheckpointRecord> = {}): CheckpointRecord {
  return {
    updateId: `1220${"cc".repeat(30)}${offset.toString(16).padStart(4, "0")}`, offset, recordTime: "2026-12-07T10:00:00.000Z", contractId: `00cp${offset}`, chainId: CHAIN_ID, firstNumber: first, lastNumber: last, count: last - first + 1,
    startHashChain: "0x" + "a1".repeat(32), endHashChain: "0x" + "a2".repeat(32), programVK: "0x" + "31".repeat(32), rootC: "0x" + "32".repeat(32), foldRoot: "0x" + "33".repeat(32), proofHex: "f0".repeat(300), ...over,
  };
}

/** `shapes[i]` is block i + 1. Both `rethHead` and `ledgerHead` are properties a test may move. */
export function makeChain(shapes: BlockShape[], pins: Pins = PINS, instance = 0): SyntheticChain {
  const blocks: SyntheticBlock[] = [];
  let parent = GENESIS_HASH;
  shapes.forEach((s, i) => {
    const b = makeBlock(i + 1, parent, s, pins, instance);
    blocks.push(b);
    parent = b.block.hash;
  });
  const genesis: FinalBlock = {
    number: 0, hash: GENESIS_HASH, parentHash: "0x" + "00".repeat(32), timestamp: 1_790_000_000, gasLimit: 30_000_000, gasUsed: 0, baseFeePerGas: 7n, miner: hex(0xbeef),
    stateRoot: "0x" + "01".repeat(32), transactionsRoot: "0x" + "02".repeat(32), receiptsRoot: "0x" + "03".repeat(32), extraData: "0x", size: 500, transactions: [],
  };
  const calls: Record<string, number> = {};
  const count = (m: string) => { calls[m] = (calls[m] ?? 0) + 1; };
  const reads = {
    calls, rethHead: shapes.length, rethFinalized: null as number | null, codes: {} as Record<string, string>,
    /** Storage words by "address:slot" (the gateway's legs are served for it), the code an account holds after block 0, and eth_call answers by "address:input". */
    storage: {} as Record<string, string>, liveCode: {} as Record<string, string>, callResults: {} as Record<string, string>, balances: {} as Record<string, bigint>,
    block: async (n: number) => { count("block"); return n === 0 ? genesis : n <= reads.rethHead ? (blocks[n - 1]!.block) : null; },
    hashAt: async (n: number) => { count("hashAt"); return n === 0 ? genesis.hash : n <= reads.rethHead ? blocks[n - 1]!.block.hash : null; },
    /** reth's finalized number: `rethFinalized` when a test sets it, else its head. */
    finalized: async () => { count("finalized"); return reads.rethFinalized ?? reads.rethHead; },
    receipts: async (n: number) => { count("receipts"); return n >= 1 && n <= reads.rethHead ? blocks[n - 1]!.receipts : null; },
    traces: async (n: number) => { count("traces"); return n >= 1 && n <= reads.rethHead ? blocks[n - 1]!.traces : null; },
    storageAt: async (a: string, slot: string, n: number) => {
      count("storageAt");
      return reads.storage[`${a}:${slot}`] ?? (a === GATEWAY ? blocks[n - 1]?.legsHash : null) ?? "0x" + "00".repeat(32);
    },
    code: async (a: string, n: number) => { count("code"); return (n >= 1 ? reads.liveCode[a] : undefined) ?? reads.codes[a] ?? "0x"; },
    call: async (to: string, input: string) => {
      count("call");
      const r = reads.callResults[`${to}:${input}`];
      if (r === undefined) throw new RethError("eth_call: reth answered \"execution reverted\"", true);
      return answerOfCall(r); // the bound on an answer is the real one
    },
    balance: async (a: string, n: number) => { count("balance"); return reads.balances[`${a}:${n}`] ?? reads.balances[a] ?? 0n; },
    rpc: async () => { throw new Error("not used"); },
  } as unknown as SyntheticChain["reads"];
  const ledger = {
    ledgerHead: shapes.length,
    ledgerEnd: async () => ledger.ledgerHead * 10,
    participantId: async () => PARTICIPANT,
    /** Records a page at a time, as the Ledger API walk does; `failAfterPages` makes the read after that many pages fail, as a Canton timeout would. */
    pageSize: 1000, failAfterPages: null as number | null, checkpoints: [] as CheckpointRecord[],
    recordPages: async function* (after: number, upTo: number, onCheckpoints?: (rows: CheckpointRecord[]) => Promise<void>) {
      const held = ledger.checkpoints.filter((c) => c.offset > after && c.offset <= upTo);
      if (held.length > 0) await onCheckpoints?.(held);
      const all = blocks.map((b) => b.record).filter((r) => r.offset > after && r.offset <= upTo);
      for (let i = 0, page = 0; i < all.length; i += ledger.pageSize, page++) {
        if (ledger.failAfterPages !== null && page >= ledger.failAfterPages) throw new Error("Canton timed out");
        yield all.slice(i, i + ledger.pageSize);
      }
    },
    call: async () => { throw new Error("not used"); },
  } as unknown as SyntheticChain["ledger"];
  return { blocks, reads, ledger, genesisHash: GENESIS_HASH };
}
