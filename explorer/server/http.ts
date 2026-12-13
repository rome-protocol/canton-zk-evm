import { readFile, stat } from "node:fs/promises";
import { createServer, type IncomingMessage, type Server, type ServerResponse } from "node:http";
import { gzip } from "node:zlib";
import { promisify } from "node:util";
import { textOf } from "./rest/cache.ts";
import { SECURITY_HEADERS, contentSecurityPolicy } from "./csp.ts";

const gzipAsync = promisify(gzip);
import { extname, resolve, sep } from "node:path";
import type { Api } from "./api.ts";
import { MAX_BODY as RPC_MAX_BODY, type PublicRpc } from "./public-rpc.ts";
import { lastIdOf, topicsOf, type StreamHub } from "./rest/stream.ts";
import { backTo } from "./faucet-builder.ts";
import { PROOF_PATH, type ProofRoute } from "./proof-route.ts";
import { ETHERSCAN_REFUSED, MAX_PROXY_BODY, MAX_VERIFY_BODY, REST_REFUSED, createLimits, isProxy, isVerification, proxyTooBig, retryAfter, verificationRefused, verificationTooBig, type Limits } from "./limits.ts";

const TYPES: Record<string, string> = {
  ".html": "text/html; charset=utf-8", ".js": "text/javascript", ".css": "text/css", ".json": "application/json", ".svg": "image/svg+xml",
  ".wasm": "application/wasm", ".png": "image/png", ".ico": "image/x-icon", ".woff2": "font/woff2", ".txt": "text/plain; charset=utf-8",
};

/** The icons sit at the site's root, where browsers ask for them unprompted; one name is not versioned, so they are kept for a day. */
const ICONS = new Set(["/favicon.ico", "/favicon-32.png", "/apple-touch-icon.png"]);

/** The biggest request body the server reads. */
/** Room for a human check's token, which can be a few thousand characters. */
const MAX_BODY = 8192;
/** A claim from a Quantum Safe account holds its 3,309-byte signature in hex besides the message and the human check's token; a direct claim for ML-DSA-87 holds a 2,592-byte key and a 4,627-byte signature in hex. */
const FAUCET_BODY_MAX = 20480;
/** The one POST that takes a contract's source: up to 500 KB of it and its JSON around it. */
const VERIFY_BODY_MAX = 600 * 1024;

/** An ended stream that has not flushed and closed by now is destroyed: a client that stops reading cannot hold its slot. */
export const END_DEADLINE_MS = 10_000;
export function endWithin(res: ServerResponse, ms = END_DEADLINE_MS): void {
  res.end();
  const t = setTimeout(() => res.destroy(), ms);
  t.unref();
  res.once("close", () => clearTimeout(t));
}

/** The body as text, or null when it is bigger than the limit (what is left is thrown away). */
function readBody(req: IncomingMessage, limit = MAX_BODY): Promise<string | null> {
  return new Promise((ok, fail) => {
    const chunks: Buffer[] = [];
    let size = 0, tooBig = false;
    req.on("data", (c: Buffer) => {
      size += c.length;
      if (size > limit) tooBig = true;
      else chunks.push(c);
    });
    req.on("end", () => ok(tooBig ? null : Buffer.concat(chunks).toString("utf8")));
    req.on("error", fail);
  });
}

/** An answer of at least this many characters is gzipped for a client that accepts it. */
const GZIP_FROM = 1024;

