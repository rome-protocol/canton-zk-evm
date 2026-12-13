import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

const RUN = resolve(import.meta.dirname, "../run.sh");
// The tests job runs in the pinned Node image, which has no bash. tests/demo_explorer_static.sh runs the same checks of run.sh on the host.
const HAS_BASH = spawnSync("bash", ["-c", "true"]).status === 0;
let state: string;
beforeEach(() => {
  state = mkdtempSync(join(tmpdir(), "run-sh-"));
  mkdirSync(join(state, "canton"), { recursive: true });
  writeFileSync(join(state, "canton", "parties.env"), "READER_PARTY=reader::1220abcd\n");
  // What network/make-state.sh and network/explorer-db.sh leave in a run's state folder, as tests/demo_explorer_static.sh writes them: start needs both.
  writeFileSync(join(state, "genesis.json"), '{"alloc":{}}\n');
  writeFileSync(join(state, "explorer-db.env"), "POSTGRES_PASSWORD=x\n");
});
afterEach(() => rmSync(state, { recursive: true, force: true }));

/** The Docker command `run.sh start` would run for the explorer (the indexer's is the one before it). Nothing is run: EXPLORER_DRY_RUN=1 prints it. */
function start(env: Record<string, string> = {}): string {
  const r = spawnSync("bash", [RUN, "start"], {
    encoding: "utf8",
    env: { PATH: process.env.PATH ?? "", HOME: process.env.HOME ?? "", EXPLORER_DRY_RUN: "1", CZE_STATE_DIR: state, ...env },
  });
  expect(r.status, `${r.error ?? ""} ${r.signal ?? ""} ${r.stderr}`).toBe(0);
  return r.stdout.split("\n").find((l) => l.startsWith("docker run -d") && l.includes("--name cze-explorer ")) ?? "";
}

/** The Docker command for the indexer, the one that reads the producer's journal. */
function indexerCommand(env: Record<string, string> = {}): { cmd: string; stderr: string } {
  const r = spawnSync("bash", [RUN, "start"], {
    encoding: "utf8",
    env: { PATH: process.env.PATH ?? "", HOME: process.env.HOME ?? "", EXPLORER_DRY_RUN: "1", CZE_STATE_DIR: state, ...env },
  });
  expect(r.status, `${r.error ?? ""} ${r.signal ?? ""} ${r.stderr}`).toBe(0);
  return { cmd: r.stdout.split("\n").find((l) => l.startsWith("docker run -d") && l.includes("--name cze-explorer-indexer ")) ?? "", stderr: r.stderr };
}

