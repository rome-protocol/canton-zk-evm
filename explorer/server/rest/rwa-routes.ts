/**
 * The REST routes of the ERC-3643 view and the backing card (`EXPLORER_RWA`). They are registered only when the switch is on, so with it off they are 404 and are not in the API's description.
 * Every answer is built field by field from the allowlists in fields.ts.
 */
import type { Answer } from "../api.ts";
import { cached } from "./cache.ts";
import { REST_FIELDS as F, pick } from "./fields.ts";
import { BadRequest } from "./paging.ts";
import { router } from "./router.ts";
import type { RwaRest } from "./rwa-rest.ts";

const ADDRESS = /^0x[0-9a-f]{40}$/;
export const NO_RWA = "No ERC-3643 asset is listed at that address.";

export interface RwaRouteDeps { rwa: RwaRest }

export function rwaRoutes({ rwa }: RwaRouteDeps) {
  const tokenOf = (a: string): string => {
    if (!ADDRESS.test(a)) throw new BadRequest("An address is 0x and 40 hex digits.");
    return a;
  };
  const none: Answer = { status: 404, body: { error: NO_RWA } };

  async function one(a: string): Promise<Answer> {
    const v = await rwa.view(tokenOf(a));
    if (!v) return none;
    return cached({
      status: 200,
      body: pick({
        ...v, kycProvider: v.kycProvider && pick(v.kycProvider, F.rwaProvider), compliance: pick(v.compliance, F.rwaCompliance), trustedIssuers: v.trustedIssuers.map((i) => pick(i, F.rwaIssuer)),
        identityRegistry: v.identityRegistry && pick({ ...v.identityRegistry, agents: v.identityRegistry.agents.map((x) => pick(x, F.rwaAgent)), changes: v.identityRegistry.changes.map((x) => pick(x, F.rwaChange)) }, F.rwaRegistry),
        agents: v.agents.map((x) => pick(x, F.rwaAgent)), frozen: v.frozen.map((x) => pick(x, F.rwaFreeze)), forcedTransfers: v.forcedTransfers.map((x) => pick(x, F.rwaForced)), recoveries: v.recoveries.map((x) => pick(x, F.rwaRecovery)),
      }, F.rwaView),
    }, "composite");
  }

  async function card(a: string): Promise<Answer> {
    const b = await rwa.backing(tokenOf(a));
    if (!b) return none;
    return cached({
      status: 200,
      body: pick({
        ...b, canton: b.canton && pick(b.canton, F.rwaCanton), wrapped: b.wrapped && pick(b.wrapped, F.rwaWrapped),
        chains: b.chains.map((c) => pick({ ...c, cap: c.cap && pick(c.cap, F.rwaCap) }, F.rwaChain)), flights: b.flights.map((f) => pick(f, F.rwaFlight)), ccip: b.ccip && pick(b.ccip, F.rwaCcip), checks: b.checks.map((c) => pick(c, F.rwaCheck)),
      }, F.rwaBacking),
    }, "composite");
  }

  return router([
    ["/api/rwa/{token}", (a) => one(a)],
    ["/api/rwa/{token}/backing", (a) => card(a)],
  ]);
}