/** True when an `If-None-Match` header names the tag (a weak mark on either side does not matter for a GET). */
function matches(header: string | string[] | undefined, etag: string): boolean {
  const sent = (Array.isArray(header) ? header.join(",") : header)?.split(",").map((t) => t.trim().replace(/^W\//, ""));
  return !!sent && (sent.includes("*") || sent.includes(etag.replace(/^W\//, "")));
}

/** The public RPC's door: its handler, and the header that names the client's address when a trusted proxy sets one. */
export interface RpcDoor { handler: PublicRpc; ipHeader: string | null }

const JSON_TYPE = { "content-type": "application/json" };
const CORS = { "access-control-allow-origin": "*", "access-control-allow-methods": "POST, OPTIONS", "access-control-allow-headers": "content-type", "access-control-max-age": "86400" };

/** One transaction's record, `GET /api/tx/<hash>`, is read from a browser page on another origin (an app that follows its own transaction), by any origin. */
const TX_RECORD = /^\/api\/tx\/[^/]+$/;
const TX_CORS = { "access-control-allow-origin": "*" };

/** The faucet's routes are used from a browser page on another origin (the Swap's Quantum Safe page signs a claim there), by any origin; the gates are the signature, the human check and the page pass, not the origin. */
const FAUCET_ROUTE = /^\/api\/faucet(?:\/challenge|\/ticket\/[^/]+)?$/;

/** The Etherscan door is read from a browser too (ethers' EtherscanProvider), by any origin, as Etherscan's own API is. */
const ETHERSCAN_CORS = { "access-control-allow-origin": "*", "access-control-allow-methods": "GET, POST, OPTIONS", "access-control-allow-headers": "content-type", "access-control-max-age": "86400" };

/** The client's address: the socket's, or the last one in the trusted header (a proxy adds the client's address at the end). */
function clientIp(req: IncomingMessage, ipHeader: string | null): string {
  const sent = ipHeader ? req.headers[ipHeader] : undefined;
  const last = (Array.isArray(sent) ? sent.join(",") : sent)?.split(",").pop()?.trim();
  return last || req.socket.remoteAddress || "unknown";
}

/** `ipHeader` names the header that carries the client's address for the faucet's and the REST limits (6.6), and is the public RPC's when none is given. `captchaScriptUrl` is the faucet's human-check script (its origin may run scripts on the pages, see `csp.ts`). `limits` holds the per-client limits of the REST routes, the Etherscan door and verification; `/rpc`, the live streams and the faucet keep their own. Serves `/api/*` and `/healthz` from the API, `POST /rpc` from the public RPC when it is on, and everything else from the pages' build in `dist`, with the home page for any route the pages own. */
export function createHttpServer(api: Api, dist: string, rpc?: RpcDoor, ipHeader: string | null = rpc?.ipHeader ?? null, stream?: StreamHub, limits: Limits = createLimits(), captchaScriptUrl: string | null = null, proofs?: ProofRoute): Server {
  const root = resolve(dist);
  const csp = contentSecurityPolicy(captchaScriptUrl);
  async function page(pathname: string): Promise<{ file: string; bytes: Buffer } | null> {
    let name: string;
    try { name = decodeURIComponent(pathname); } catch { return null; }
    let file = resolve(root, "." + name);
    if (file !== root && !file.startsWith(root + sep)) return null;
    if (!(await stat(file).then((s) => s.isFile(), () => false))) {
      if (extname(name)) return null;
      file = resolve(root, "index.html");
    }
    return readFile(file).then((bytes) => ({ file, bytes }), () => null);
  }

  return createServer(async (req, res) => {
    const method = req.method ?? "GET", target = req.url ?? "/";
    for (const [name, value] of Object.entries(SECURITY_HEADERS)) res.setHeader(name, value);
    let pathname: string;
    try {
      // A path starts with one slash: "//" would be read as a host, and "*" or a full address is not a path at all.
      if (!/^\/(?!\/)/.test(target)) throw new Error("not a path");
      pathname = new URL(target, "http://explorer").pathname;
    } catch {
      return void res.writeHead(400, { "content-type": "application/json" }).end(JSON.stringify({ error: "That is not a path." }));
    }
    try {
      if (pathname === "/rpc") {
        const send = (status: number, body: unknown, headers: Record<string, string> = {}) =>
          void res.writeHead(status, { ...JSON_TYPE, ...CORS, "cache-control": "no-store", ...headers }).end(JSON.stringify(body));
        if (!rpc) return send(404, { error: "The public RPC is off on this explorer." });
        if (method === "OPTIONS") return void res.writeHead(204, CORS).end();
        if (method !== "POST") return send(405, { error: "Use POST." }, { allow: "POST, OPTIONS" });
        const tooBig = () => send(413, { jsonrpc: "2.0", id: null, error: { code: -32600, message: "That request is too big." } }, { connection: "close" });
        if (Number(req.headers["content-length"] ?? 0) > RPC_MAX_BODY) return tooBig();
        const sent = await readBody(req, RPC_MAX_BODY);
        if (sent === null) return tooBig();
        try {
          const { status, body, headers } = await rpc.handler(sent, clientIp(req, rpc.ipHeader));
          return send(status, body, headers);
        } catch (e) {
          // A browser page gets an error it can read, with the headers that let it read it.
          console.error(`${method} ${pathname}: ${(e as Error).message}`);
          return send(200, { jsonrpc: "2.0", id: null, error: { code: -32603, message: "Something went wrong in the RPC. Try again in a moment." } });
        }
      }
      if (pathname === "/api/stream") {
        const fail = (status: number, error: string, headers: Record<string, string> = {}) =>
          void res.writeHead(status, { "content-type": "application/json", "cache-control": "no-store", ...headers }).end(JSON.stringify({ error }));
        if (!stream) return fail(404, "Live updates are off on this explorer.");
        if (method !== "GET") return fail(405, "Use GET.", { allow: "GET" });
        const topics = topicsOf(new URL(target, "http://explorer").searchParams.get("topics"));
        if (!topics) return fail(400, "topics is a list of blocks, txs, inflight and stats.");
        // The head goes out with the first byte: a stream that is refused is a plain 429, and one that is taken starts with its retry delay.
        let started = false;
        const open = () => {
          if (started) return;
          started = true;
          res.writeHead(200, { "content-type": "text/event-stream; charset=utf-8", "cache-control": "no-store, no-transform", "x-accel-buffering": "no", "x-content-type-options": "nosniff" });
          res.write("retry: 3000\n\n");
        };
        const sink = { write: (c: string) => { open(); res.write(c); }, backlog: () => res.writableLength, end: () => endWithin(res), destroy: () => void res.destroy() };
        const attached = stream.attach(clientIp(req, ipHeader), topics, lastIdOf(req.headers["last-event-id"]), sink);
        if (!attached.ok) return fail(429, attached.error, { "retry-after": "5" });
        req.socket.setNoDelay(true);
        req.socket.setTimeout(0);
        res.on("close", attached.detach);
        return void open();
      }
      if (pathname === "/api" || pathname === "/v2/api") {
        // The Etherscan door: its own rate, and its own answer when the client is over it (HTTP 200, as Etherscan gives, and a Retry-After). Any origin may read it, as
        // Etherscan's allows, and a big answer (a list is up to 10,000 rows) goes gzipped to a client that accepts it, off the event loop, as the REST routes' do.
        const send = async (status: number, body: unknown, headers: Record<string, string> = {}) => {
          const text = JSON.stringify(body);
          const out = { ...JSON_TYPE, ...ETHERSCAN_CORS, "cache-control": "no-store", vary: "accept-encoding", ...headers };
          if (text.length >= GZIP_FROM && /\bgzip\b/.test(String(req.headers["accept-encoding"] ?? ""))) {
            const zipped = await gzipAsync(text);
            return void res.writeHead(status, { ...out, "content-encoding": "gzip", "content-length": zipped.length }).end(method === "HEAD" ? undefined : zipped);
          }
          res.writeHead(status, out).end(text);
        };
        if (method === "OPTIONS") return void res.writeHead(204, ETHERSCAN_CORS).end();
        const ip = clientIp(req, ipHeader);
        const wait = limits.etherscan.take(ip);
        if (wait !== null) return await send(200, ETHERSCAN_REFUSED, retryAfter(wait));
        const query = new URL(target, "http://explorer").searchParams;
        let sent: string | undefined;
        if (method === "POST") {
          // The action may be in the form, so a body is read up to a verification's 500 KB; one that is not a verification may be no bigger than the other routes' bodies.
          const big = () => send(200, isProxy(query, undefined) ? proxyTooBig() : verificationTooBig(), { connection: "close" });
          if (Number(req.headers["content-length"] ?? 0) > MAX_VERIFY_BODY) return await big();
          const body = await readBody(req, MAX_VERIFY_BODY);
          if (body === null) return await big();
          if (body.length > MAX_BODY && !isVerification(query, body)) {
            // A proxy request may carry a contract creation (ethers sends eth_sendRawTransaction, eth_call and eth_estimateGas by POST), up to the public RPC's body limit; its refusal is a JSON-RPC error.
            if (!isProxy(query, body)) return await send(200, verificationTooBig(), { connection: "close" });
            if (body.length > MAX_PROXY_BODY) return await send(200, proxyTooBig(), { connection: "close" });
          }
          sent = body;
        }
        if (isVerification(query, sent)) {
          const later = limits.verification.take(ip);
          if (later !== null) return await send(200, verificationRefused(later), retryAfter(later));
        }
        const { status, body, headers } = await api(method, target, sent, ip);
        return await send(status, body, { ...headers });
      }
      // A block's STARK proof by its hash: raw bytes, immutable, with a rate of its own that the pages' REST rate does not share (and none for the confirmers' addresses, see proof-route.ts).
      const proofPath = PROOF_PATH.exec(pathname);
      if (proofPath) {
        if (!proofs) return void res.writeHead(404, { ...JSON_TYPE, "cache-control": "no-store" }).end(JSON.stringify({ error: "Serving proofs is off on this explorer." }));
        const answer = await proofs(method, proofPath[1]!, clientIp(req, ipHeader));
        if (answer.status === 200 && (method === "GET" || method === "HEAD") && matches(req.headers["if-none-match"], answer.headers.etag!)) {
          return void res.writeHead(304, { etag: answer.headers.etag!, "cache-control": answer.headers["cache-control"]!, "access-control-allow-origin": "*" }).end();
        }
        return void res.writeHead(answer.status, answer.headers).end(method === "HEAD" ? undefined : answer.body);
      }
      // The builder grant's two browser routes have a small rate of their own, on top of the REST rate: each return makes a call to GitHub with the app's secret. A browser is sent back to the page, not shown JSON.
      if (pathname === "/api/faucet/github/start" || pathname === "/api/faucet/github/callback") {
        const wait = limits.builder.take(clientIp(req, ipHeader));
        if (wait !== null) return void res.writeHead(302, { location: backTo("busy", { wait }), "cache-control": "no-store", "referrer-policy": "no-referrer" }).end();
      }
      // The pages' REST routes share one rate per client, and `/healthz` is in it: it answers the same as `/api/status` (reth and Canton on every call), so it must not be a way round the limit. The rate is far above any proxy's probe. A faucet request (`POST /api/faucet`) has the faucet's own limits, and the live stream its own count; `GET /api/faucet` and the ticket route read from reth, so they take a token like the rest.
      if (method === "OPTIONS" && FAUCET_ROUTE.test(pathname)) return void res.writeHead(204, ETHERSCAN_CORS).end();
      const cors = FAUCET_ROUTE.test(pathname) || (TX_RECORD.test(pathname) && (method === "GET" || method === "HEAD")) ? TX_CORS : {};
      if ((pathname.startsWith("/api/") && !(method === "POST" && pathname === "/api/faucet")) || pathname === "/healthz") {
        const wait = limits.rest.take(clientIp(req, ipHeader));
        if (wait !== null) return void res.writeHead(429, { ...JSON_TYPE, ...cors, "cache-control": "no-store", ...retryAfter(wait) }).end(JSON.stringify({ error: REST_REFUSED(wait) }));
      }
      if (pathname.startsWith("/api/") || pathname === "/healthz") {
        const sent = method === "POST" ? await readBody(req, pathname === "/api/verify" ? VERIFY_BODY_MAX : pathname === "/api/faucet" ? FAUCET_BODY_MAX : MAX_BODY) : undefined;
        if (sent === null) return void res.writeHead(413, { "content-type": "application/json", connection: "close", ...cors }).end(JSON.stringify({ error: "That request is too big." }));
        const { status, body, headers } = await api(method, target, sent, clientIp(req, ipHeader), req.headers.cookie, req.headers["sec-fetch-site"], req.headers["sec-fetch-mode"]);
        const text = textOf(body);
        // An answer that names its cache rule (and a validator) may be cached; it is revalidated cheaply with If-None-Match. Anything else is never cached.
        // A big answer (a block's record is about 0.35 MB of hex) goes gzipped to a client that accepts it, off the event loop; the gzip form has its own tag.
        const out: Record<string, string> = { "cache-control": "no-store", "content-type": "application/json", ...headers, ...cors };
        const zip = text.length >= GZIP_FROM && /\bgzip\b/.test(String(req.headers["accept-encoding"] ?? ""));
        if (zip && out.etag) out.etag = out.etag.replace(/"$/, '-gz"');
        if (status === 200 && out.etag && (method === "GET" || method === "HEAD") && matches(req.headers["if-none-match"], out.etag)) {
          return void res.writeHead(304, { ...cors, etag: out.etag, "cache-control": out["cache-control"] as string, vary: "accept-encoding" }).end();
        }
        if (zip) {
          const zipped = await gzipAsync(text);
          return void res.writeHead(status, { ...out, "content-encoding": "gzip", vary: "accept-encoding", "content-length": zipped.length }).end(method === "HEAD" ? undefined : zipped);
        }
        res.writeHead(status, { ...out, vary: "accept-encoding" }).end(text);
      } else if (method !== "GET" && method !== "HEAD") {
        res.writeHead(405, { allow: "GET, HEAD" }).end();
      } else {
        const found = await page(pathname);
        if (!found) return void res.writeHead(404, { "content-type": "text/plain" }).end("Not found");
        res.writeHead(200, { "content-type": TYPES[extname(found.file)] ?? "application/octet-stream", "content-length": found.bytes.length, "x-content-type-options": "nosniff", ...(extname(found.file) === ".html" ? { "content-security-policy": csp } : {}), ...(ICONS.has(pathname) ? { "cache-control": "public, max-age=86400" } : {}) }).end(method === "HEAD" ? undefined : found.bytes);
      }
    } catch (e) {
      console.error(`${method} ${pathname}: ${(e as Error).message}`);
      res.writeHead(500, { "content-type": "application/json" }).end(JSON.stringify({ error: "Something went wrong in the explorer." }));
    }
  });
}
