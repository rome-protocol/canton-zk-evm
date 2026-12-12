/**
 * The route of a transaction's signature (`GET /api/txs/{hash}/signature`): what the transaction is signed with, read from the node when the page asks (no copy is kept), and, for a `handleOps` call on the
 * chain's ERC-4337 EntryPoint, the signature of each user operation in it (the headline is worked out over every operation of the call; the first SIGNATURE_OPS_MAX are listed). The answer is built field by field from the allowlists in fields.ts.
 *
 * What it says, and no more: the transaction's own signature is ECDSA (secp256k1) and so not quantum-safe. A user operation whose sender is a Quantum Safe account (one the factory made, counted by the indexer,
 * or made by this very transaction: its receipt holds the factory's AccountCreated for the sender, never the init code alone) is signed with ML-DSA-65; the EntryPoint wrote its `UserOperationEvent` only after the account's validator accepted that signature, so an operation with the event
 * was checked on the chain. The headline is "quantum-safe: yes" when any operation carries an ML-DSA-65 signature from a Quantum Safe account, null (not known yet) when none does and any account is not counted yet, and no otherwise; the bundle itself was sent with an ordinary key.
 *
 * A frame transaction (type 0x06) has no ECDSA signature: its ML-DSA proof frames (to the protocol verifiers 0x7713 and 0x7714) are read from the raw envelope the node gives as `input`, with each frame's outcome from the receipt. An account's own approval logic
 * is not visible, so the headline is a proxy: yes when a proof is over this transaction's signature hash and its frame succeeded, null when such a proof has no receipt yet, and no otherwise.
 */
import type { Answer } from "../api.ts";
import type { QuantumDeployment } from "../quantum.ts";
import { ACCOUNT_CREATED, USER_OPERATION_EVENT } from "../quantum.ts";
import type { Reth } from "../reth.ts";
import { RethError } from "../reth.ts";
import { decodeFrameTx, FrameTxError, frameReceiptFacts, sigHash } from "../frame-tx.ts";
import { isHexBytes } from "../hex.ts";
import { ML_DSA_65_SIGNATURE_BYTES, decodeHandleOps, ecdsaOf, frameProofs, userOpHashOf, type FrameProof, type PackedOp } from "../signature.ts";
import { cached } from "./cache.ts";
import { REST_FIELDS as F, pick } from "./fields.ts";
import type { QuantumRest } from "./quantum-rest.ts";
import { router } from "./router.ts";

const HASH = /^0x[0-9a-f]{64}$/;
const ADDRESS = /^0x[0-9a-fA-F]{40}$/;
const fail = (status: number, error: string): Answer => ({ status, body: { error } });

/** The most operations of a bundle the answer lists (each carries its 3,309-byte signature); `operationCount` says how many there are. */
export const SIGNATURE_OPS_MAX = 20;

export interface SignatureRouteDeps {
  reth: Pick<Reth, "rpc">;
  chainId: number;
  /** Where the chain has a post-quantum deployment and a database: the EntryPoint to look for, and the accounts the factory made. Without it only the transaction's own signature is answered. */
  quantum?: { deployment: QuantumDeployment; rest: Pick<QuantumRest, "accountsAmong"> };
}

interface UserOpEvent { hash: string; sender: string; success: boolean }

/** The UserOperationEvents of the EntryPoint in a receipt's logs, in order. */
function eventsOf(receipt: unknown, entryPoint: string): UserOpEvent[] {
  const logs = receipt && typeof receipt === "object" && Array.isArray((receipt as { logs?: unknown }).logs) ? (receipt as { logs: unknown[] }).logs : [];
  const out: UserOpEvent[] = [];
  for (const l of logs) {
    const x = l as { address?: unknown; topics?: unknown; data?: unknown };
    if (typeof x.address !== "string" || x.address.toLowerCase() !== entryPoint || !Array.isArray(x.topics) || x.topics.length !== 4 || typeof x.data !== "string") continue;
    const [t0, t1, t2] = x.topics as string[];
    if (t0?.toLowerCase() !== USER_OPERATION_EVENT || !HASH.test(t1?.toLowerCase() ?? "") || typeof t2 !== "string" || t2.length !== 66) continue;
    // data: nonce, success, actualGasCost, actualGasUsed (four words).
    if (!/^0x[0-9a-fA-F]{256}$/.test(x.data)) continue;
    out.push({ hash: t1!.toLowerCase(), sender: "0x" + t2.slice(26).toLowerCase(), success: BigInt("0x" + x.data.slice(66, 130)) !== 0n });
  }
  return out;
}

