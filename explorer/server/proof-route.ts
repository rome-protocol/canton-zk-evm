/**
 * `GET /api/proof/<sha256>`: a block's STARK proof, by the SHA-256 that its record names. Read-only.
 *
 * The proof is not kept here. It is read from the archive's public read address (`PROOF_SOURCE`, an https address with `{sha}` and `{sha2}` in it, the first two hex
 * digits of the hash for a folder) and checked against its hash before a byte is sent, so this route is a second way to the archive's copy and cannot hand out bytes that
 * are not the proof the hash names: the hash fixes the bytes, so the archive needs no trust. An answer is immutable, so it is cached for good by every cache in front.
 *
 * The route has a rate of its own, per client, that the pages' REST rate does not share. The confirmers' sidecars fetch proofs they missed from this route, one for each
 * block they missed, so a client whose address is in `PROOF_ALLOW` (their egress addresses) is never refused by the rate. It is only as good as the client address: behind a
 * proxy it is the address in the trusted header (`TRUSTED_IP_HEADER`), which has to be one the proxy writes.
 */
import { createHash } from "node:crypto";
import { clientKey } from "./public-rpc.ts";
import { createLimiter, REST_REFUSED, retryAfter, RULES, type Limiter } from "./limits.ts";

/** The most bytes a proof object may have: the put route's body limit and every fetch's cap. A proof is about 413,000 bytes. */
export const MAX_PROOF_BYTES = 1 << 20;

/** How long the archive may take, in all, to answer. */
const FETCH_MS = 5000;

/** The proofs kept in memory: the last few, so that a block many visitors open is read from the archive once. They are checked bytes, kept under their hash. */
const KEPT_PROOFS = 32;

export const PROOF_PATH = /^\/api\/proof\/([^/]+)$/;
const SHA = /^[0-9a-f]{64}$/;

export interface ProofAnswer { status: number; headers: Record<string, string>; body: Buffer | string }
/** The route: the method, the hash from the path, and the client's address. */
export type ProofRoute = (method: string, sha: string, ip: string) => Promise<ProofAnswer>;

export interface ProofRouteOptions {
  /** The archive's read address: https, with `{sha}` and `{sha2}` in it. */
  source: string;
  /** The addresses the rate never refuses: the outside confirmers' egress addresses. An IPv6 address stands for its /64, as for every other limit. */
  allow?: readonly string[];
  /** The rate of the public: one limiter, the route's own. */
  limit?: Limiter;
  fetcher?: typeof fetch;
  timeoutMs?: number;
}

const CORS = { "access-control-allow-origin": "*" };
const json = (status: number, error: string, headers: Record<string, string> = {}): ProofAnswer => ({
  status, headers: { "content-type": "application/json", "cache-control": "no-store", ...CORS, ...headers }, body: JSON.stringify({ error }),
});

/** A source template is https and names both `{sha}` and `{sha2}`, or the two together in one place: the object's path. Returns it, or the reason it is not one. */
export function checkSource(template: string): string | null {
  let u: URL;
  try { u = new URL(template.replaceAll("{sha2}", "00").replaceAll("{sha}", "0".repeat(64))); } catch { return "is not an address"; }
  if (u.protocol !== "https:") return "must be an https address";
  if (u.username !== "" || u.password !== "" || u.hash !== "") return "must not carry a user name, a password or a fragment";
  if (!template.includes("{sha}")) return "must name the hash with {sha}";
  // The host is fixed: a hash in the host name would send the fetch wherever the hash says.
  // The scheme is matched in lower case: the address parser takes `HTTPS://` for https, so a template written so must not slip past this check.
  const host = /^https:\/\/([^/?#]*)/.exec(template.toLowerCase())?.[1] ?? "";
  if (host.includes("{")) return "must not put the hash in the host name";
  return null;
}

/** The bytes of a response up to `max`, or null when the answer is longer. The body is read as it comes, so a long answer is never held whole. */
async function readCapped(res: Response, max: number): Promise<Buffer | null> {
  const declared = res.headers.get("content-length");
  if (declared !== null && /^\d+$/.test(declared) && Number(declared) > max) return null;
  if (!res.body) return Buffer.alloc(0);
  const chunks: Buffer[] = [];
  let size = 0;
  const reader = res.body.getReader();
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.length;
    if (size > max) { await reader.cancel().catch(() => undefined); return null; }
    chunks.push(Buffer.from(value));
  }
  return Buffer.concat(chunks);
}

export function createProofRoute(o: ProofRouteOptions): ProofRoute {
  const bad = checkSource(o.source);
  if (bad !== null) throw new Error(`the proof source ${bad}`);
  const limit = o.limit ?? createLimiter(RULES.proof);
  const fetcher = o.fetcher ?? fetch;
  const allowed = new Set((o.allow ?? []).map(clientKey));
  const kept = new Map<string, Buffer>();

  const remember = (sha: string, bytes: Buffer) => {
    kept.delete(sha);
    kept.set(sha, bytes);
    while (kept.size > KEPT_PROOFS) kept.delete(kept.keys().next().value as string);
  };

  /** The proof's bytes, checked against `sha`: from memory, or from the archive. Null when the archive does not hold it; throws when it cannot be read or what it sent is not the proof. */
  async function load(sha: string): Promise<Buffer | null> {
    const had = kept.get(sha);
    if (had) { remember(sha, had); return had; }
    const url = o.source.replaceAll("{sha2}", sha.slice(0, 2)).replaceAll("{sha}", sha);
    const res = await fetcher(url, { redirect: "error", signal: AbortSignal.timeout(o.timeoutMs ?? FETCH_MS), headers: { accept: "application/octet-stream" } });
    if (res.status === 404 || res.status === 403) { await res.body?.cancel().catch(() => undefined); return null; }
    if (!res.ok) { await res.body?.cancel().catch(() => undefined); throw new Error(`the archive answered ${res.status}`); }
    const bytes = await readCapped(res, MAX_PROOF_BYTES);
    if (bytes === null) throw new Error("the archive's object is longer than a proof may be");
    if (createHash("sha256").update(bytes).digest("hex") !== sha) throw new Error("the archive's object is not the proof its hash names");
    remember(sha, bytes);
    return bytes;
  }

  return async (method, sha, ip) => {
    if (method !== "GET" && method !== "HEAD") return json(405, "Use GET.", { allow: "GET, HEAD" });
    // A hash is 64 lowercase hex digits and nothing else: it is the one thing that goes into the archive's address.
    if (!SHA.test(sha)) return json(400, "A proof is named by the 64 lowercase hex digits of its SHA-256.");
    if (!allowed.has(clientKey(ip))) {
      const wait = limit.take(ip);
      if (wait !== null) return json(429, REST_REFUSED(wait), retryAfter(wait));
    }
    let bytes: Buffer | null;
    try {
      bytes = await load(sha);
    } catch (e) {
      // What the archive said is for the log, never for the client; the hash is public, nothing else is logged.
      console.error(`proof ${sha}: ${(e as Error).message}`);
      return json(502, "The proof cannot be read from the archive right now. Try again in a moment.");
    }
    if (bytes === null) return json(404, "No proof is held for that hash.");
    return {
      status: 200,
      headers: { "content-type": "application/octet-stream", "content-length": String(bytes.length), "cache-control": "public, max-age=31536000, immutable", etag: `"${sha}"`, "x-content-type-options": "nosniff", ...CORS },
      body: method === "HEAD" ? "" : bytes,
    };
  };
}
