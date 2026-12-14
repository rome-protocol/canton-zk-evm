import { readFileSync } from "node:fs";
import { isIP } from "node:net";
import { basename, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseEther } from "viem";
import type { PoolConfig } from "pg";
import { connectionConfig } from "./db/connect.ts";
import { MAX_HEAVY_PLACES } from "./rpc-heavy.ts";
import { checkSource } from "./proof-route.ts";
import { listLogoIds, parseTokenLogos, type TokenLogos } from "./token-logos.ts";
import { parseRwa, RwaSettingError, type RwaConfig } from "./rwa/settings.ts";
import { parseQuantum, QuantumSettingError, type MlDsaEntry, type MlDsaSettings, type QuantumDeployment, type SlhDsaSettings } from "./quantum.ts";

/** OWN_ADDRESSES: pairs "0x<40 hex>=name" separated by commas. A pair that is not one stops the server at start, with a message that names the setting. */
export function ownAddresses(env: Record<string, string | undefined>): Record<string, string> {
  const out: Record<string, string> = {};
  for (const part of (env.OWN_ADDRESSES ?? "").split(",").map((x) => x.trim()).filter(Boolean)) {
    const at = part.indexOf("="), address = part.slice(0, at).trim().toLowerCase(), name = part.slice(at + 1).trim();
    if (at < 0 || !/^0x[0-9a-f]{40}$/.test(address) || name === "" || name.length > 60) throw new ConfigError(`OWN_ADDRESSES must be pairs of a 0x address and a name of at most 60 characters ("0x…=Rome test loop"), joined by ","; "${part.slice(0, 80)}" is not one`);
    out[address] = name;
  }
  return out;
}

/** The settings are plain environment variables. A wrong one stops the server at start with a message that names it. */
export class ConfigError extends Error {}

/** The ZisK releases a key range can name. A chain that names none is on the first. */
export const ZISK_RELEASES = ["1.3.1", "1.3.2", "1.4.0"] as const;
export type ZiskRelease = (typeof ZISK_RELEASES)[number];

/**
 * What a key range's blocks are proven with: the wrapped PLONK proof, which the record holds, or the plain STARK, which the record names by its SHA-256 and which is fetched by that hash.
 * The pins name the kind in the release (`1.4.0` is PLONK, `1.4.0-stark` is the STARK), as the confirmers' key ranges do.
 */
export type ProofKind = "plonk" | "stark";

/** One program key: the two facts the confirmers pin (which program may prove blocks, and which ZisK release made the proof), from this block on, the ZisK release it is under, which picks the verifying key, and the kind of proof its blocks carry. */
export interface KeyRange {
  fromBlock: number;
  programVK: string;
  rootC: string;
  zisk: ZiskRelease;
  kind: ProofKind;
}

/** The verifying key of the fold circuit from a block on (`foldRoot@<fromBlock>=`). Its program key and root are those of the leaf chain at that block; a fold line never replaces a leaf line. */
export interface FoldKey {
  fromBlock: number;
  foldRoot: string;
}

/**
 * The keys of a chain over its life. A chain that switches program has several: `keys` is sorted by `fromBlock`, strictly increasing, and the
 * first starts at block 0. `programVK` and `rootC` are the current key, the last range, kept as they were before there were ranges.
 */
export interface Pins {
  programVK: string;
  rootC: string;
  /** The name of the file they came from, which the block page shows next to them. */
  file: string;
  keys: KeyRange[];
  /** The fold keys, a chain of their own beside `keys` and in increasing order of `fromBlock`; empty until checkpoints are on. */
  foldKeys: FoldKey[];
}

/** The key a block is checked under: the last range that starts at or before it. */
export function keyFor(pins: Pick<Pins, "keys">, blockNumber: number): KeyRange {
  let key = pins.keys[0]!;
  for (const k of pins.keys) if (k.fromBlock <= blockNumber) key = k;
  return key;
}