/** The accounts the factory made in a receipt's logs (its `AccountCreated` events, the account as topic 1): what the transaction itself did, not what its init code says it would do. */
function createdBy(receipt: unknown, factory: string): Set<string> {
  const logs = receipt && typeof receipt === "object" && Array.isArray((receipt as { logs?: unknown }).logs) ? (receipt as { logs: unknown[] }).logs : [];
  const out = new Set<string>();
  for (const l of logs) {
    const x = l as { address?: unknown; topics?: unknown };
    if (typeof x.address !== "string" || x.address.toLowerCase() !== factory || !Array.isArray(x.topics) || x.topics.length < 2) continue;
    const [t0, t1] = x.topics as string[];
    if (t0?.toLowerCase() !== ACCOUNT_CREATED || typeof t1 !== "string" || !/^0x[0-9a-fA-F]{64}$/.test(t1)) continue;
    out.add("0x" + t1.slice(26).toLowerCase());
  }
  return out;
}

/** True when any operation is quantum-safe; null (not known yet, never a no) when none is and any account is not counted yet; false only when none is and every account is counted. */
function headline(operations: { quantumSafe: boolean; quantumAccount: boolean | null }[]): boolean | null {
  if (operations.some((o) => o.quantumSafe)) return true;
  return operations.some((o) => o.quantumAccount === null) ? null : false;
}

