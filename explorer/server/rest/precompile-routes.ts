/**
 * `GET /api/precompiles`: the precompiles the chain's node serves, from server/precompiles.ts (the node's rules, each checked on the chain with a known answer). The ML-DSA pair is in the list where the chain has
 * a post-quantum deployment. The answer is built field by field from the allowlists in fields.ts.
 */
import type { Answer } from "../api.ts";
import { PRECOMPILE_DOCS, precompilesFor } from "../precompiles.ts";
import type { QuantumDeployment } from "../quantum.ts";
import { cached } from "./cache.ts";
import { REST_FIELDS as F, pick } from "./fields.ts";
import { router } from "./router.ts";

export function precompileRoutes({ quantum }: { quantum: QuantumDeployment | null }) {
  const items = precompilesFor(quantum).map((p) => pick({ ...p, docsUrl: quantum?.docsUrl ?? PRECOMPILE_DOCS }, F.precompile));
  const answer: Answer = { status: 200, body: pick({ items }, F.precompiles) };
  return router([["/api/precompiles", async () => cached(answer, "composite")]]);
}
