/**
 * The REST route of the Quantum Safe page (`GET /api/quantum`), registered only where the chain has a post-quantum deployment and `EXPLORER_QUANTUM` is not 0: without one it is a 404 and is not in the API's description.
 * The answer is built field by field from the allowlists in fields.ts.
 */
import type { Answer } from "../api.ts";
import type { QuantumDeployment } from "../quantum.ts";
import { cached } from "./cache.ts";
import { REST_FIELDS as F, pick } from "./fields.ts";
import type { QuantumRest } from "./quantum-rest.ts";
import { router } from "./router.ts";

export interface QuantumRouteDeps {
  quantum: Pick<QuantumRest, "activity">;
  deployment: QuantumDeployment;
  /** Where a person makes a key and an account: the Swap's address when the deployment names it (SWAP_URL), else the deployment's own. */
  makeUrl: string;
}

export function quantumRoutes({ quantum, deployment, makeUrl }: QuantumRouteDeps) {
  async function page(): Promise<Answer> {
    const a = await quantum.activity();
    return cached({
      status: 200,
      body: pick({
        ...deployment, makeUrl, ...a,
        precompiles: deployment.precompiles.map((p) => pick(p, F.quantumPrecompile)),
        accounts: { count: a.accounts.count, standard: a.accounts.standard, standardThrough: a.accounts.standardThrough, quantumShare: a.accounts.quantumShare, items: a.accounts.items.map((x) => pick(x, F.quantumAccount)) },
        operations: { count: a.operations.count, succeeded: a.operations.succeeded, last24h: a.operations.last24h, items: a.operations.items.map((x) => pick(x, F.quantumOperation)) },
        transactions: pick(a.transactions, F.quantumTransactions),
      }, F.quantum),
    }, "composite");
  }
  return router([["/api/quantum", () => page()]]);
}