export interface Config {
  host: string;
  port: number;
  chainId: number;
  chainName: string;
  /** Which Canton network the chain runs on, as the header names it ("DevNet"); null when not set, and then no network is named. */
  networkName: string | null;
  /** The public address of the twin registry service, when this deployment has one (TWIN_REGISTRY_URL); null when not set, and then the twins page names no such service. */
  twinRegistryUrl: string | null;
  /** The address of the Ostia Swap site (SWAP_URL), when this deployment has one: the header links to it. Null when not set or not an https address. */
  swapUrl: string | null;
  /** The address of the Ostia Bridge site (BRIDGE_URL), when this deployment has one: the header links to it. Null when not set or not an https address. */
  bridgeUrl: string | null;
  /** The start of the lost count (LOST_SINCE), in milliseconds: a lost transaction accepted before it is not counted or listed on the Home, Txs and Stats pages or in /api/stats/summary. Null (not set) counts all time. A transaction's own page is not affected. */
  lostSince: number | null;
  /** Rome's own test and load addresses, by lowercase address, each with the name the explorer shows for it (OWN_ADDRESSES: "0x…=Rome test loop,0x…=Rome load test"); empty when not set. */
  ownAddresses: Readonly<Record<string, string>>;
  /** The logos of tokens by address, and of the gas coin (EXPLORER_TOKEN_LOGOS, see server/token-logos.ts); empty when not set, and then no logo is shown. */
  logos: TokenLogos;
  /** The ERC-3643 view, its backing card and the ERC-3643 mark (EXPLORER_RWA, off by default) and the assets they cover (EXPLORER_RWA_ASSETS, see server/rwa/settings.ts). */
  rwa: RwaConfig;
  /** The chain's post-quantum deployment, which the Quantum Safe page shows and the indexer counts (EXPLORER_QUANTUM, see server/quantum.ts): on where the chain has one unless it is set to 0; null when off. */
  quantum: QuantumDeployment | null;
  /** The chain's ML-DSA settings (`ostiaMlDsa` of GENESIS_FILE, the genesis reth runs), read once at start: where the ML-DSA precompiles and their prices come from; null when GENESIS_FILE is not set or the genesis has none. */
  mlDsa: MlDsaSettings | null;
  /** The chain's SLH-DSA settings (`ostiaSlhDsa` of the same genesis), read once at start: where the SLH-DSA precompiles (0x15 to 0x17), their prices and their start come from; null when GENESIS_FILE is not set or the genesis has none. */
  slhDsa: SlhDsaSettings | null;
  /** A file with a notice for the pages (OSTIA_NOTICE_FILE, see server/notice.ts); null when not set, and then there is never a notice. */
  noticeFile: string | null;
  /** The builder's status file (PRODUCER_STATUS_FILE, see server/minimums.ts), read for the least a deposit may be; null when not set, and then there is no minimum. */
  producerStatusFile: string | null;
  /** The custody worker's limits file (CUSTODY_LIMITS_FILE, see server/custody-limits.ts), read for the least amounts it enforces; null when not set, and then there is no limit to show. */
  custodyLimitsFile: string | null;
  /** The buy worker's status file (PAID_PATH_FILE, see server/paid-path.ts), read for the paid path that /api/status shows; null when not set, and then the status shows nothing for it. */
  paidPathFile: string | null;
  /** The chain's native coin, shown everywhere an amount is shown. */
  coin: { symbol: string; decimals: number };
  rethUrl: string;
  rpcTimeoutMs: number;
  ledgerUrl: string;
  /** A file holding the bearer token for a participant that needs one (mode 0600, read on every call); null reads Canton without a token. */
  ledgerTokenFile: string | null;
  /** Canton's party id for the reader. The explorer reads Canton as this party only, so it has no default. */
  readerParty: string;
  pollMs: number;
  pins: Pins;
  /** The route that serves a STARK block's proof by its hash (`GET /api/proof/<sha256>`, see server/proof-route.ts); null when PROOF_SOURCE is not set, and then the route is off. */
  proof: { source: string; allow: string[] } | null;
  publicRpc: {
    /** The public RPC at POST /rpc. Off unless PUBLIC_RPC=1. */
    on: boolean;
    /** Calls per client address per minute. A batch counts each of its calls. */
    ratePerMinute: number;
    /** The least priority fee (tip), in wei per gas, that a send on /rpc must pay (RPC_MIN_TIP_WEI). Zero is no floor. */
    minTipWei: bigint;
    /** Transactions (eth_sendRawTransaction calls) per client address per hour on /rpc, once its burst is used. */
    sendsPerHour: number;
    /** The most transactions one client address may send at once on /rpc. */
    sendBurst: number;
    /** The most heavy calls (eth_call, eth_estimateGas, eth_getLogs) running at one time, all clients together. */
    heavyConcurrency: number;
    /** The most heavy calls waiting for a slot; one past that is refused at once. */
    heavyQueue: number;
    /** The request header that carries the client's address, set only behind a proxy that is trusted to write it. Lower case; null means the socket's address. */
    trustedIpHeader: string | null;
    /** The block builder's leg check, on the builder's machine (LEG_CHECK_URL, for example http://127.0.0.1:7790). With it, a send that would record a Canton leg with no Canton side is refused. Null: no check. */
    legCheckUrl: string | null;
  };
  /** The explorer's database, or null when none is set. With one, the tracker and the faucet keep their state in it, and TRACKER_FILE and FAUCET_STATE_FILE are only read once, to be imported. */
  database: PoolConfig | null;
  tracker: {
    /** Without a database: where the tracker keeps its list, or null for memory only. With one: the old file to import once. */
    file: string | null;
    /** The most entries it holds. */
    max: number;
    /** The most characters of signed transactions it holds for open entries. */
    maxBytes: number;
    /** The most open entries one sender may have. */
    perSender: number;
    maxPendingMinutes: number;
  };
  faucet: {
    /** Null turns the faucet off. */
    keyFile: string | null;
    /** The key that client addresses are hashed with before they are stored. Required with a database and a faucet: a file that only its owner can read. */
    clientKeyFile: string | null;
    amountWei: bigint;
    /** What a plain request from a Quantum Safe account gets (FAUCET_QUANTUM_AMOUNT, in coins), instead of `amountWei`. Absent when the setting is not set. Needs the database and the Quantum Safe page. */
    quantumAmountWei?: bigint;
    perAddressSeconds: number;
    /** One drip per address, ever (FAUCET_ONCE_PER_ADDRESS=1). The window above then does not apply to plain requests. Off by default. */
    oncePerAddress: boolean;
    /** Where a request refused as "once" is sent to get more: FAUCET_SWAP_URL, or SWAP_URL when that is not set. Null when neither is an https address. */
    swapUrl: string | null;
    /** One request per client address in this many seconds. */
    perIpSeconds: number;
    /** At most this many requests from one IPv6 /48 in `perIpSeconds`, on top of one per /64. */
    perNetMax: number;
    /** The most plain requests accepted in any hour, from everyone; builder grants are not counted. */
    maxPerHour: number;
    /** AS numbers whose networks get no plain request at all (FAUCET_BLOCKED_ASNS). Empty by default. A builder grant is not network-limited. */
    blockedAsns: number[];
    /** The most plain requests per AS number in a rolling hour (FAUCET_PER_ASN_PER_HOUR); 0 is off. */
    perAsnPerHour: number;
    /** The offline IP-to-AS data file (FAUCET_ASN_DATA). Required when either of the two settings above is set; null otherwise. */
    asnDataFile: string | null;
    /** The most transfers sent to reth in one batch. */
    batch: number;
    /** A claim must carry the one-time pass the Faucet page is given when it opens (FAUCET_PAGE_PASS=1). Needs the human check. Off by default. */
    pagePass: boolean;
    /** How long a page pass is good for (FAUCET_PAGE_PASS_SECONDS). */
    pagePassSeconds: number;
    /** The most requests waiting for a batch. A request past it is turned away. */
    queueMax: number;
    /** Where the limits and the waiting requests are kept across restarts. Null keeps them in memory only. */
    stateFile: string | null;
    /** The builder grant (sign in with GitHub, get a larger amount). Null when FAUCET_GITHUB_CLIENT_ID is not set. */
    github: {
      clientId: string;
      /** A file only its owner can read, holding the GitHub App's client secret. */
      clientSecretFile: string;
      /** The explorer's own /api/faucet/github/callback, as registered with the GitHub App. */
      redirectUrl: string;
      amountWei: bigint;
      /** One grant per GitHub account, and per address, in this many seconds. */
      perAccountSeconds: number;
      /** A GitHub account younger than this many days is turned away. */
      minAccountAgeDays: number;
      /** The most grants in a day, all accounts together. */
      maxPerDay: number;
    } | null;
  };
  /** The optional human check. Null when CAPTCHA_SECRET is not set. */
  captcha: {
    secret: string;
    verifyUrl: string;
    scriptUrl: string;
    siteKey: string;
    /** The class name the check's script looks for, to put its widget in. */
    widgetClass: string;
    /** The host names the check may say the token was solved on (CAPTCHA_HOSTNAMES), lower case. Empty checks none. */
    hostnames: string[];
    /** The action the widget carries and the check must say (CAPTCHA_ACTION, "faucet" when not set). Empty checks none. */
    action: string;
  } | null;
}

