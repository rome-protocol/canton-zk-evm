/**
 * The REST route of the Quantum Safe page (`GET /api/quantum`), registered only where the chain has a post-quantum deployment and `EXPLORER_QUANTUM` is not 0: without one it is a 404 and is not in the API's description.
 * The answer is built field by field from the allowlists in fields.ts.
 */
import type { Answer } from "../api.ts";
import { iso, mlDsaAtHead, type MlDsaSettings, type QuantumDeployment, type SlhDsaSettings } from "../quantum.ts";
import type { Reth } from "../reth.ts";
import { cached } from "./cache.ts";
import { REST_FIELDS as F, pick } from "./fields.ts";
import type { QuantumRest } from "./quantum-rest.ts";
import { router } from "./router.ts";

export interface QuantumRouteDeps {
  quantum: Pick<QuantumRest, "activity">;
  deployment: QuantumDeployment;
  /** The chain's ML-DSA settings, whose rows in force at the head of the chain (reth's newest block) the answer lists; null where the chain has none. */
  mlDsa: MlDsaSettings | null;
  /** The chain's SLH-DSA settings, whose rows the answer lists as it lists the ML-DSA ones; null where the chain has none. */
  slhDsa: SlhDsaSettings | null;
  reth: Pick<Reth, "block">;
  /** Where a person makes a key and an account: the Swap's address when the deployment names it (SWAP_URL), else the deployment's own. */
  makeUrl: string;
}

export function quantumRoutes({ quantum, deployment, mlDsa, slhDsa, reth, makeUrl }: QuantumRouteDeps) {
  async function page(): Promise<Answer> {
    const precompiles = await mlDsaAtHead(mlDsa, slhDsa, reth);
    const starts = [mlDsa, slhDsa].flatMap((s) => (s === null ? [] : [s.time]));
    if (precompiles === null) return { status: 502, body: { error: "the node cannot be read right now" } };
    const a = await quantum.activity();
    return cached({
      status: 200,
      body: pick({
        ...deployment, makeUrl, ...a,
        precompilesLiveSince: starts.length === 0 ? null : iso(Math.min(...starts)),
        precompiles: precompiles.map((p) => pick({ ...p, later: p.later.map((l) => pick(l, F.quantumPrecompileLater)) }, F.quantumPrecompile)),
        accounts: { count: a.accounts.count, total: a.accounts.total, standard: a.accounts.standard, standardThrough: a.accounts.standardThrough, quantumShare: a.accounts.quantumShare, items: a.accounts.items.map((x) => pick(x, F.quantumAccount)) },
        frames: { accounts: { count: a.frames.accounts.count, items: a.frames.accounts.items.map((x) => pick(x, F.quantumFrameAccount)) }, transactions: pick(a.frames.transactions, F.quantumFrameTransactions) },
        operations: { count: a.operations.count, succeeded: a.operations.succeeded, last24h: a.operations.last24h, items: a.operations.items.map((x) => pick(x, F.quantumOperation)) },
        transactions: pick(a.transactions, F.quantumTransactions),
      }, F.quantum),
    }, "composite");
  }
  return router([["/api/quantum", () => page()]]);
}