export function signatureRoutes({ reth, chainId, quantum }: SignatureRouteDeps) {
  /** The receipt as the node gives it; null while the transaction waits or when the node cannot be read for it. */
  async function receiptOf(hash: string): Promise<unknown> {
    try {
      return await reth.rpc("eth_getTransactionReceipt", [hash]);
    } catch (e) {
      if (!(e instanceof RethError)) throw e;
      return null;
    }
  }

  /** A frame transaction: its ML-DSA proof frames (decoded from the raw envelope, `input`), each with the outcome of its frame. */
  async function frameSignature(hash: string, input: unknown): Promise<Answer> {
    const unreadable = fail(502, "the node's answer cannot be read");
    if (typeof input !== "string" || !isHexBytes(input, { upper: true })) return unreadable;
    let own: string, proofs: FrameProof[];
    try {
      const tx = decodeFrameTx(Buffer.from(input.slice(2), "hex"));
      own = sigHash(tx);
      proofs = frameProofs(tx, own);
    } catch (e) {
      if (e instanceof FrameTxError) return unreadable;
      throw e;
    }
    const receipt = await receiptOf(hash);
    const statuses = receipt !== null && typeof receipt === "object" ? frameReceiptFacts(receipt as Record<string, unknown>).statuses : null;
    const listed = proofs.map((p) => ({ ...p, publicKeyBytes: (p.publicKey.length - 2) / 2, signatureBytes: (p.signature.length - 2) / 2, status: statuses?.[p.frame] ?? null }));
    const mine = listed.filter((p) => p.signedHash === own);
    const quantumSafe = mine.some((p) => p.status === 1) ? true : mine.some((p) => p.status === null) ? null : false;
    return cached({ status: 200, body: pick({ hash, quantumSafe, transaction: null, bundle: null, proofs: listed.map((p) => pick(p, F.signatureProof)) }, F.signature) }, "composite");
  }

  async function signature(hash: string): Promise<Answer> {
    if (!HASH.test(hash)) return fail(400, "A transaction is named by its 0x hash.");
    let tx: unknown;
    try {
      tx = await reth.rpc("eth_getTransactionByHash", [hash]);
    } catch (e) {
      if (e instanceof RethError) return fail(502, "the node cannot be read right now");
      throw e;
    }
    if (tx === null || typeof tx !== "object") return fail(404, "The node holds no such transaction.");
    const t = tx as Record<string, unknown>;
    if (t.type === "0x6" || t.type === "0x06") return frameSignature(hash, t.input);
    const from = typeof t.from === "string" && ADDRESS.test(t.from) ? t.from.toLowerCase() : null;
    const own = ecdsaOf(t);
    if (from === null || own === null) return fail(502, "the node's answer has no signature");
    const type = typeof t.type === "string" && /^0x[0-9a-fA-F]+$/.test(t.type) ? Number(BigInt(t.type)) : 0;
    const transaction = { scheme: "ECDSA (secp256k1)", quantumSafe: false, signer: from, type, ...own };

    const ops = quantum && typeof t.to === "string" && t.to.toLowerCase() === quantum.deployment.entryPoint && typeof t.input === "string" ? decodeHandleOps(t.input) : null;
    if (!quantum || !ops) return cached({ status: 200, body: pick({ hash, quantumSafe: false, transaction: pick(transaction, F.signatureTransaction), bundle: null, proofs: null }, F.signature) }, "composite");

    const { deployment, rest } = quantum;
    // The receipt gives the EntryPoint's events (nothing before the transaction is in a block), and the index says which senders the factory made.
    const receipt = await receiptOf(hash);
    const events = eventsOf(receipt, deployment.entryPoint);
    const made = createdBy(receipt, deployment.factory);
    // One lookup over the distinct senders of EVERY operation: the headline is worked out over all of them, and only the first SIGNATURE_OPS_MAX are listed.
    const known = await rest.accountsAmong([...new Set(ops.map((o) => o.sender))]);
    const blockNumber = typeof t.blockNumber === "string" && /^0x[0-9a-fA-F]+$/.test(t.blockNumber) ? Number(BigInt(t.blockNumber)) : null;
    const used = new Set<number>();
    // One event for each operation, in order; an event of another sender (an operation that left no event) is not matched.
    const eventFor = (o: PackedOp, i: number): UserOpEvent | null => {
      const at = events[i] && events[i]!.sender === o.sender && !used.has(i) ? i : events.findIndex((e, j) => e.sender === o.sender && !used.has(j));
      if (at < 0) return null;
      used.add(at);
      return events[at]!;
    };
    const all = ops.map((o, i) => {
      // Made by this bundle only when the receipt holds the factory's AccountCreated for the sender: init code alone proves nothing (a waiting or reverted transaction made nothing).
      const createdHere = made.has(o.sender);
      const counted = known.accounts.has(o.sender);
      // A sender the index does not hold is "no" only when the index has counted past this transaction's block; before that it is not known.
      const quantumAccount: boolean | null = createdHere || counted ? true : known.through !== null && blockNumber !== null && blockNumber <= known.through ? false : null;
      const bytes = (o.signature.length - 2) / 2;
      const ev = eventFor(o, i);
      const scheme = quantumAccount === true && bytes === ML_DSA_65_SIGNATURE_BYTES ? "ML-DSA-65" : null;
      return {
        index: i, sender: o.sender, quantumAccount, createdHere, scheme, quantumSafe: scheme !== null, signatureBytes: bytes, signature: o.signature,
        userOpHash: ev?.hash ?? userOpHashOf(o, deployment.entryPoint, chainId), checkedOnChain: ev !== null, success: ev ? ev.success : null,
      };
    });
    const operations = all.slice(0, SIGNATURE_OPS_MAX);
    const body = pick({
      hash, quantumSafe: headline(all), transaction: pick(transaction, F.signatureTransaction), proofs: null,
      bundle: pick({ entryPoint: deployment.entryPoint, validator: deployment.validator, through: known.through, operationCount: ops.length, truncated: ops.length > operations.length, operations: operations.map((o) => pick(o, F.signatureOperation)) }, F.signatureBundle),
    }, F.signature);
    // A transaction in a block never changes; one still waiting has no receipt and may.
    return cached({ status: 200, body }, "composite");
  }
  return router([["/api/txs/{hash}/signature", (hash) => signature(hash)]]);
}