type Env = Record<string, string | undefined>;
type ReadFile = (path: string) => string;

// explorer/server/ -> the repository root, where the recorded session's pins are.
const DEFAULT_PINS_FILE = resolve(fileURLToPath(new URL(".", import.meta.url)), "../../prover/fixtures/session.txt");
const HEX32 = /^0x[0-9a-f]{64}$/;

function whole(env: Env, name: string, fallback: number, min: number): number {
  const raw = env[name];
  if (raw === undefined || raw === "") return fallback;
  if (!/^\d+$/.test(raw) || Number(raw) < min) throw new ConfigError(`${name} must be a whole number of at least ${min}, not "${raw}"`);
  return Number(raw);
}

/** An amount of wei as a whole number of any size; empty or unset is 0. */
function wei(env: Env, name: string): bigint {
  const raw = env[name];
  if (raw === undefined || raw === "") return 0n;
  if (!/^\d+$/.test(raw)) throw new ConfigError(`${name} must be a whole number of wei, not "${raw}"`);
  return BigInt(raw);
}

/** LOST_SINCE: a UTC time (`2026-11-17T00:00:00Z`, or a date alone) as milliseconds; empty or unset is null (all time). Anything else stops the server at start. */
function lostSince(env: Env): number | null {
  const raw = env.LOST_SINCE?.trim();
  if (!raw) return null;
  const ms = /^\d{4}-\d{2}-\d{2}(T\d{2}:\d{2}(:\d{2}(\.\d+)?)?Z)?$/.test(raw) ? Date.parse(raw) : NaN;
  if (Number.isNaN(ms)) throw new ConfigError(`LOST_SINCE must be a UTC time such as 2026-11-17T00:00:00Z (or empty for all time), not "${raw}"`);
  return ms;
}

/** 1 turns a switch on; empty, unset or 0 leaves it off. */
function flag(env: Env, name: string): boolean {
  const raw = env[name];
  if (raw === undefined || raw === "" || raw === "0") return false;
  if (raw === "1") return true;
  throw new ConfigError(`${name} must be 1 or 0, not "${raw}"`);
}

function header(env: Env, name: string): string | null {
  const raw = env[name]?.trim();
  if (!raw) return null;
  if (!/^[A-Za-z0-9-]+$/.test(raw)) throw new ConfigError(`${name} must be a header name such as X-Real-IP, not "${raw}"`);
  return raw.toLowerCase();
}

function url(env: Env, name: string, fallback: string): string {
  const raw = env[name] || fallback;
  try {
    const u = new URL(raw);
    if (u.protocol !== "http:" && u.protocol !== "https:") throw new Error();
  } catch {
    throw new ConfigError(`${name} must be an http or https address, not "${raw}"`);
  }
  return raw.replace(/\/+$/, "");
}

/** The address of a related app (SWAP_URL, BRIDGE_URL): an https address with no login in it, as the pages link to it; null when the setting is not set or is anything else (it is ignored, not an error). */
export function relatedAppUrl(env: Env, name: string): string | null {
  const raw = env[name]?.trim();
  if (!raw) return null;
  try {
    const u = new URL(raw);
    return u.protocol === "https:" && u.hostname !== "" && u.username === "" && u.password === "" ? u.href : null;
  } catch {
    return null;
  }
}

/** CAPTCHA_HOSTNAMES: host names separated by commas, as lower case. */
function hostnames(env: Env): string[] {
  const names = (env.CAPTCHA_HOSTNAMES ?? "").split(",").map((n) => n.trim().toLowerCase()).filter(Boolean);
  for (const n of names) if (!/^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$/.test(n)) throw new ConfigError(`CAPTCHA_HOSTNAMES must be host names such as ostia.example, separated by commas, not "${n}"`);
  return names;
}

