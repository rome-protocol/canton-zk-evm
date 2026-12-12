import { hostname } from "node:os";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { createApi } from "./api.ts";
import { createApiHealth } from "./api-health.ts";
import { loadAsnTable } from "./asn.ts";
import { ChainDbError, createFinalBlocks } from "./chain-db.ts";
import { ConfigError, loadConfig } from "./config.ts";
import { randomBytes } from "node:crypto";
import { createFaucet, loadFaucetKey } from "./faucet.ts";
import { loadBuilder } from "./faucet-builder.ts";
import { clientHasher, loadClientKey } from "./faucet-store.ts";
import { createVerifyApi } from "./verifier/api.ts";
import { JobQueue } from "./verifier/jobs.ts";
import { createHttpServer } from "./http.ts";
import { createProofRoute } from "./proof-route.ts";
import { ledgerFromConfig } from "./ledger-config.ts";
import { createPublicRpc } from "./public-rpc.ts";
import { createLegCheck } from "./leg-check.ts";
import { createReth } from "./reth.ts";
import { createRwaRest } from "./rest/rwa-rest.ts";
import { createQuantumRest } from "./rest/quantum-rest.ts";
import { remoteCaller } from "./rwa/reads.ts";
import { createStreamHub, startStreamTimers } from "./rest/stream.ts";
import { createStreamSource } from "./rest/stream-source.ts";
import { onShutdown } from "./shutdown.ts";
import { openStorage } from "./storage.ts";
import { createTracker } from "./tracker.ts";