describe.skipIf(!HAS_BASH)("explorer/run.sh start", () => {
  it("gives the indexer the producer's work folder read-only, with its journal and status file named, when the folder is there", () => {
    mkdirSync(join(state, "builder"));
    const { cmd, stderr } = indexerCommand();
    expect(cmd).toContain(` -v ${join(state, "builder")}:/run/explorer/producer:ro`);
    expect(cmd).toContain(" -e JOURNAL_DIR=/run/explorer/producer/journal");
    expect(cmd).toContain(" -e PRODUCER_STATUS_FILE=/run/explorer/producer/status.json");
    expect(stderr).not.toContain("producer work folder");
    // CZE_WORK_DIR names another folder, as it does for the builder
    const other = mkdtempSync(join(tmpdir(), "run-sh-work-"));
    try {
      expect(indexerCommand({ CZE_WORK_DIR: other }).cmd).toContain(` -v ${other}:/run/explorer/producer:ro`);
    } finally {
      rmSync(other, { recursive: true, force: true });
    }
  });

  it("mounts the genesis reth runs read-only into the explorer as it does into the indexer, with GENESIS_FILE naming it inside, for the ML-DSA prices", () => {
    const mount = ` -v ${join(state, "genesis.json")}:/run/explorer/genesis.json:ro -e GENESIS_FILE=/run/explorer/genesis.json`;
    expect(start()).toContain(mount);
    expect(indexerCommand().cmd).toContain(mount);
    const other = join(state, "other-genesis.json");
    writeFileSync(other, '{"alloc":{}}\n');
    expect(start({ GENESIS_FILE: other })).toContain(` -v ${other}:/run/explorer/other-genesis.json:ro -e GENESIS_FILE=/run/explorer/other-genesis.json`);
  });

  it("passes LOST_SINCE on to the explorer when it is set, and not otherwise", () => {
    expect(start()).not.toContain("LOST_SINCE");
    expect(start({ LOST_SINCE: "2026-11-17T00:00:00Z" })).toContain(" -e LOST_SINCE=2026-11-17T00:00:00Z");
  });

  it("gives the explorer the producer's work folder read-only with its status file named (for the deposit minimum), and no journal, when the folder is there", () => {
    expect(start()).not.toContain("/run/explorer/producer");
    expect(start()).not.toContain("CUSTODY_LIMITS_FILE");
    expect(start()).not.toContain("PAID_PATH_FILE");
    mkdirSync(join(state, "builder"));
    const cmd = start();
    expect(cmd).toContain(` -v ${join(state, "builder")}:/run/explorer/producer:ro`);
    expect(cmd).toContain(" -e PRODUCER_STATUS_FILE=/run/explorer/producer/status.json");
    expect(cmd).toContain(" -e CUSTODY_LIMITS_FILE=/run/explorer/producer/custody-limits.json");
    expect(cmd).toContain(" -e PAID_PATH_FILE=/run/explorer/producer/buy-status.json");
    expect(cmd).not.toContain("JOURNAL_DIR");
  });

  it("gives the indexer, and only the indexer, the gateway party and its token file for the custody read, the file mounted read-only and its value never on the command", () => {
    const file = join(state, "gateway.token");
    writeFileSync(file, "tok.secret-value-for-the-test\n", { mode: 0o600 });
    const env = { GATEWAY_PARTY: "gateway::1220cd", GATEWAY_LEDGER_TOKEN_FILE: file, CUSTODY_MS: "5000", CUSTODY_LIMIT: "150", CUSTODY_HELD: "1" };
    const cmd = indexerCommand(env).cmd;
    expect(cmd).toContain(" -e GATEWAY_PARTY=gateway::1220cd");
    expect(cmd).toContain(` -v ${file}:/run/explorer/gateway-ledger-token:ro -e GATEWAY_LEDGER_TOKEN_FILE=/run/explorer/gateway-ledger-token`);
    expect(cmd).toContain(" -e CUSTODY_MS=5000");
    expect(cmd).toContain(" -e CUSTODY_LIMIT=150");
    expect(cmd).toContain(" -e CUSTODY_HELD=1");
    expect(indexerCommand({ GATEWAY_PARTY: "gateway::1220cd", GATEWAY_LEDGER_TOKEN_FILE: file }).cmd).not.toContain("CUSTODY_HELD");
    expect(start(env)).not.toContain("CUSTODY_HELD");
    expect(cmd).not.toContain("secret-value");
    // Neither is set for the explorer's own container, which never reads as the gateway.
    expect(start(env)).not.toContain("GATEWAY_PARTY");
    expect(start(env)).not.toContain("gateway.token");
    expect(start(env)).not.toContain("gateway-ledger-token");
    expect(indexerCommand().cmd).not.toContain("GATEWAY_PARTY");
  });

  it("passes the limits of the soft-confirmation row to the indexer, and only when they are set", () => {
    const cmd = indexerCommand({ SOFT_UNDONE_BLOCKS_PER_DAY: "3", SOFT_CONFIRM_P99_MS: "45000", SOFT_RERUN_FAILED_PER_DAY: "1", SOFT_UNDO_EVENTS_PER_HOUR: "5" }).cmd;
    expect(cmd).toContain(" -e SOFT_UNDONE_BLOCKS_PER_DAY=3");
    expect(cmd).toContain(" -e SOFT_CONFIRM_P99_MS=45000");
    expect(cmd).toContain(" -e SOFT_RERUN_FAILED_PER_DAY=1");
    expect(cmd).toContain(" -e SOFT_UNDO_EVENTS_PER_HOUR=5");
    expect(indexerCommand().cmd).not.toContain("SOFT_");
    expect(start({ SOFT_CONFIRM_P99_MS: "45000" })).not.toContain("SOFT_");
  });

  it("mounts the gateway's token under a name of its own, so a reader's token file of the same name cannot take its place", () => {
    const a = join(state, "reader"), b = join(state, "gateway");
    mkdirSync(a); mkdirSync(b);
    writeFileSync(join(a, "token"), "tok.reader\n", { mode: 0o600 });
    writeFileSync(join(b, "token"), "tok.gateway\n", { mode: 0o600 });
    const cmd = indexerCommand({ LEDGER_TOKEN_FILE: join(a, "token"), GATEWAY_PARTY: "gateway::1220cd", GATEWAY_LEDGER_TOKEN_FILE: join(b, "token") }).cmd;
    const mounts = [...cmd.matchAll(/ -v \S+:(\/run\/explorer\/\S+):ro/g)].map((m) => m[1]);
    expect(mounts).toContain("/run/explorer/token");
    expect(mounts).toContain("/run/explorer/gateway-ledger-token");
    expect(new Set(mounts).size).toBe(mounts.length);
  });

  it("starts the indexer without a journal, and says so, when the producer has no work folder", () => {
    const { cmd, stderr } = indexerCommand();
    expect(cmd).not.toContain("JOURNAL_DIR");
    expect(cmd).not.toContain("/run/explorer/producer");
    expect(stderr).toContain("no producer work folder");
  });

  it("passes the public RPC's and the tracker's settings to the container when they are set", () => {
    const cmd = start({
      PUBLIC_RPC: "1", RPC_RATE_PER_MINUTE: "120", RPC_MIN_TIP_WEI: "10000000000000", RPC_SEND_PER_HOUR: "20", RPC_SEND_BURST: "10", RPC_HEAVY_CONCURRENCY: "6", RPC_HEAVY_QUEUE: "10", TRUSTED_IP_HEADER: "x-real-ip", TRACKER_MAX: "500", TRACKER_MAX_BYTES: "4096", TRACKER_PER_SENDER: "8", TRACKER_MAX_PENDING_MINUTES: "30",
    });
    for (const flag of ["PUBLIC_RPC=1", "RPC_RATE_PER_MINUTE=120", "RPC_MIN_TIP_WEI=10000000000000", "RPC_SEND_PER_HOUR=20", "RPC_SEND_BURST=10", "RPC_HEAVY_CONCURRENCY=6", "RPC_HEAVY_QUEUE=10", "TRUSTED_IP_HEADER=x-real-ip", "TRACKER_MAX=500", "TRACKER_MAX_BYTES=4096", "TRACKER_PER_SENDER=8", "TRACKER_MAX_PENDING_MINUTES=30"]) {
      expect(cmd).toContain(` -e ${flag}`);
    }
  });

  it("leaves them out when they are not set, so the explorer's own defaults and the RPC being off stand", () => {
    const cmd = start();
    for (const name of ["PUBLIC_RPC", "RPC_RATE_PER_MINUTE", "RPC_MIN_TIP_WEI", "RPC_SEND_PER_HOUR", "RPC_SEND_BURST", "RPC_HEAVY_CONCURRENCY", "RPC_HEAVY_QUEUE", "TRUSTED_IP_HEADER", "TRACKER_MAX", "TRACKER_MAX_BYTES", "TRACKER_PER_SENDER", "TRACKER_MAX_PENDING_MINUTES"]) {
      expect(cmd).not.toContain(`-e ${name}=`);
    }
  });

  it("passes the addresses of the Swap and Bridge sites to the explorer when they are set, and leaves them out when they are not", () => {
    const swap = "https://swap.ostia.testnet.romeprotocol.xyz", bridge = "https://bridge.ostia.testnet.romeprotocol.xyz";
    const cmd = start({ SWAP_URL: swap, BRIDGE_URL: bridge });
    expect(cmd).toContain(` -e SWAP_URL=${swap}`);
    expect(cmd).toContain(` -e BRIDGE_URL=${bridge}`);
    expect(start()).not.toContain("SWAP_URL");
    expect(start()).not.toContain("BRIDGE_URL");
  });

  it("passes the token logos setting to the explorer when it is set, and leaves it out when it is not", () => {
    const logos = JSON.stringify({ [`0x${"3a".repeat(20)}`]: "cc", native: "ostia" });
    expect(start({ EXPLORER_TOKEN_LOGOS: logos })).toContain(` -e EXPLORER_TOKEN_LOGOS=${logos}`);
    expect(start()).not.toContain("EXPLORER_TOKEN_LOGOS");
  });

  it("passes the ERC-3643 view's two settings to the explorer when they are set, and leaves them out when they are not", () => {
    const assets = JSON.stringify([{ token: `0x${"01".repeat(20)}`, gate: `0x${"02".repeat(20)}` }]);
    const cmd = start({ EXPLORER_RWA: "1", EXPLORER_RWA_ASSETS: assets });
    expect(cmd).toContain(" -e EXPLORER_RWA=1");
    expect(cmd).toContain(` -e EXPLORER_RWA_ASSETS=${assets}`);
    expect(start()).not.toContain("EXPLORER_RWA");
  });

  it("gives the explorer container no setting of the Bridge site: the origin is built into the pages", () => {
    const site = "https://bridge.ostia.testnet.romeprotocol.xyz";
    const env = { VITE_BRIDGE_ORIGIN: site, BRIDGE_ORIGIN: site, ACCOUNTS_HEALTH_URL: "http://127.0.0.1:8081/healthz" };
    for (const cmd of [start(env), indexerCommand(env).cmd]) for (const name of ["BRIDGE_ORIGIN", "ACCOUNTS_HEALTH_URL"]) expect(cmd).not.toContain(name);
  });

  it("keeps the filesystem read-only and gives the tracker one writable folder in the state, with TRACKER_FILE inside it", () => {
    const cmd = start();
    expect(cmd).toContain("--read-only");
    expect(cmd).toContain(` -v ${state}/explorer:/var/lib/explorer `);
    expect(cmd).toContain(" -e TRACKER_FILE=/var/lib/explorer/tracker.json");
    expect(cmd).not.toContain(":ro -e TRACKER_FILE"); // not a read-only mount
    expect(existsSync(join(state, "explorer"))).toBe(false); // a dry run makes nothing
  });

  it("takes the caller's TRACKER_FILE when one is given", () => {
    expect(start({ TRACKER_FILE: "/var/lib/explorer/list.json" })).toContain(" -e TRACKER_FILE=/var/lib/explorer/list.json");
  });

  it("starts no verifier unless EXPLORER_VERIFIER=1, and stops one that an earlier run left", () => {
    const r = spawnSync("bash", [RUN, "start"], { encoding: "utf8", env: { PATH: process.env.PATH ?? "", HOME: process.env.HOME ?? "", EXPLORER_DRY_RUN: "1", CZE_STATE_DIR: state, SOLC_LIST_URL: "https://lists.example/list.json" } });
    expect(r.status, r.stderr).toBe(0);
    const lines = r.stdout.split("\n");
    expect(lines.some((l) => l.includes("server/verifier/cli.ts"))).toBe(false);
    expect(lines).toContain("docker stop -t 90 cze-explorer-verifier");
  });

  it("starts the verifier with the pinned image, its own cache folder, the Docker program and socket, and the project's contact, when EXPLORER_VERIFIER=1", () => {
    const r = spawnSync("bash", [RUN, "start"], {
      encoding: "utf8",
      env: { PATH: process.env.PATH ?? "", HOME: process.env.HOME ?? "", EXPLORER_DRY_RUN: "1", CZE_STATE_DIR: state, EXPLORER_VERIFIER: "1", SOLC_LIST_URL: "https://lists.example/list.json", SOLC_TIMEOUT_MS: "30000", EXPLORER_DB_HOST: "10.1.2.3" },
    });
    expect(r.status, r.stderr).toBe(0);
    const cmd = r.stdout.split("\n").find((l) => l.includes("--name cze-explorer-verifier ")) ?? "";
    const pins = Object.fromEntries(readFileSync(resolve(import.meta.dirname, "../../PINS"), "utf8").split("\n").filter((l) => /^[A-Z_0-9]+=/.test(l)).map((l) => [l.split("=")[0], l.slice(l.indexOf("=") + 1)]));
    expect(cmd).toContain("--read-only");
    expect(cmd).toContain("--cap-drop ALL");
    expect(cmd).toContain(" --group-add ");
    expect(cmd).toContain(" -v /var/run/docker.sock:/var/run/docker.sock");
    expect(cmd).toContain(` -v ${join(state, "explorer-verifier", "bin", "docker")}:/usr/local/bin/docker:ro`);
    expect(cmd).toContain(` -v ${join(state, "explorer-verifier", "solc")}:${join(state, "explorer-verifier", "solc")}`);
    expect(cmd).toContain(` -e SOLC_CACHE_DIR=${join(state, "explorer-verifier", "solc")}`);
    expect(cmd).toContain(` -e SANDBOX_IMAGE=${pins.SOLC_SANDBOX_IMAGE}`);
    expect(cmd).toContain(" -e SOLC_LIST_URL=https://lists.example/list.json");
    expect(cmd).toContain(" -e OUTSIDE_USER_AGENT=Rome Protocol rome@romeprotocol.com");
    expect(cmd).toContain(" -e SOLC_TIMEOUT_MS=30000");
    // the gateway's source is seeded by the operator's verifier: its address and compiler from PINS, its source from the image
    expect(cmd).toContain(` -e GATEWAY_ADDRESS=${pins.GATEWAY_ADDRESS}`);
    expect(cmd).toContain(" -e GATEWAY_SOURCE_FILE=/repo/gateway/Gateway.sol");
    expect(cmd).toContain(` -e GATEWAY_COMPILER=${pins.SOLC_VERSION}`);
    expect(cmd).toContain(" -e EXPLORER_DB_HOST=10.1.2.3");
    expect(cmd.trim().endsWith("node server/verifier/cli.ts")).toBe(true);
    // the old verifier is stopped before the new one starts
    const lines = r.stdout.split("\n");
    expect(lines.indexOf("docker stop -t 60 cze-explorer-verifier")).toBeLessThan(lines.indexOf(cmd));
  });

  it("refuses to start the verifier without the compiler list's address", () => {
    const r = spawnSync("bash", [RUN, "start"], { encoding: "utf8", env: { PATH: process.env.PATH ?? "", HOME: process.env.HOME ?? "", EXPLORER_DRY_RUN: "1", CZE_STATE_DIR: state, EXPLORER_VERIFIER: "1" } });
    expect(r.status).toBe(1);
    expect(r.stderr).toContain("SOLC_LIST_URL");
  });

  it("stops the old container gracefully before it starts the new one, never with rm -f (SIGKILL)", () => {
    const r = spawnSync("bash", [RUN, "start"], {
      encoding: "utf8",
      env: { PATH: process.env.PATH ?? "", HOME: process.env.HOME ?? "", EXPLORER_DRY_RUN: "1", CZE_STATE_DIR: state },
    });
    expect(r.status, r.stderr).toBe(0);
    const lines = r.stdout.split("\n").filter((l) => l.startsWith("docker "));
    const stopAt = lines.findIndex((l) => /^docker stop -t 30 /.test(l));
    const runAt = lines.findIndex((l) => l.startsWith("docker run -d") && l.includes("--name cze-explorer "));
    expect(stopAt).toBeGreaterThanOrEqual(0);
    expect(stopAt).toBeLessThan(runAt);
    expect(lines.some((l) => /^docker rm /.test(l) && !/ -f/.test(l))).toBe(true);
    expect(lines.some((l) => /^docker rm .*-f/.test(l))).toBe(false);
  });
});