/** CAPTCHA_ACTION: one word of letters, digits, _ and -, up to 32 (the widget's data-action). Not set is "faucet"; set to nothing it is none. */
function action(env: Env): string {
  const raw = env.CAPTCHA_ACTION?.trim() ?? "faucet";
  if (!/^[A-Za-z0-9_-]{0,32}$/.test(raw)) throw new ConfigError(`CAPTCHA_ACTION must be one word of letters, digits, _ and -, not "${raw}"`);
  return raw;
}

/** The human check is on when CAPTCHA_SECRET is set, and then its other four settings must be too. */
function captcha(env: Env): Config["captcha"] {
  if (!env.CAPTCHA_SECRET) return null;
  for (const name of ["CAPTCHA_VERIFY_URL", "CAPTCHA_SCRIPT_URL", "CAPTCHA_SITE_KEY", "CAPTCHA_WIDGET_CLASS"]) {
    if (!env[name]) throw new ConfigError(`${name} must be set when CAPTCHA_SECRET is set`);
  }
  if (!/^[A-Za-z0-9_-]+$/.test(env.CAPTCHA_WIDGET_CLASS!)) throw new ConfigError(`CAPTCHA_WIDGET_CLASS must be one class name, not "${env.CAPTCHA_WIDGET_CLASS}"`);
  return {
    secret: env.CAPTCHA_SECRET, verifyUrl: url(env, "CAPTCHA_VERIFY_URL", ""), scriptUrl: url(env, "CAPTCHA_SCRIPT_URL", ""),
    siteKey: env.CAPTCHA_SITE_KEY!, widgetClass: env.CAPTCHA_WIDGET_CLASS!, hostnames: hostnames(env), action: action(env),
  };
}

/**
 * Reads `key=value` lines, ignoring blank lines and lines that start with #, and returns the pins. `programVK=` and `rootC=` are the key from
 * block 0. A later key is a pair of lines, `programVK@<fromBlock>=` and `rootC@<fromBlock>=`, from that block on; the pairs come in
 * increasing order of fromBlock, and the last one is the current key. Each key also names its ZisK release: `zisk=` for the key from block 0
 * and `zisk@<fromBlock>=` for a later one, as `1.3.1`, `1.3.2` or `1.4.0` (a trailing `-alpha`, as in ZisK's own tags, is allowed). The key from
 * block 0 that names none is on ZisK 1.3.1, so a file from before releases were named reads as it always did. A later key must name its release:
 * a file whose `programVK@<fromBlock>=` has no `zisk@<fromBlock>=` is refused, because a release left out at a switch would otherwise be
 * taken for 1.3.1 and every block under the new key would show as failed.
 *
 * The release also names the kind of proof the key's blocks carry: `1.4.0` is the wrapped PLONK proof, `1.4.0-stark` (or `1.4.0-alpha-stark`) the plain
 * STARK, which only ZisK 1.4.0 has. A switch to the STARK at block N writes all three lines at N (`programVK@N=`, `rootC@N=`, `zisk@N=1.4.0-stark`),
 * with the program key and root of the key before N when the program does not change. The kind never goes back: a PLONK key after a STARK key is refused,
 * as the ledger's ratchet is one way.
 *
 * The fold keys are lines of a chain of their own: `foldRoot@<fromBlock>=<64 hex digits>`, with or without 0x, in increasing order of block. A fold key's
 * program key and root are those of the leaf chain at its block, so a fold line never replaces a leaf line. The chain is refused when a fold key starts before
 * the first STARK block, or when a leaf key switches inside a fold key's blocks (up to the next fold key, or with no end): a window never crosses a key
 * switch, so a switch at S needs the fold key for S in the file.
 */