try {
  const config = loadConfig();
  // The limits by network read the IP-to-AS data file once, here: a missing or wrong file stops the server at start. Without either limit nothing is read.
  const asn = config.faucet.blockedAsns.length > 0 || config.faucet.perAsnPerHour > 0 ? loadAsnTable(config.faucet.asnDataFile!) : null;
  if (asn) console.log(`explorer: network data of ${asn.date}, ${asn.ranges} ranges`);
  // The database holds the chain the indexer wrote, which the block and transaction pages read, and the tracker's and the faucet's state; the old files are imported once.
  const storage = await openStorage(config);
  const chain = storage.chain;
  if (!chain) throw new ConfigError("the explorer reads blocks and transactions from its database, which the indexer fills: set EXPLORER_DATABASE_URL, or EXPLORER_DB_PASSWORD_FILE with its parts");
  const reth = createReth(config.rethUrl, config.rpcTimeoutMs);
  const ledger = ledgerFromConfig(config);
  const index = createFinalBlocks(chain);
  const tracker = createTracker({ reth, index, file: config.tracker.file, ...storage.tracker, max: config.tracker.max, maxBytes: config.tracker.maxBytes, maxPerSender: config.tracker.perSender, maxPendingMs: config.tracker.maxPendingMinutes * 60000, pollMs: config.pollMs });
  // The Quantum Safe page: where the chain has a post-quantum deployment (and EXPLORER_QUANTUM is not 0), read from the accounts and operations the indexer counts; otherwise the route does not exist.
  const quantum = config.quantum && storage.pool
    ? createQuantumRest(async (sql, values) => {
      try {
        return (await storage.pool!.query(sql, values)).rows;
      } catch (e) {
        throw new ChainDbError(`the database cannot be read: ${(e as Error).message}`);
      }
    })
    : undefined;
  const faucet = createFaucet({ ...config.faucet, captcha: config.captcha, key: loadFaucetKey(config.faucet.keyFile), builder: loadBuilder(config.faucet.keyFile ? config.faucet.github : null, config.faucet.clientKeyFile, loadClientKey), ...(quantum && config.faucet.quantumAmountWei !== undefined ? { quantum: { amountWei: config.faucet.quantumAmountWei, accounts: quantum } } : {}), network: asn && { asnOf: (ip) => asn.lookup(ip), blocked: new Set(config.faucet.blockedAsns), perHour: config.faucet.perAsnPerHour }, ...storage.faucet, chainId: config.chainId, reth, tracker });
  const rpc = config.publicRpc.on
    ? { handler: createPublicRpc({ rethUrl: config.rethUrl, timeoutMs: config.rpcTimeoutMs, chainId: config.chainId, ratePerMinute: config.publicRpc.ratePerMinute, minTipWei: config.publicRpc.minTipWei, sendsPerHour: config.publicRpc.sendsPerHour, sendBurst: config.publicRpc.sendBurst, heavyConcurrency: config.publicRpc.heavyConcurrency, heavyQueue: config.publicRpc.heavyQueue, tracker, legCheck: config.publicRpc.legCheckUrl ? createLegCheck(config.publicRpc.legCheckUrl) : undefined }), ipHeader: config.publicRpc.trustedIpHeader }
    : undefined;
  const dist = process.env.EXPLORER_DIST || resolve(fileURLToPath(new URL(".", import.meta.url)), "../dist");
  // Verification (design 6.3): the routes are always registered with a database, and answer 503 until a verifier role is running. A client's address is kept only as a keyed hash,
  // with the faucet's key when there is one and otherwise a key made for this run.
  const verify = storage.pool ? createVerifyApi({ pool: storage.pool, queue: new JobQueue(storage.pool), clientHash: clientHasher(config.faucet.clientKeyFile ? loadClientKey(config.faucet.clientKeyFile) : randomBytes(32)), probe: { storageAt: reth.storageAt, call: reth.callAt, code: reth.codeAt } }) : undefined;
  // Each API instance writes its own health rows (design 6.5). The name is EXPLORER_INSTANCE, or the host's name.
  const health = storage.healthPool ? createApiHealth({ pool: storage.healthPool, instance: (process.env.EXPLORER_INSTANCE || hostname()).replace(/[^A-Za-z0-9_.-]/g, "-").slice(0, 60), reth, ledger, faucet, tracker, ...(asn ? { networkData: { date: asn.date, dateMs: asn.dateMs, ranges: asn.ranges } } : {}) }) : undefined;
  // The ERC-3643 view (EXPLORER_RWA): off, there is nothing to read and the routes do not exist. Ostia is read through reth at the block the view is made for, other chains with eth_call only.
  const rwa = config.rwa.on && storage.pool
    ? createRwaRest({
      rwa: config.rwa, chainName: config.chainName, ostia: (block) => (to, data) => reth.callAt(to, data, block), remote: (url) => remoteCaller(url, config.rpcTimeoutMs),
      query: async (sql, values) => {
        try {
          return (await storage.pool!.query(sql, values)).rows;
        } catch (e) {
          throw new ChainDbError(`the database cannot be read: ${(e as Error).message}`);
        }
      },
    })
    : undefined;
  // The proof route (PROOF_SOURCE): a block's STARK proof by its hash, from the archive; off without a source.
  const proofs = config.proof ? createProofRoute(config.proof) : undefined;
  const api = createApi({ config, ...(proofs ? { proofs: true } : {}), ...(rwa ? { rwa } : {}), ...(quantum ? { quantum } : {}), ...(rpc ? { rpc: rpc.handler } : {}), ...(verify ? { verify } : {}), reth, ledger, chain, faucet, tracker, ...(health ? { health } : {}), ...(storage.chainRest ? { rest: storage.chainRest } : {}), ...(storage.accountRest ? { accounts: storage.accountRest } : {}), ...(storage.etherscanRest ? { etherscanRest: storage.etherscanRest } : {}), ...(storage.statsRest ? { stats: storage.statsRest } : {}), live: Boolean(storage.pool && config.database) });
  // Live updates (design 6.4): the indexer's NOTIFY, heard on a connection of its own, told to the clients of GET /api/stream.
  const hub = createStreamHub();
  const source = storage.pool && config.database
    ? createStreamSource({ pool: storage.pool, connection: config.database, hub, inflight: async () => (await api("GET", "/api/in-flight")).body })
    : null;
  const server = createHttpServer(api, dist, rpc, config.publicRpc.trustedIpHeader, source ? hub : undefined, undefined, config.captcha?.scriptUrl ?? null, proofs);
  await Promise.all([tracker.ready(), faucet.ready()]);
  server.listen(config.port, config.host, () => {
    console.log(`explorer for ${config.chainName} listening on http://${config.host}:${config.port}`);
    tracker.start();
    faucet.start();
    void source?.start();
    health?.start();
  });
  const stopTimers = startStreamTimers(hub);
  onShutdown({ stop: [() => health?.stop(), () => faucet.stop(), () => tracker.stop(), () => hub.close(), stopTimers], server, tracker, also: [faucet], release: [() => faucet.close(), () => tracker.close(), async () => void (await source?.stop()), () => storage.close()] });
} catch (e) {
  if (!(e instanceof ConfigError)) throw e;
  console.error(`explorer: ${e.message}`);
  process.exit(1);
}