describe.skipIf(!HAS_BASH)("explorer/run.sh stop", () => {
  const stop = () =>
    spawnSync("bash", [RUN, "stop"], {
      encoding: "utf8",
      env: { PATH: process.env.PATH ?? "", HOME: process.env.HOME ?? "", EXPLORER_DRY_RUN: "1", CZE_STATE_DIR: state },
    });

  it("lets the explorer and the indexer finish (docker stop -t 30), then removes the containers without -f", () => {
    const r = stop();
    expect(r.status, r.stderr).toBe(0);
    const lines = r.stdout.split("\n").filter((l) => l.startsWith("docker "));
    expect(lines).toEqual(["docker stop -t 30 cze-explorer", "docker rm cze-explorer", "docker stop -t 30 cze-explorer-indexer", "docker rm cze-explorer-indexer", "docker stop -t 90 cze-explorer-verifier", "docker rm cze-explorer-verifier"]);
  });

  it("removes the database it started when the network is not persistent, and keeps it when the network is", () => {
    expect(stop().stdout).toContain("network/explorer-db.sh wipe");
    writeFileSync(join(state, "persist.env"), "CZE_PERSIST=1\n");
    expect(stop().stdout).not.toContain("explorer-db.sh wipe");
  });
});

describe.skipIf(!HAS_BASH)("explorer/run.sh build", () => {
  const build = (env: Record<string, string> = {}) => {
    const r = spawnSync("bash", [RUN, "build"], {
      encoding: "utf8",
      env: { PATH: process.env.PATH ?? "", HOME: process.env.HOME ?? "", EXPLORER_DRY_RUN: "1", CZE_STATE_DIR: state, ...env },
    });
    expect(r.status, r.stderr).toBe(0);
    return r.stdout.split("\n").find((l) => l.startsWith("docker build")) ?? "";
  };

  it("builds the pages with the network the server is told it runs on, unless the build is given its own name", () => {
    expect(build()).not.toContain("VITE_NETWORK_NAME");
    expect(build({ NETWORK_NAME: "TestNet", VITE_SITE_ORIGIN: "https://ostia.testnet.romeprotocol.xyz" })).toContain("--build-arg VITE_NETWORK_NAME=TestNet");
    expect(build({ NETWORK_NAME: "TestNet", VITE_NETWORK_NAME: "Other" })).toContain("--build-arg VITE_NETWORK_NAME=Other");
  });

  it("builds the pages with the Bridge site's origin when one is set, from either setting, and without it when not", () => {
    const site = "https://bridge.ostia.testnet.romeprotocol.xyz";
    expect(build()).not.toContain("VITE_BRIDGE_ORIGIN");
    expect(build({ VITE_BRIDGE_ORIGIN: site })).toContain(`--build-arg VITE_BRIDGE_ORIGIN=${site}`);
    expect(build({ BRIDGE_ORIGIN: site })).toContain(`--build-arg VITE_BRIDGE_ORIGIN=${site}`);
  });

  it("copies the direct-signing account's template file into the image, where the server reads it", () => {
    const dockerfile = readFileSync(resolve(import.meta.dirname, "../Dockerfile"), "utf8");
    expect(dockerfile).toContain("COPY accounts/direct/template.json /repo/accounts/direct/template.json");
  });

  it("has an argument in the Dockerfile for the Bridge site's origin, and copies no Bridge page", () => {
    const dockerfile = readFileSync(resolve(import.meta.dirname, "../Dockerfile"), "utf8");
    expect(dockerfile).toContain("ARG VITE_BRIDGE_ORIGIN=");
    expect(dockerfile).toMatch(/COPY explorer\/index\.html explorer\/tsconfig\.json /);
    expect(dockerfile).not.toContain("bridge.html");
  });
});