export function parsePins(text: string, file: string): Pins {
  const kv = new Map<string, string>();
  const later = new Map<number, { programVK?: string; rootC?: string; zisk?: { release: ZiskRelease; kind: ProofKind } }>();
  const folds = new Map<number, string>();
  let last = 0, lastFold = 0;
  const hex = (key: string, value: string | undefined): string => {
    const v = value?.toLowerCase();
    if (!v || !HEX32.test(v)) throw new ConfigError(`${file} has no ${key}= line of 0x and 64 hex digits`);
    return v;
  };
  const release = (key: string, value: string | undefined): { release: ZiskRelease; kind: ProofKind } => {
    const raw = value?.trim() ?? "";
    const kind: ProofKind = raw.endsWith("-stark") ? "stark" : "plonk";
    const v = (kind === "stark" ? raw.slice(0, -"-stark".length) : raw).replace(/-alpha$/, "");
    const found = ZISK_RELEASES.find((r) => r === v);
    if (!found) throw new ConfigError(`${file}: ${key}= is "${raw}", which is not a ZisK release this explorer knows (${ZISK_RELEASES.join(" or ")}, and 1.4.0-stark for its plain STARK)`);
    if (kind === "stark" && found !== "1.4.0") throw new ConfigError(`${file}: ${key}= is "${raw}", but only ZisK 1.4.0 has a STARK check`);
    return { release: found, kind };
  };
  const foldRoot = (key: string, value: string | undefined): string => {
    const v = value?.trim().toLowerCase().replace(/^0x/, "");
    if (!v || !/^[0-9a-f]{64}$/.test(v)) throw new ConfigError(`${file}: ${key}= needs 64 hex digits (with or without 0x)`);
    return `0x${v}`;
  };
  for (const line of text.split("\n")) {
    const t = line.trim();
    const at = /^(programVK|rootC|zisk|foldRoot)@([^=\s]*)\s*=(.*)$/.exec(t);
    // A line that looks like a key line but is not in the exact form is refused, not skipped: a range dropped without a word would be a wrong key.
    if (!at && !t.startsWith("#") && !/^(programVK|rootC|zisk)=/.test(t) && /^(programvk|rootc|foldroot)|^zisk\s*=|^[^=]*@/i.test(t)) {
      throw new ConfigError(`${file}: "${t.split("=")[0]!.trim()}" is not a key line: write programVK=, rootC=, zisk=, programVK@<fromBlock>=, rootC@<fromBlock>=, zisk@<fromBlock>= or foldRoot@<fromBlock>= (no space between the name and the @)`);
    }
    if (at) {
      const name = at[1] as "programVK" | "rootC" | "zisk" | "foldRoot", label = `${name}@${at[2]}`;
      if (!/^[1-9][0-9]{0,14}$/.test(at[2]!) || !Number.isSafeInteger(Number(at[2]))) throw new ConfigError(`${file}: ${label}= needs a block number above 0 after the @`);
      const from = Number(at[2]);
      if (name === "foldRoot") {
        if (folds.has(from)) throw new ConfigError(`${file}: ${label}= is given twice`);
        if (from <= lastFold) throw new ConfigError(`${file}: ${label}= does not come after the fold key before it: the fold keys go in increasing order of block`);
        lastFold = from;
        folds.set(from, foldRoot(label, at[3]));
        continue;
      }
      const range = later.get(from) ?? {};
      if (range[name] !== undefined) throw new ConfigError(`${file}: ${label}= is given twice`);
      if (!later.has(from)) {
        if (from <= last) throw new ConfigError(`${file}: ${label}= does not come after the range before it: the ranges go in increasing order of block`);
        last = from;
      }
      if (name === "zisk") range.zisk = release(label, at[3]);
      else range[name] = hex(label, at[3]!.trim());
      later.set(from, range);
      continue;
    }
    const m = /^([A-Za-z_][A-Za-z0-9_]*)=(.*)$/.exec(line.trim());
    if (m) {
      if ((m[1] === "programVK" || m[1] === "rootC" || m[1] === "zisk") && kv.has(m[1])) throw new ConfigError(`${file}: ${m[1]}= is given twice`);
      kv.set(m[1]!, m[2]!.trim());
    }
  }
  const first = kv.has("zisk") ? release("zisk", kv.get("zisk")) : { release: "1.3.1" as ZiskRelease, kind: "plonk" as ProofKind };
  const keys: KeyRange[] = [{ fromBlock: 0, programVK: hex("programVK", kv.get("programVK")), rootC: hex("rootC", kv.get("rootC")), zisk: first.release, kind: first.kind }];
  for (const [fromBlock, r] of later) {
    if (r.programVK === undefined || r.rootC === undefined) {
      throw new ConfigError(`${file}: the key from block ${fromBlock} needs both programVK@${fromBlock}= and rootC@${fromBlock}=`);
    }
    if (r.zisk === undefined) {
      throw new ConfigError(`${file}: the key from block ${fromBlock} needs zisk@${fromBlock}= naming its ZisK release (${ZISK_RELEASES.join(", ")}, or 1.4.0-stark): a later key's release is not guessed`);
    }
    if (r.zisk.kind === "plonk" && keys.some((k) => k.kind === "stark")) {
      throw new ConfigError(`${file}: the key from block ${fromBlock} goes back to PLONK proofs after a STARK key: the proof kind never goes back (the ledger's ratchet is one way)`);
    }
    keys.push({ fromBlock, programVK: r.programVK, rootC: r.rootC, zisk: r.zisk.release, kind: r.zisk.kind });
  }
  const foldKeys: FoldKey[] = [...folds].map(([fromBlock, root]) => ({ fromBlock, foldRoot: root }));
  const firstStark = keys.find((k) => k.kind === "stark");
  foldKeys.forEach((f, i) => {
    if (!firstStark || f.fromBlock < firstStark.fromBlock) {
      throw new ConfigError(`${file}: foldRoot@${f.fromBlock}= starts ${firstStark ? `before the first STARK block (${firstStark.fromBlock})` : "where no key has STARK proofs"}: a fold key is for blocks proven with the STARK`);
    }
    const end = foldKeys[i + 1]?.fromBlock ?? Infinity;
    const switched = keys.find((k) => k.fromBlock > f.fromBlock && k.fromBlock < end);
    if (switched) {
      throw new ConfigError(`${file}: foldRoot@${f.fromBlock}= covers blocks up to ${end === Infinity ? "no end" : `${end}`}, and the key switches at block ${switched.fromBlock} inside it: a window never crosses a key switch, so the fold key for block ${switched.fromBlock} has to be in the file`);
    }
  });
  const now = keys[keys.length - 1]!;
  return { programVK: now.programVK, rootC: now.rootC, file, keys, foldKeys };
}

/** The database is on when it is named: EXPLORER_DATABASE_URL, or the password file of the one network/explorer-db.sh starts. */
function databaseSettings(env: Env, readFile: ReadFile): PoolConfig | null {
  if (!env.EXPLORER_DATABASE_URL && !env.EXPLORER_DB_PASSWORD_FILE) return null;
  try {
    return connectionConfig(env, readFile);
  } catch (e) {
    throw new ConfigError((e as Error).message);
  }
}

/**
 * PROOF_SOURCE: the archive's public read address for a proof, https, with `{sha}` (the hash) and optionally `{sha2}` (its first two digits) in it. PROOF_ALLOW: the egress addresses of the outside
 * confirmers, which the proof route's rate never refuses; IPv4 or IPv6 addresses separated by commas. Without a source the route is off, and PROOF_ALLOW alone is refused.
 */
