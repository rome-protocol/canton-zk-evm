/**
 * `GET /api/precompiles`: the precompiles the chain's node serves, from server/precompiles.ts (the node's rules, each checked on the chain with a known answer). The ML-DSA and SLH-DSA rows are those in force at the head of the chain, from its
 * own `ostiaMlDsa` and `ostiaSlhDsa` settings (server/quantum.ts); a chain with none of a family has no row for it, and the answer then needs no read of the node. The answer is built field by field from the allowlists in fields.ts.
 */
import type { Answer } from "../api.ts";
import { PRECOMPILE_DOCS, precompilesFor } from "../precompiles.ts";
import { mlDsaAtHead, type MlDsaSettings, type QuantumDeployment, type SlhDsaSettings } from "../quantum.ts";
import type { Reth } from "../reth.ts";
import { cached } from "./cache.ts";
import { REST_FIELDS as F, pick } from "./fields.ts";
import { router } from "./router.ts";

export function precompileRoutes({ quantum, mlDsa, slhDsa, reth }: { quantum: QuantumDeployment | null; mlDsa: MlDsaSettings | null; slhDsa: SlhDsaSettings | null; reth: Pick<Reth, "block"> }) {
  async function list(): Promise<Answer> {
    const rows = await mlDsaAtHead(mlDsa, slhDsa, reth);
    if (rows === null) return { status: 502, body: { error: "the node cannot be read right now" } };
    const items = precompilesFor(rows).map((p) => pick({ ...p, docsUrl: quantum?.docsUrl ?? PRECOMPILE_DOCS }, F.precompile));
    return cached({ status: 200, body: pick({ items }, F.precompiles) }, "composite");
  }
  return router([["/api/precompiles", list]]);
}