/** The Docker commands (and the lines run.sh prints for the database) of one call of run.sh, nothing run: EXPLORER_DRY_RUN=1 prints them. */
function dry(args: string[], env: Record<string, string> = {}) {
  const r = spawnSync("bash", [RUN, ...args], {
    encoding: "utf8",
    env: { PATH: process.env.PATH ?? "", HOME: process.env.HOME ?? "", EXPLORER_DRY_RUN: "1", CZE_STATE_DIR: state, ...env },
  });
  return { status: r.status, stderr: r.stderr, lines: r.stdout.split("\n").filter((l) => l.startsWith("docker ") || l.startsWith("network/")) };
}
/** A command that stops, removes or starts the container named cze-explorer (the image has that name too, so a bare match would find it). */
const MAIN_EXPLORER = /^docker (stop -t \d+|rm) cze-explorer$|^docker run -d .*--name cze-explorer /m;
const kind = (l: string): string =>
  /^docker run --rm .* node server\/db\/cli\.ts migrate$/.test(l) ? "migrate"
  : /^docker run -d .*--name (\S+) /.exec(l)?.[1] ?? l.replace(/^docker (stop|rm)( -t \d+)? /, "$1 ");

describe.skipIf(!HAS_BASH)("explorer/run.sh workers and api", () => {
  it("start does what it did: the image built, the migration, the old indexer out and the new one in, the old verifier out, the old explorer out and the new one in, in that order", () => {
    const r = dry(["start"]);
    expect(r.status, r.stderr).toBe(0);
    expect(r.lines[0]).toMatch(/^docker build /);
    expect(r.lines.slice(1).map(kind)).toEqual([
      "migrate", "stop cze-explorer-indexer", "rm cze-explorer-indexer", "cze-explorer-indexer", "stop cze-explorer-verifier", "rm cze-explorer-verifier",
      "stop cze-explorer", "rm cze-explorer", "cze-explorer",
    ]);
  });

  it("workers is the first half of start, to the letter, and touches no explorer container", () => {
    const all = dry(["start"]).lines.slice(1), w = dry(["workers"]);
    expect(w.status, w.stderr).toBe(0);
    expect(w.lines).toEqual(all.slice(0, 6));
    expect(w.lines.join("\n")).not.toMatch(MAIN_EXPLORER);
    expect(w.lines.map(kind)[0]).toBe("migrate");
  });

  it("api is the second half of start, to the letter: the explorer container alone, with no migration and no indexer or verifier touched", () => {
    const all = dry(["start"]).lines.slice(1), a = dry(["api"]);
    expect(a.status, a.stderr).toBe(0);
    expect(a.lines).toEqual(all.slice(6));
    expect(a.lines.map(kind)).toEqual(["stop cze-explorer", "rm cze-explorer", "cze-explorer"]);
    expect(a.lines.join("\n")).not.toContain("migrate");
    expect(a.lines.join("\n")).not.toContain("indexer");
    expect(a.lines.join("\n")).not.toContain("verifier");
  });

  it("api builds nothing: it runs the image that is there, so the spare and the main API of one release are the same image", () => {
    for (const cmd of ["api", "workers"]) expect(dry([cmd]).lines.some((l) => l.startsWith("docker build")), cmd).toBe(false);
    expect(dry(["start"]).lines.some((l) => l.startsWith("docker build"))).toBe(true);
  });

  it("api takes EXPLORER_CONTAINER and EXPLORER_PORT: the spare is stopped and started by its own name and port, and the main explorer is never named", () => {
    const a = dry(["api"], { EXPLORER_CONTAINER: "cze-explorer-spare", EXPLORER_PORT: "8087" });
    expect(a.status, a.stderr).toBe(0);
    expect(a.lines.map(kind)).toEqual(["stop cze-explorer-spare", "rm cze-explorer-spare", "cze-explorer-spare"]);
    const run = a.lines.find((l) => l.startsWith("docker run -d"))!;
    expect(run).toContain(" -e EXPLORER_PORT=8087");
    expect(run).toContain("--name cze-explorer-spare ");
    expect(a.lines.join("\n")).not.toMatch(MAIN_EXPLORER);
    // the spare gets the same files and settings as the main one: the state folder, the reader party and the database
    const main = dry(["api"]).lines.find((l) => l.startsWith("docker run -d"))!;
    expect(run.replace("--name cze-explorer-spare ", "--name cze-explorer ").replace(" -e EXPLORER_PORT=8087", "")).toBe(main);
  });

  it("api stops the old container gracefully (30 s), never with rm -f", () => {
    const l = dry(["api"]).lines;
    expect(l[0]).toBe("docker stop -t 30 cze-explorer");
    expect(l.some((x) => /^docker rm .*-f/.test(x))).toBe(false);
  });

  it("workers and api check the files they are given before anything runs, as start does, and each needs only its own (the faucet's key for the API, both the genesis)", () => {
    const missingKey = { FAUCET_KEY_FILE: join(state, "no-such-key") };
    const a = dry(["api"], missingKey);
    expect(a.status).toBe(1);
    expect(a.lines).toEqual([]);
    expect(dry(["workers"], missingKey).status).toBe(0); // only the explorer holds the faucet's key
    rmSync(join(state, "genesis.json"));
    const w = dry(["workers"]);
    expect(w.status).toBe(1);
    expect(w.lines).toEqual([]);
    const g = dry(["api"]);
    expect(g.status).toBe(1); // the API reads the genesis too, for the ML-DSA prices (ostiaMlDsa)
    expect(g.lines).toEqual([]);
  });

  it("stop is as it was, and the usage line names every command", () => {
    const r = spawnSync("bash", [RUN, "nonsense"], { encoding: "utf8", env: { PATH: process.env.PATH ?? "", HOME: process.env.HOME ?? "", CZE_STATE_DIR: state } });
    expect(r.status).toBe(2);
    for (const c of ["setup", "start", "workers", "api", "stop", "build", "pages", "headers"]) expect(r.stderr).toContain(c);
  });
});