function proofSettings(env: Env): Config["proof"] {
  const source = env.PROOF_SOURCE?.trim();
  const allowRaw = env.PROOF_ALLOW?.trim();
  if (!source) {
    if (allowRaw) throw new ConfigError("PROOF_ALLOW needs PROOF_SOURCE: it lists the clients of the proof route, which is off without a source");
    return null;
  }
  const bad = checkSource(source);
  if (bad !== null) throw new ConfigError(`PROOF_SOURCE ${bad} (for example https://archive.example.org/leaf/{sha2}/{sha})`);
  const allow = allowRaw ? allowRaw.split(",").map((a) => a.trim()) : [];
  for (const a of allow) if (isIP(a) === 0) throw new ConfigError(`PROOF_ALLOW must be IP addresses separated by commas, not "${a.slice(0, 60)}"`);
  return { source, allow };
}

/** The logo ids the setting may name: the png files in the built pages' `logos/` folder (`EXPLORER_DIST`), or in the source's `public/logos/` when there is no build. */
function logoIds(env: Env): string[] {
  const here = fileURLToPath(new URL(".", import.meta.url));
  const built = listLogoIds(resolve(env.EXPLORER_DIST || resolve(here, "../dist"), "logos"));
  return built.length > 0 ? built : listLogoIds(resolve(here, "../public/logos"));
}

/** The ERC-3643 view's settings; a wrong one stops the server, naming it. */
function rwaSettings(env: Env): RwaConfig {
  try {
    return parseRwa(env);
  } catch (e) {
    if (e instanceof RwaSettingError) throw new ConfigError(e.message);
    throw e;
  }
}

/** The Quantum Safe page's setting; a wrong one stops the server, naming it. */
function quantumSettings(env: Env, chainId: number): QuantumDeployment | null {
  try {
    return parseQuantum(env, chainId);
  } catch (e) {
    if (e instanceof QuantumSettingError) throw new ConfigError(e.message);
    throw e;
  }
}

/** `ostiaMlDsa` of the genesis GENESIS_FILE names (`config.ostiaMlDsa`, see guest/mldsa and guest/frames): its keys are the first price entry and its `prices` the later ones. A file that cannot be read stops the server, naming the setting. */
function mlDsaSettings(env: Env, readFile: ReadFile): MlDsaSettings | null {
  const file = env.GENESIS_FILE?.trim();
  if (!file) return null;
  let raw: Record<string, unknown> | undefined;
  try {
    raw = (JSON.parse(readFile(file)) as { config?: { ostiaMlDsa?: Record<string, unknown> } }).config?.ostiaMlDsa;
  } catch {
    throw new ConfigError(`GENESIS_FILE ${file} cannot be read`);
  }
  if (raw === undefined) return null;
  const uint = (o: Record<string, unknown>, key: string): number => {
    const v = o[key];
    if (typeof v === "number" && Number.isSafeInteger(v) && v >= 0) return v;
    throw new ConfigError(`GENESIS_FILE ${file}: ostiaMlDsa ${key} must be a whole number`);
  };
  const orNull = (o: Record<string, unknown>, key: string): number | null => (o[key] === undefined ? null : uint(o, key));
  const entry = (o: Record<string, unknown>, base87: number | null): MlDsaEntry => ({ time: uint(o, "time"), base44: uint(o, "base44"), base65: uint(o, "base65"), base87, perWord: uint(o, "perWord") });
  const prices = (raw.prices ?? []) as Record<string, unknown>[];
  return { time: uint(raw, "time"), time87: orNull(raw, "time87"), entries: [entry(raw, orNull(raw, "base87")), ...prices.map((p) => entry(p, uint(p, "base87")))] };
}

/** `ostiaSlhDsa` of the same genesis (see guest/slhdsa): absent, or an object of exactly `time`, `base128s`, `base192s`, `base256s` and `perWord`, each a whole number; anything else stops the server, naming the setting. */
function slhDsaSettings(env: Env, readFile: ReadFile): SlhDsaSettings | null {
  const file = env.GENESIS_FILE?.trim();
  if (!file) return null;
  let raw: unknown;
  try {
    raw = (JSON.parse(readFile(file)) as { config?: { ostiaSlhDsa?: unknown } }).config?.ostiaSlhDsa;
  } catch {
    throw new ConfigError(`GENESIS_FILE ${file} cannot be read`);
  }
  if (raw === undefined) return null;
  const KEYS = ["time", "base128s", "base192s", "base256s", "perWord"] as const;
  if (typeof raw !== "object" || raw === null || Array.isArray(raw) || Object.keys(raw).some((k) => !(KEYS as readonly string[]).includes(k))) {
    throw new ConfigError(`GENESIS_FILE ${file}: ostiaSlhDsa must be an object with the keys ${KEYS.join(", ")} and no other`);
  }
  const o = raw as Record<string, unknown>;
  for (const key of KEYS) if (!(typeof o[key] === "number" && Number.isSafeInteger(o[key]) && o[key] >= 0)) throw new ConfigError(`GENESIS_FILE ${file}: ostiaSlhDsa ${key} must be a whole number`);
  return o as unknown as SlhDsaSettings;
}

/** FAUCET_QUANTUM_AMOUNT, parsed as the builder amount is. It reads the accounts the indexer counts, so it needs the database and the Quantum Safe page. */
function quantumAmount(env: Env, database: PoolConfig | null, quantum: QuantumDeployment | null): bigint | undefined {
  if (!env.FAUCET_QUANTUM_AMOUNT) return undefined;
  let amountWei: bigint;
  try {
    amountWei = parseEther(env.FAUCET_QUANTUM_AMOUNT);
    if (amountWei <= 0n) throw new Error();
  } catch {
    throw new ConfigError(`FAUCET_QUANTUM_AMOUNT must be a number of coins above zero such as 5, not "${env.FAUCET_QUANTUM_AMOUNT}"`);
  }
  if (!database) throw new ConfigError("FAUCET_QUANTUM_AMOUNT needs the explorer's database, which holds the quantum accounts: set EXPLORER_DATABASE_URL, or EXPLORER_DB_PASSWORD_FILE with its parts");
  if (!quantum) throw new ConfigError("FAUCET_QUANTUM_AMOUNT needs the Quantum accounts page, which this chain does not have or EXPLORER_QUANTUM=0 turned off");
  return amountWei;
}

