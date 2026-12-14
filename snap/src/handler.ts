// The Swap page's way in (onRpcRequest): its account, a list of calls to send as one transaction, and the Snap's version.
// MetaMask lets only the origin the manifest names call it (endowment:rpc, allowedOrigins), so the handler checks no origin of its own.
import { InvalidParamsError, MethodNotFoundError, SnapError, UserRejectedRequestError, type Json } from "@metamask/snaps-sdk";
import { getAddress, isAddress, isHex, type Hex } from "viem";
import { directAddress, directKey } from "../../shared/pq/frame.ts";
import pkg from "../package.json" with { type: "json" };
import { frameSend, type Deps, type Request } from "./frame-send.ts";
import { plainReadError } from "./plain.ts";
import { seedFromHex } from "./seed.ts";
import { levelOf, type Store } from "./state.ts";

const quantity = (v: unknown): bigint | undefined => (typeof v === "string" && /^0x[0-9a-f]+$/i.test(v) ? BigInt(v) : undefined);

function callsOf(params: unknown): Request[] {
  const list = (params as { calls?: unknown } | null)?.calls;
  const bad = new InvalidParamsError("calls must be a list of at least one call: { to, value, data, gas? } with hex value, data and gas.");
  if (!Array.isArray(list) || list.length === 0) throw bad;
  return list.map((c: { to?: unknown; value?: unknown; data?: unknown; gas?: unknown } | null) => {
    const value = quantity(c?.value), gas = c?.gas === undefined ? undefined : quantity(c.gas);
    if (!c || typeof c.to !== "string" || !isAddress(c.to) || value === undefined || !isHex(c.data) || c.data.length % 2 !== 0 || (c.gas !== undefined && gas === undefined)) throw bad;
    return { to: getAddress(c.to), value, data: c.data as Hex, ...(gas === undefined ? {} : { gas }) };
  });
}

export async function handle(d: Deps & { store: Store }, method: string, params: unknown): Promise<Json> {
  if (method === "version") return { version: pkg.version };
  if (method !== "account" && method !== "sendCalls") throw new MethodNotFoundError();
  try {
    const s = await d.store.load();
    if (!s.seed) throw new SnapError("This Snap holds no key. Open the Snap in MetaMask, create or restore a key, then try again.");
    const level = levelOf(s), seed = seedFromHex(s.seed);
    if (method === "account") {
      const key = directKey(seed, level);
      key.signingKey.fill(0); // only the public key is used here
      return { address: directAddress(level, key.publicKey), level };
    }
    const hash = await frameSend(d, { seed, level, calls: callsOf(params) });
    if (hash === null) throw new UserRejectedRequestError();
    return { hash };
  } catch (e) { throw e instanceof SnapError ? e : new SnapError(plainReadError(e)); }
}