describe.skipIf(!HAS_BASH)("explorer/run.sh pages", () => {
  let out: string;
  beforeEach(() => { out = mkdtempSync(join(tmpdir(), "run-sh-pages-")); });
  afterEach(() => rmSync(out, { recursive: true, force: true }));

  it("copies the built pages out of the image into the folder: a container made and never started, its dist copied, the container removed", () => {
    const r = dry(["pages", out]);
    expect(r.status, r.stderr).toBe(0);
    const [create, cp, rm] = r.lines;
    const name = /^docker create --name (cze-explorer-pages-\d+) cze-explorer$/.exec(create ?? "")?.[1];
    expect(name, create).toBeDefined();
    expect(cp).toBe(`docker cp ${name}:/repo/explorer/dist/. ${out}`);
    expect(rm).toBe(`docker rm ${name}`);
    expect(r.lines).toHaveLength(3);
    expect(r.lines.some((l) => l.startsWith("docker run") || l.startsWith("docker start"))).toBe(false);
  });

  it("takes the image EXPLORER_IMAGE names", () => {
    expect(dry(["pages", out], { EXPLORER_IMAGE: "cze-explorer:abc" }).lines[0]).toMatch(/ cze-explorer:abc$/);
  });

  it("names a folder, or stops with the usage line before any Docker command", () => {
    const r = dry(["pages"]);
    expect(r.status).toBe(2);
    expect(r.stderr).toContain("pages <dir>");
    expect(r.lines).toEqual([]);
  });

  it("refuses a folder that already holds files, so an old release's pages never mix into a new one", () => {
    writeFileSync(join(out, "index.html"), "old");
    const r = dry(["pages", out]);
    expect(r.status).toBe(1);
    expect(r.stderr).toContain(out);
    expect(r.lines).toEqual([]);
  });

  it("refuses a path that is a file, and makes no folder in a dry run", () => {
    writeFileSync(join(out, "f"), "x");
    expect(dry(["pages", join(out, "f")]).status).toBe(1);
    const fresh = join(out, "new");
    expect(dry(["pages", fresh]).status).toBe(0);
    expect(existsSync(fresh)).toBe(false);
  });

  it("makes an absolute path of a relative one, for docker cp", () => {
    const r = spawnSync("bash", [RUN, "pages", "rel-out"], { encoding: "utf8", cwd: out, env: { PATH: process.env.PATH ?? "", HOME: process.env.HOME ?? "", EXPLORER_DRY_RUN: "1", CZE_STATE_DIR: state } });
    expect(r.status, r.stderr).toBe(0);
    expect(r.stdout).toMatch(/^docker cp \S+:\/repo\/explorer\/dist\/\. \/.*\/rel-out$/m);
  });
});