/** FAUCET_BLOCKED_ASNS: AS numbers of whole digits, 1 to 4294967295, separated by commas, each once. */
function blockedAsns(env: Env): number[] {
  const raw = env.FAUCET_BLOCKED_ASNS;
  if (raw === undefined || raw.trim() === "") return [];
  const out: number[] = [];
  for (const part of raw.split(",").map((x) => x.trim())) {
    if (!/^[1-9]\d{0,9}$/.test(part) || Number(part) > 4294967295) throw new ConfigError(`FAUCET_BLOCKED_ASNS must be AS numbers (whole numbers from 1 to 4294967295) separated by commas, not "${part.slice(0, 40)}"`);
    if (out.includes(Number(part))) throw new ConfigError(`FAUCET_BLOCKED_ASNS names AS ${part} twice`);
    out.push(Number(part));
  }
  return out;
}

/** The page pass rides on the human check: the pass is the widget's cData, and the check's answer is what it is compared with. */
function pagePassSettings(env: Env): Pick<Config["faucet"], "pagePass" | "pagePassSeconds"> {
  const pagePass = flag(env, "FAUCET_PAGE_PASS");
  const pagePassSeconds = whole(env, "FAUCET_PAGE_PASS_SECONDS", 900, 1);
  if (pagePass && !env.CAPTCHA_SECRET) throw new ConfigError("FAUCET_PAGE_PASS needs the human check: set CAPTCHA_SECRET and the settings that go with it");
  return { pagePass, pagePassSeconds };
}

/** The network limits need their data: both settings stop the server at start without FAUCET_ASN_DATA. */
function asnSettings(env: Env): Pick<Config["faucet"], "blockedAsns" | "perAsnPerHour" | "asnDataFile"> {
  const blocked = blockedAsns(env), perAsnPerHour = whole(env, "FAUCET_PER_ASN_PER_HOUR", 0, 0);
  const asnDataFile = env.FAUCET_ASN_DATA?.trim() || null;
  if ((blocked.length > 0 || perAsnPerHour > 0) && asnDataFile === null) throw new ConfigError("FAUCET_ASN_DATA must be set when FAUCET_BLOCKED_ASNS or FAUCET_PER_ASN_PER_HOUR is set: the path of the IP-to-AS data file");
  return { blockedAsns: blocked, perAsnPerHour, asnDataFile };
}

/** The builder grant's settings. Off when there is no client id; with one, the rest it needs must be there, or the server does not start. */
function githubSettings(env: Env): Config["faucet"]["github"] {
  const clientId = env.FAUCET_GITHUB_CLIENT_ID?.trim();
  if (!clientId) return null;
  if (!/^[A-Za-z0-9._-]{1,100}$/.test(clientId)) throw new ConfigError("FAUCET_GITHUB_CLIENT_ID must be the GitHub App's client id (letters, digits, . _ -)");
  if (!env.FAUCET_GITHUB_CLIENT_SECRET_FILE) throw new ConfigError("FAUCET_GITHUB_CLIENT_SECRET_FILE must be set with FAUCET_GITHUB_CLIENT_ID: a file only its owner can read, holding the GitHub App's client secret");
  if (!env.FAUCET_CLIENT_KEY_FILE) throw new ConfigError("FAUCET_CLIENT_KEY_FILE must be set with FAUCET_GITHUB_CLIENT_ID: a GitHub account is kept only as a hash made with that key");
  let redirectUrl: string;
  try {
    const u = new URL(env.FAUCET_GITHUB_REDIRECT_URL ?? "");
    const local = u.hostname === "localhost" || u.hostname === "127.0.0.1";
    if (!(u.protocol === "https:" || (u.protocol === "http:" && local)) || u.pathname !== "/api/faucet/github/callback" || u.search || u.hash) throw new Error();
    redirectUrl = u.toString();
  } catch {
    throw new ConfigError("FAUCET_GITHUB_REDIRECT_URL must be the explorer's https address of /api/faucet/github/callback, the callback registered with the GitHub App");
  }
  let amountWei: bigint;
  try {
    amountWei = parseEther(env.FAUCET_BUILDER_AMOUNT || "100");
    if (amountWei <= 0n) throw new Error();
  } catch {
    throw new ConfigError(`FAUCET_BUILDER_AMOUNT must be a number of coins above zero such as 100, not "${env.FAUCET_BUILDER_AMOUNT}"`);
  }
  return {
    clientId, clientSecretFile: env.FAUCET_GITHUB_CLIENT_SECRET_FILE, redirectUrl, amountWei,
    perAccountSeconds: whole(env, "FAUCET_BUILDER_PER_ACCOUNT_SECONDS", 604800, 1),
    minAccountAgeDays: whole(env, "FAUCET_BUILDER_MIN_ACCOUNT_AGE_DAYS", 30, 0),
    maxPerDay: whole(env, "FAUCET_BUILDER_MAX_PER_DAY", 200, 1),
  };
}