describe.skipIf(!HAS_BASH)("explorer/run.sh headers", () => {
  it("prints the headers from inside the image with the server's own function, on no network, with no state mounted and nothing written", () => {
    const r = dry(["headers"]);
    expect(r.status, r.stderr).toBe(0);
    expect(r.lines).toHaveLength(1);
    const cmd = r.lines[0]!;
    expect(cmd).toMatch(/^docker run --rm /);
    expect(cmd).toContain("--read-only");
    expect(cmd).toContain("--cap-drop ALL");
    expect(cmd).toContain("--network none");
    expect(cmd).not.toContain(" -v ");
    expect(cmd).not.toContain(" -d ");
    expect(cmd.endsWith(" cze-explorer node server/headers.ts")).toBe(true);
  });

  it("passes the human check's script when it is set, and only that: no secret", () => {
    expect(dry(["headers"], { CAPTCHA_SCRIPT_URL: "https://check.example/api.js", CAPTCHA_SECRET: "s3cret-value", FAUCET_KEY_FILE: "x" }).lines[0]).toContain(" -e CAPTCHA_SCRIPT_URL=https://check.example/api.js");
    const cmd = dry(["headers"], { CAPTCHA_SCRIPT_URL: "https://check.example/api.js", CAPTCHA_SECRET: "s3cret-value" }).lines[0]!;
    expect(cmd).not.toContain("s3cret-value");
    expect(cmd).not.toContain("CAPTCHA_SECRET");
    expect(dry(["headers"]).lines[0]).not.toContain("CAPTCHA");
  });

  it("needs no state folder: no reader party, no database", () => {
    rmSync(join(state, "canton"), { recursive: true });
    rmSync(join(state, "explorer-db.env"));
    const r = dry(["headers"]);
    expect(r.status, r.stderr).toBe(0);
    expect(r.lines.some((l) => l.startsWith("network/"))).toBe(false);
  });
});