export function loadConfig(env: Env = process.env, readFile: ReadFile = (p) => readFileSync(p, "utf8")): Config {
  const pinsPath = env.PINS_FILE || DEFAULT_PINS_FILE;
  let pinsText: string;
  try {
    pinsText = readFile(pinsPath);
  } catch {
    throw new ConfigError(`PINS_FILE ${pinsPath} cannot be read`);
  }
  let amountWei: bigint;
  try {
    amountWei = parseEther(env.FAUCET_AMOUNT || "1");
  } catch {
    throw new ConfigError(`FAUCET_AMOUNT must be a number of coins such as 1 or 0.5, not "${env.FAUCET_AMOUNT}"`);
  }
  const github = githubSettings(env);
  const heavyConcurrency = whole(env, "RPC_HEAVY_CONCURRENCY", 8, 1), heavyQueue = whole(env, "RPC_HEAVY_QUEUE", 16, 0);
  if (heavyConcurrency + heavyQueue > MAX_HEAVY_PLACES) {
    throw new ConfigError(`RPC_HEAVY_CONCURRENCY + RPC_HEAVY_QUEUE must be at most ${MAX_HEAVY_PLACES} (they are ${heavyConcurrency + heavyQueue}): heavy calls would take the places that light calls need`);
  }
  if (!env.READER_PARTY) throw new ConfigError("READER_PARTY must be set to the Canton party id of the reader: the explorer reads Canton as that party only");
  const chainId = whole(env, "CHAIN_ID", 770101, 1);
  const database = databaseSettings(env, readFile), quantum = quantumSettings(env, chainId);
  return {
    host: env.EXPLORER_HOST || "127.0.0.1",
    port: whole(env, "EXPLORER_PORT", 8088, 1),
    chainId,
    chainName: env.CHAIN_NAME || "Ostia",
    networkName: env.NETWORK_NAME?.trim() || null,
    ownAddresses: ownAddresses(env),
    lostSince: lostSince(env),
    logos: parseTokenLogos(env.EXPLORER_TOKEN_LOGOS, console.error, logoIds(env)),
    rwa: rwaSettings(env),
    quantum,
    mlDsa: mlDsaSettings(env, readFile),
    slhDsa: slhDsaSettings(env, readFile),
    twinRegistryUrl: env.TWIN_REGISTRY_URL?.trim() ? url(env, "TWIN_REGISTRY_URL", "") : null,
    swapUrl: relatedAppUrl(env, "SWAP_URL"),
    bridgeUrl: relatedAppUrl(env, "BRIDGE_URL"),
    noticeFile: env.OSTIA_NOTICE_FILE?.trim() || null,
    producerStatusFile: env.PRODUCER_STATUS_FILE?.trim() || null,
    custodyLimitsFile: env.CUSTODY_LIMITS_FILE?.trim() || null,
    paidPathFile: env.PAID_PATH_FILE?.trim() || null,
    coin: { symbol: env.COIN_SYMBOL || "tROME", decimals: 18 },
    rethUrl: url(env, "RETH_RPC_URL", "http://127.0.0.1:8545"),
    rpcTimeoutMs: whole(env, "RPC_TIMEOUT_MS", 5000, 1),
    ledgerUrl: url(env, "LEDGER_URL", "http://127.0.0.1:7577"),
    ledgerTokenFile: env.LEDGER_TOKEN_FILE || null,
    readerParty: env.READER_PARTY,
    pollMs: whole(env, "POLL_MS", 2000, 100),
    pins: parsePins(pinsText, basename(pinsPath)),
    proof: proofSettings(env),
    publicRpc: {
      on: flag(env, "PUBLIC_RPC"),
      ratePerMinute: whole(env, "RPC_RATE_PER_MINUTE", 300, 1),
      minTipWei: wei(env, "RPC_MIN_TIP_WEI"),
      sendsPerHour: whole(env, "RPC_SEND_PER_HOUR", 20, 1),
      sendBurst: whole(env, "RPC_SEND_BURST", 20, 1),
      heavyConcurrency,
      heavyQueue,
      trustedIpHeader: header(env, "TRUSTED_IP_HEADER"),
      legCheckUrl: env.LEG_CHECK_URL?.trim() ? url(env, "LEG_CHECK_URL", "") : null,
    },
    database,
    tracker: {
      file: env.TRACKER_FILE || null,
      max: whole(env, "TRACKER_MAX", 10000, 10),
      maxBytes: whole(env, "TRACKER_MAX_BYTES", 16 * 1024 * 1024, 1024),
      perSender: whole(env, "TRACKER_PER_SENDER", 64, 1),
      maxPendingMinutes: whole(env, "TRACKER_MAX_PENDING_MINUTES", 60, 1),
    },
    faucet: {
      keyFile: env.FAUCET_KEY_FILE || null,
      clientKeyFile: env.FAUCET_CLIENT_KEY_FILE || null,
      amountWei,
      quantumAmountWei: quantumAmount(env, database, quantum),
      perAddressSeconds: whole(env, "FAUCET_PER_ADDRESS_SECONDS", 86400, 1),
      oncePerAddress: flag(env, "FAUCET_ONCE_PER_ADDRESS"),
      swapUrl: relatedAppUrl(env, "FAUCET_SWAP_URL") ?? relatedAppUrl(env, "SWAP_URL"),
      perIpSeconds: whole(env, "FAUCET_PER_IP_SECONDS", 600, 1),
      perNetMax: whole(env, "FAUCET_PER_NET_MAX", 10, 1),
      maxPerHour: whole(env, "FAUCET_MAX_PER_HOUR", 5000, 1),
      ...asnSettings(env),
      ...pagePassSettings(env),
      batch: whole(env, "FAUCET_BATCH", 100, 1),
      queueMax: whole(env, "FAUCET_QUEUE_MAX", 5000, 1),
      stateFile: env.FAUCET_STATE_FILE || null,
      github,
    },
    captcha: captcha(env),
  };
}
