import { describe, expect, it } from "vitest";
import { ConfigError, keyFor, loadConfig, parsePins, relatedAppUrl } from "./config.ts";

const VK = "0x" + "ab".repeat(32);
const ROOT = "0x" + "cd".repeat(32);
const pinsFile = `# stand-in pins\nchain_id=770101\nprogramVK=${VK}\nrootC=${ROOT}\n`;
const load = (env: Record<string, string> = {}, file = pinsFile) => loadConfig({ PINS_FILE: "/run/net/guest.txt", READER_PARTY: "reader::1220ab", ...env }, () => file);

describe("the database for the tracker and the faucet", () => {
  it("is on when it is named, and the faucet then needs the key its client hashes are made with", () => {
    expect(load({ EXPLORER_DATABASE_URL: "postgres://u@h/d" }).database).toEqual({ connectionString: "postgres://u@h/d" });
    expect(load({ EXPLORER_DATABASE_URL: "postgres://u@h/d" }).faucet.clientKeyFile).toBeNull();
    // Loading the settings never refuses it: the indexer loads the same settings with a faucet key in its environment and has no faucet. Opening the storage does (storage.test.ts).
    expect(load({ EXPLORER_DATABASE_URL: "postgres://u@h/d", FAUCET_KEY_FILE: "/k" }).faucet.clientKeyFile).toBeNull();
    const c = load({ EXPLORER_DATABASE_URL: "postgres://u@h/d", FAUCET_KEY_FILE: "/k", FAUCET_CLIENT_KEY_FILE: "/ck" });
    expect(c.faucet.clientKeyFile).toBe("/ck");
    expect(load({ FAUCET_KEY_FILE: "/k" }).database).toBeNull(); // files only: no hash key needed
  });

  it("says in a ConfigError, naming the file, when the password file has no password", () => {
    expect(() => load({ EXPLORER_DB_PASSWORD_FILE: "/run/pw" })).toThrow(ConfigError);
    expect(() => load({ EXPLORER_DB_PASSWORD_FILE: "/run/pw" })).toThrow(/POSTGRES_PASSWORD/);
  });
});

describe("OWN_ADDRESSES", () => {
  const A = "0x" + "ab".repeat(20), B = "0x" + "cd".repeat(20);
  it("names Rome's own test and load addresses, in lowercase, and is empty when not set", () => {
    expect(load().ownAddresses).toEqual({});
    expect(load({ OWN_ADDRESSES: ` ${A.toUpperCase().replace("0X", "0x")}=Rome test loop , ${B}=Rome load test ` }).ownAddresses).toEqual({ [A]: "Rome test loop", [B]: "Rome load test" });
  });
  it("stops the server, naming the setting, for a pair that is not an address and a name", () => {
    for (const bad of ["0x12=Rome", `${A}`, `${A}=`, `${A}=${"x".repeat(61)}`]) expect(() => load({ OWN_ADDRESSES: bad })).toThrow(/OWN_ADDRESSES/);
  });
});

describe("LOST_SINCE", () => {
  it("is empty (all time) when not set, and otherwise a UTC time, as milliseconds", () => {
    expect(load().lostSince).toBeNull();
    expect(load({ LOST_SINCE: "" }).lostSince).toBeNull();
    expect(load({ LOST_SINCE: "2026-11-17T00:00:00Z" }).lostSince).toBe(Date.UTC(2026, 10, 17));
    expect(load({ LOST_SINCE: " 2026-11-17T06:30Z " }).lostSince).toBe(Date.UTC(2026, 10, 17, 6, 30));
    expect(load({ LOST_SINCE: "2026-11-17" }).lostSince).toBe(Date.UTC(2026, 10, 17));
  });
  it("stops the server, naming the setting, for a value that is not a UTC time", () => {
    for (const bad of ["yesterday", "2026-11-17T00:00:00+02:00", "2026-11-17T00:00:00", "2026-13-40T00:00:00Z", "1763337600"]) expect(() => load({ LOST_SINCE: bad })).toThrow(/LOST_SINCE/);
  });
});

/** An https address with a user name in it, made at run time. */
function withLogin(): string {
  const u = new URL("https://swap.example/");
  u.username = "someone";
  return u.href;
}

describe("SWAP_URL and BRIDGE_URL", () => {
  it("are null when not set or blank", () => {
    const c = load();
    expect([c.swapUrl, c.bridgeUrl]).toEqual([null, null]);
    const blank = load({ SWAP_URL: "  ", BRIDGE_URL: "" });
    expect([blank.swapUrl, blank.bridgeUrl]).toEqual([null, null]);
  });
  it("name the two sites when they are https addresses", () => {
    const c = load({ SWAP_URL: " https://swap.ostia.testnet.romeprotocol.xyz ", BRIDGE_URL: "https://bridge.ostia.testnet.romeprotocol.xyz/" });
    expect(c.swapUrl).toBe("https://swap.ostia.testnet.romeprotocol.xyz/");
    expect(c.bridgeUrl).toBe("https://bridge.ostia.testnet.romeprotocol.xyz/");
  });
  it("ignore anything else, without stopping the server", () => {
    for (const bad of ["http://swap.example", "swap.example", "ftp://swap.example", "javascript:alert(1)", "https://", withLogin(), "not a url", "//swap.example"]) {
      expect(relatedAppUrl({ SWAP_URL: bad }, "SWAP_URL"), bad).toBeNull();
      expect(load({ SWAP_URL: bad, BRIDGE_URL: bad }).swapUrl, bad).toBeNull();
    }
  });
});

describe("settings", () => {
  it("has working defaults, and the chain's coin is tROME", () => {
    const c = load();
    expect(c).toMatchObject({
      host: "127.0.0.1", port: 8088, chainId: 770101, chainName: "Ostia", coin: { symbol: "tROME", decimals: 18 },
      rethUrl: "http://127.0.0.1:8545", ledgerUrl: "http://127.0.0.1:7577", readerParty: "reader::1220ab", ledgerTokenFile: null, pollMs: 2000,
    });
    expect(c.database).toBeNull();
    expect(c.faucet).toEqual({ keyFile: null, clientKeyFile: null, amountWei: 10n ** 18n, perAddressSeconds: 86400, oncePerAddress: false, swapUrl: null, perIpSeconds: 600, perNetMax: 10, maxPerHour: 5000, blockedAsns: [], perAsnPerHour: 0, asnDataFile: null, pagePass: false, pagePassSeconds: 900, batch: 100, queueMax: 5000, stateFile: null, github: null });
    expect(c.captcha).toBeNull();
  });

  it("names no network until NETWORK_NAME says which one this is", () => {
    expect(load().networkName).toBeNull();
    expect(load({ NETWORK_NAME: "DevNet" }).networkName).toBe("DevNet");
    expect(load({ NETWORK_NAME: "  " }).networkName).toBeNull();
  });

  it("names no twin registry service until TWIN_REGISTRY_URL gives its address", () => {
    expect(load().twinRegistryUrl).toBeNull();
    expect(load({ TWIN_REGISTRY_URL: "  " }).twinRegistryUrl).toBeNull();
    expect(load({ TWIN_REGISTRY_URL: "https://twins.example.org/" }).twinRegistryUrl).toBe("https://twins.example.org");
    expect(() => load({ TWIN_REGISTRY_URL: "twins.example.org" })).toThrow(/TWIN_REGISTRY_URL must be an http or https address/);
  });

  it("keeps the public RPC off unless PUBLIC_RPC is 1, and has defaults for its limits and the tracker", () => {
    expect(load().publicRpc).toEqual({ on: false, ratePerMinute: 300, minTipWei: 0n, sendsPerHour: 20, sendBurst: 20, heavyConcurrency: 8, heavyQueue: 16, trustedIpHeader: null, legCheckUrl: null });
    expect(load().tracker).toEqual({ file: null, max: 10000, maxBytes: 16 * 1024 * 1024, perSender: 64, maxPendingMinutes: 60 });
    for (const off of ["", "0"]) expect(load({ PUBLIC_RPC: off }).publicRpc.on).toBe(false);
    expect(load({ PUBLIC_RPC: "1" }).publicRpc.on).toBe(true);
  });

  it("takes the public RPC's tip floor from RPC_MIN_TIP_WEI as a whole number of wei of any size, off when empty or 0, and names a wrong one", () => {
    expect(load({ RPC_MIN_TIP_WEI: "10000000000000" }).publicRpc.minTipWei).toBe(10n ** 13n);
    expect(load({ RPC_MIN_TIP_WEI: "100000000000000000000000" }).publicRpc.minTipWei).toBe(10n ** 23n);
    for (const off of ["", "0"]) expect(load({ RPC_MIN_TIP_WEI: off }).publicRpc.minTipWei).toBe(0n);
    for (const bad of ["-1", "1.5", "10 gwei", "1e13"]) expect(() => load({ RPC_MIN_TIP_WEI: bad })).toThrow(/RPC_MIN_TIP_WEI/);
  });

  it("takes the address of the block builder's leg check from LEG_CHECK_URL, and names a wrong one", () => {
    expect(load({ PUBLIC_RPC: "1", LEG_CHECK_URL: "http://127.0.0.1:7790/" }).publicRpc.legCheckUrl).toBe("http://127.0.0.1:7790");
    expect(load({ PUBLIC_RPC: "1", LEG_CHECK_URL: "  " }).publicRpc.legCheckUrl).toBeNull();
    expect(() => load({ PUBLIC_RPC: "1", LEG_CHECK_URL: "127.0.0.1:7790" })).toThrow(/LEG_CHECK_URL/);
  });

  it("takes the public RPC's settings and the tracker's from the environment, and names a wrong one", () => {
    const c = load({ PUBLIC_RPC: "1", RPC_RATE_PER_MINUTE: "60", RPC_SEND_PER_HOUR: "15", RPC_SEND_BURST: "8", TRUSTED_IP_HEADER: "X-Real-IP", TRACKER_FILE: "/data/tracker.json", TRACKER_MAX: "50", TRACKER_MAX_BYTES: "4096", TRACKER_PER_SENDER: "3", TRACKER_MAX_PENDING_MINUTES: "15" });
    expect(c.publicRpc).toEqual({ on: true, ratePerMinute: 60, minTipWei: 0n, sendsPerHour: 15, sendBurst: 8, heavyConcurrency: 8, heavyQueue: 16, trustedIpHeader: "x-real-ip", legCheckUrl: null });
    expect(c.tracker).toEqual({ file: "/data/tracker.json", max: 50, maxBytes: 4096, perSender: 3, maxPendingMinutes: 15 });
    expect(() => load({ PUBLIC_RPC: "yes" })).toThrow(/PUBLIC_RPC/);
    expect(() => load({ RPC_RATE_PER_MINUTE: "0" })).toThrow(/RPC_RATE_PER_MINUTE/);
    expect(() => load({ RPC_SEND_PER_HOUR: "0" })).toThrow(/RPC_SEND_PER_HOUR/);
    expect(() => load({ RPC_SEND_BURST: "0" })).toThrow(/RPC_SEND_BURST/);
    expect(load({ RPC_HEAVY_CONCURRENCY: "4", RPC_HEAVY_QUEUE: "0" }).publicRpc).toMatchObject({ heavyConcurrency: 4, heavyQueue: 0 });
    expect(() => load({ RPC_HEAVY_CONCURRENCY: "0" })).toThrow(/RPC_HEAVY_CONCURRENCY/);
    // Heavy calls hold request places (64 at once); concurrency + queue past half of them would starve light calls.
    expect(load({ RPC_HEAVY_CONCURRENCY: "8", RPC_HEAVY_QUEUE: "24" }).publicRpc).toMatchObject({ heavyConcurrency: 8, heavyQueue: 24 });
    expect(() => load({ RPC_HEAVY_CONCURRENCY: "8", RPC_HEAVY_QUEUE: "25" })).toThrow(/at most 32/);
    expect(() => load({ RPC_HEAVY_QUEUE: "60" })).toThrow(/RPC_HEAVY_QUEUE/);
    expect(() => load({ TRUSTED_IP_HEADER: "bad header" })).toThrow(/TRUSTED_IP_HEADER/);
    expect(() => load({ TRACKER_MAX: "2" })).toThrow(/TRACKER_MAX/);
    expect(() => load({ TRACKER_MAX_BYTES: "10" })).toThrow(/TRACKER_MAX_BYTES/);
    expect(() => load({ TRACKER_PER_SENDER: "0" })).toThrow(/TRACKER_PER_SENDER/);
  });

  it("takes every setting from the environment", () => {
    const c = load({ EXPLORER_PORT: "9000", RETH_RPC_URL: "http://reth:8545/", FAUCET_KEY_FILE: "/run/faucet/key", FAUCET_AMOUNT: "0.5", READER_PARTY: "reader::1220ab", COIN_SYMBOL: "TEST" });
    expect(c).toMatchObject({ port: 9000, rethUrl: "http://reth:8545", readerParty: "reader::1220ab", coin: { symbol: "TEST" } });
    expect(c.faucet).toMatchObject({ keyFile: "/run/faucet/key", amountWei: 5n * 10n ** 17n });
  });

  it("has no limit by network unless one is set", () => {
    expect(load().faucet).toMatchObject({ blockedAsns: [], perAsnPerHour: 0, asnDataFile: null });
    // The data file alone changes nothing and is not required.
    expect(load({ FAUCET_ASN_DATA: "/data/asn.csv.gz" }).faucet).toMatchObject({ blockedAsns: [], perAsnPerHour: 0, asnDataFile: "/data/asn.csv.gz" });
    expect(load({ FAUCET_BLOCKED_ASNS: "", FAUCET_PER_ASN_PER_HOUR: "" }).faucet).toMatchObject({ blockedAsns: [], perAsnPerHour: 0 });
  });

  it("takes the limits by network from the environment, and needs the data file with either", () => {
    const c = load({ FAUCET_BLOCKED_ASNS: "64500, 64501", FAUCET_PER_ASN_PER_HOUR: "30", FAUCET_ASN_DATA: "/data/asn.csv.gz" });
    expect(c.faucet).toMatchObject({ blockedAsns: [64500, 64501], perAsnPerHour: 30, asnDataFile: "/data/asn.csv.gz" });
    expect(load({ FAUCET_BLOCKED_ASNS: "4294967295", FAUCET_ASN_DATA: "/d" }).faucet.blockedAsns).toEqual([4294967295]);
    expect(() => load({ FAUCET_BLOCKED_ASNS: "64500" })).toThrow(/FAUCET_ASN_DATA must be set/);
    expect(() => load({ FAUCET_PER_ASN_PER_HOUR: "5" })).toThrow(/FAUCET_ASN_DATA must be set/);
    expect(() => load({ FAUCET_PER_ASN_PER_HOUR: "5", FAUCET_ASN_DATA: "  " })).toThrow(/FAUCET_ASN_DATA must be set/);
    for (const bad of ["0", "-1", "AS64500", "1.5", "64500,", ",64500", "64500,,64501", "4294967296", "abc", "64500 64501", "64500,64500", "01"]) {
      expect(() => load({ FAUCET_BLOCKED_ASNS: bad, FAUCET_ASN_DATA: "/d" }), bad).toThrow(/FAUCET_BLOCKED_ASNS/);
    }
    for (const bad of ["-1", "1.5", "many", "1e3"]) expect(() => load({ FAUCET_PER_ASN_PER_HOUR: bad, FAUCET_ASN_DATA: "/d" }), bad).toThrow(/FAUCET_PER_ASN_PER_HOUR/);
  });

  it("takes the faucet's limits, batch, line and state file from the environment", () => {
    expect(load().faucet.perNetMax).toBe(10);
    const c = load({ FAUCET_PER_IP_SECONDS: "60", FAUCET_PER_NET_MAX: "4", FAUCET_MAX_PER_HOUR: "100", FAUCET_BATCH: "10", FAUCET_QUEUE_MAX: "20", FAUCET_STATE_FILE: "/data/faucet.json" });
    expect(c.faucet).toMatchObject({ perIpSeconds: 60, perNetMax: 4, maxPerHour: 100, batch: 10, queueMax: 20, stateFile: "/data/faucet.json" });
    for (const name of ["FAUCET_PER_IP_SECONDS", "FAUCET_PER_NET_MAX", "FAUCET_MAX_PER_HOUR", "FAUCET_BATCH", "FAUCET_QUEUE_MAX"]) {
      expect(() => load({ [name]: "0" })).toThrow(name);
      expect(() => load({ [name]: "many" })).toThrow(name);
    }
  });

  it("turns the human check on only with all five settings, and names the one that is missing", () => {
    const all = { CAPTCHA_SECRET: "s", CAPTCHA_VERIFY_URL: "https://check.example/verify", CAPTCHA_SCRIPT_URL: "https://check.example/api.js", CAPTCHA_SITE_KEY: "key", CAPTCHA_WIDGET_CLASS: "human-check" };
    expect(load(all).captcha).toEqual({ secret: "s", verifyUrl: "https://check.example/verify", scriptUrl: "https://check.example/api.js", siteKey: "key", widgetClass: "human-check", hostnames: [], action: "faucet" });
    for (const name of Object.keys(all).filter((n) => n !== "CAPTCHA_SECRET")) expect(() => load({ ...all, [name]: "" })).toThrow(name);
    expect(() => load({ ...all, CAPTCHA_VERIFY_URL: "check.example" })).toThrow(/CAPTCHA_VERIFY_URL/);
    expect(() => load({ ...all, CAPTCHA_WIDGET_CLASS: "two classes" })).toThrow(/CAPTCHA_WIDGET_CLASS/);
    expect(load({ ...all, CAPTCHA_SECRET: "" }).captcha).toBeNull();
  });

  describe("the page pass", () => {
    const check = { CAPTCHA_SECRET: "s", CAPTCHA_VERIFY_URL: "https://check.example/verify", CAPTCHA_SCRIPT_URL: "https://check.example/api.js", CAPTCHA_SITE_KEY: "key", CAPTCHA_WIDGET_CLASS: "human-check" };

    it("is off unless FAUCET_PAGE_PASS is 1, and lasts 900 seconds unless FAUCET_PAGE_PASS_SECONDS says", () => {
      expect(load().faucet).toMatchObject({ pagePass: false, pagePassSeconds: 900 });
      expect(load({ FAUCET_PAGE_PASS: "0", FAUCET_PAGE_PASS_SECONDS: "" }).faucet).toMatchObject({ pagePass: false, pagePassSeconds: 900 });
      expect(load({ ...check, FAUCET_PAGE_PASS: "1" }).faucet).toMatchObject({ pagePass: true, pagePassSeconds: 900 });
      expect(load({ ...check, FAUCET_PAGE_PASS: "1", FAUCET_PAGE_PASS_SECONDS: "120" }).faucet).toMatchObject({ pagePass: true, pagePassSeconds: 120 });
    });

    it("refuses a wrong value, and the setting without the human check it rides on", () => {
      for (const bad of ["yes", "2", "true"]) expect(() => load({ ...check, FAUCET_PAGE_PASS: bad }), bad).toThrow(/FAUCET_PAGE_PASS must be 1 or 0/);
      for (const bad of ["0", "-1", "1.5", "long", "1e3"]) expect(() => load({ ...check, FAUCET_PAGE_PASS: "1", FAUCET_PAGE_PASS_SECONDS: bad }), bad).toThrow(/FAUCET_PAGE_PASS_SECONDS/);
      expect(() => load({ FAUCET_PAGE_PASS: "1" })).toThrow(/FAUCET_PAGE_PASS needs the human check/);
    });
  });

  it("takes the host and the action the human check must name, and defaults the action to faucet", () => {
    const all = { CAPTCHA_SECRET: "s", CAPTCHA_VERIFY_URL: "https://check.example/verify", CAPTCHA_SCRIPT_URL: "https://check.example/api.js", CAPTCHA_SITE_KEY: "key", CAPTCHA_WIDGET_CLASS: "human-check" };
    expect(load({ ...all, CAPTCHA_HOSTNAMES: " Ostia.Example , app.ostia.example ,", CAPTCHA_ACTION: "drip" }).captcha).toMatchObject({ hostnames: ["ostia.example", "app.ostia.example"], action: "drip" });
    expect(load({ ...all, CAPTCHA_ACTION: "" }).captcha).toMatchObject({ action: "" });
    expect(() => load({ ...all, CAPTCHA_ACTION: "two words" })).toThrow(/CAPTCHA_ACTION/);
    expect(() => load({ ...all, CAPTCHA_HOSTNAMES: "https://ostia.example/" })).toThrow(/CAPTCHA_HOSTNAMES/);
  });

  it("takes once-per-address and the Swap address for the faucet, off and none by default", () => {
    expect(load().faucet).toMatchObject({ oncePerAddress: false, swapUrl: null });
    expect(load({ FAUCET_ONCE_PER_ADDRESS: "1", FAUCET_SWAP_URL: "https://swap.example/" }).faucet).toMatchObject({ oncePerAddress: true, swapUrl: "https://swap.example/" });
    for (const off of ["", "0"]) expect(load({ FAUCET_ONCE_PER_ADDRESS: off }).faucet.oncePerAddress).toBe(false);
    expect(() => load({ FAUCET_ONCE_PER_ADDRESS: "yes" })).toThrow(/FAUCET_ONCE_PER_ADDRESS/);
    // the Swap address of the header is the fallback, and an address that is not https is ignored, as for SWAP_URL
    expect(load({ SWAP_URL: "https://swap.example/" }).faucet.swapUrl).toBe("https://swap.example/");
    expect(load({ FAUCET_SWAP_URL: "http://swap.example/", SWAP_URL: "https://other.example/" }).faucet.swapUrl).toBe("https://other.example/");
  });

  it("takes the Ledger API token file from LEDGER_TOKEN_FILE, and none when it is not set", () => {
    expect(load({ LEDGER_TOKEN_FILE: "/run/explorer/ledger-token" }).ledgerTokenFile).toBe("/run/explorer/ledger-token");
    expect(load({ LEDGER_TOKEN_FILE: "" }).ledgerTokenFile).toBeNull();
  });

  it("names the setting that is wrong", () => {
    expect(() => load({ EXPLORER_PORT: "eighty" })).toThrow(/EXPLORER_PORT/);
    expect(() => load({ RETH_RPC_URL: "127.0.0.1:8545" })).toThrow(/RETH_RPC_URL/);
    expect(() => load({ LEDGER_URL: "ftp://x" })).toThrow(/LEDGER_URL/);
    expect(() => load({ FAUCET_AMOUNT: "lots" })).toThrow(/FAUCET_AMOUNT/);
    expect(() => load({ POLL_MS: "5" })).toThrow(ConfigError);
  });

  it("stops at start, naming READER_PARTY, when the reader party is not set", () => {
    expect(() => load({ READER_PARTY: "" })).toThrow(ConfigError);
    expect(() => load({ READER_PARTY: "" })).toThrow(/READER_PARTY/);
    expect(() => loadConfig({ PINS_FILE: "guest.txt" }, () => pinsFile)).toThrow(/READER_PARTY/);
  });
});

describe("pins", () => {
  it("reads programVK and rootC from the file named by PINS_FILE, and names the file", () => {
    expect(load().pins).toEqual({ programVK: VK, rootC: ROOT, file: "guest.txt", keys: [{ fromBlock: 0, programVK: VK, rootC: ROOT, zisk: "1.3.1", kind: "plonk" }], foldKeys: [] });
  });

  it("reads the recorded session's published pins by default", () => {
    const c = loadConfig({ READER_PARTY: "reader::1220ab" }, (p) => (p.endsWith("prover/fixtures/session.txt") ? pinsFile : (() => { throw new Error(p); })()));
    expect(c.pins.file).toBe("session.txt");
  });

  it("reads the real published file when nothing else is given", () => {
    const c = loadConfig({ READER_PARTY: "reader::1220ab" });
    expect(c.pins).toEqual({
      programVK: "0xce6eccb4ad4809d565267c86e0f70052fb3bdf8fec203dffa5634df52d4298fe",
      rootC: "0xe9414e134bb6945a148a79d44c8e850e5ef582a2b0e8dbfb2428ff0a515a6e66",
      file: "session.txt",
      keys: [{
        fromBlock: 0,
        programVK: "0xce6eccb4ad4809d565267c86e0f70052fb3bdf8fec203dffa5634df52d4298fe",
        rootC: "0xe9414e134bb6945a148a79d44c8e850e5ef582a2b0e8dbfb2428ff0a515a6e66",
        // The recorded session names the release it was made with, `zisk=1.4.0-alpha`.
        zisk: "1.4.0",
        kind: "plonk",
      }],
      foldKeys: [],
    });
  });

  it("refuses a file with a missing or malformed pin, or one that cannot be read", () => {
    expect(() => parsePins(`programVK=${VK}\n`, "x.txt")).toThrow(/rootC/);
    expect(() => parsePins(`programVK=${VK}\nrootC=0x12\n`, "x.txt")).toThrow(/rootC/);
    expect(() => loadConfig({ PINS_FILE: "/nope" }, () => { throw new Error("ENOENT"); })).toThrow(/PINS_FILE/);
  });
});

describe("pin key ranges", () => {
  const VK2 = "0x" + "a2".repeat(32), ROOT2 = "0x" + "b3".repeat(32), VK3 = "0x" + "a3".repeat(32), ROOT3 = "0x" + "b4".repeat(32);
  const base = `programVK=${VK}\nrootC=${ROOT}\n`;
  const two = `${base}zisk@100=1.3.1\nprogramVK@100=${VK2}\nrootC@100=${ROOT2}\n`;

  it("reads the old two-line file as one range from block 0", () => {
    const p = parsePins(base, "x.txt");
    expect(p.keys).toEqual([{ fromBlock: 0, programVK: VK, rootC: ROOT, zisk: "1.3.1", kind: "plonk" }]);
    expect(keyFor(p, 0)).toBe(p.keys[0]);
    expect(keyFor(p, 5_000_000)).toBe(p.keys[0]);
  });

  it("reads later ranges, and the current key is the last one", () => {
    const p = parsePins(`# a switch\n${two}zisk@250=1.3.1\nprogramVK@250 = ${VK3}\nrootC@250=${ROOT3.toUpperCase().replace("0X", "0x")}\n`, "x.txt");
    expect(p.keys).toEqual([{ fromBlock: 0, programVK: VK, rootC: ROOT, zisk: "1.3.1", kind: "plonk" }, { fromBlock: 100, programVK: VK2, rootC: ROOT2, zisk: "1.3.1", kind: "plonk" }, { fromBlock: 250, programVK: VK3, rootC: ROOT3, zisk: "1.3.1", kind: "plonk" }]);
    expect(p).toMatchObject({ programVK: VK3, rootC: ROOT3, file: "x.txt" });
  });

  it("gives a block the last range that starts at or before it", () => {
    const p = parsePins(two, "x.txt");
    expect(keyFor(p, 0).programVK).toBe(VK);
    expect(keyFor(p, 99).programVK).toBe(VK);
    expect(keyFor(p, 100)).toEqual({ fromBlock: 100, programVK: VK2, rootC: ROOT2, zisk: "1.3.1", kind: "plonk" });
    expect(keyFor(p, 101).rootC).toBe(ROOT2);
  });

  it("refuses a range with only one of the pair, bad hex, a repeated or out-of-order block", () => {
    const bad = (extra: string, re: RegExp) => expect(() => parsePins(base + extra, "x.txt"), extra).toThrow(re);
    bad(`zisk@100=1.3.1\nprogramVK@100=${VK2}\n`, /needs both programVK@100= and rootC@100=/);
    bad(`zisk@100=1.3.1\nrootC@100=${ROOT2}\n`, /needs both programVK@100= and rootC@100=/);
    bad(`programVK@100=${VK2}\nrootC@100=0x12\n`, /rootC@100= line of 0x and 64 hex/);
    bad(`programVK@100=${VK2}\nrootC@100=${ROOT2.slice(0, -1)}g\n`, /rootC@100=/);
    bad(`programVK@100=\nrootC@100=${ROOT2}\n`, /programVK@100=/);
    bad(`programVK@100=${VK2}\nprogramVK@100=${VK3}\nrootC@100=${ROOT2}\n`, /programVK@100= is given twice/);
    bad(`programVK@0=${VK2}\nrootC@0=${ROOT2}\n`, /block number above 0/);
    bad(`programVK@abc=${VK2}\nrootC@abc=${ROOT2}\n`, /block number above 0/);
    bad(`programVK@-5=${VK2}\nrootC@-5=${ROOT2}\n`, /block number above 0/);
    bad(`programVK@007=${VK2}\nrootC@007=${ROOT2}\n`, /block number above 0/);
    bad(`programVK @100=${VK2}\nrootC@100=${ROOT2}\n`, /not a key line/);
    bad(`programvk@100=${VK2}\nrootc@100=${ROOT2}\n`, /not a key line/);
    bad(`programVK@ 100=${VK2}\nrootC@100=${ROOT2}\n`, /not a key line/);
    bad(`programVK@100 =${VK2}\nrootC@100=${ROOT2}\nfoo@1=2\n`, /not a key line/);
    for (const z of ["zisk =1.3.2", "zisk = 1.3.2", "Zisk=1.3.2"]) bad(`${z}\n`, /not a key line/);
    bad(`programVK=${VK2}\n`, /programVK= is given twice/);
    bad(`rootC=${ROOT2}\n`, /rootC= is given twice/);
    bad(`programVK@9007199254740992=${VK2}\nrootC@9007199254740993=${ROOT2}\n`, /block number above 0/);
    bad(`programVK@1234567890123456=${VK2}\nrootC@1234567890123456=${ROOT2}\n`, /block number above 0/);
    bad(`zisk@200=1.3.1\nprogramVK@200=${VK2}\nrootC@200=${ROOT2}\nzisk@100=1.3.1\nprogramVK@100=${VK3}\nrootC@100=${ROOT3}\n`, /increasing order/);
  });

  it("names the ZisK release of each range: zisk= for the first and zisk@<block>= for a later one", () => {
    const p = parsePins(`zisk=1.3.1\n${base}zisk@100=1.3.2\nprogramVK@100=${VK2}\nrootC@100=${ROOT2}\n`, "x.txt");
    expect(p.keys.map((k) => [k.fromBlock, k.zisk])).toEqual([[0, "1.3.1"], [100, "1.3.2"]]);
    expect(keyFor(p, 99).zisk).toBe("1.3.1");
    expect(keyFor(p, 100).zisk).toBe("1.3.2");
    expect(keyFor(p, 9_999).zisk).toBe("1.3.2");
  });

  it("reads the switch to ZisK 1.4.0: key B on 1.3.2 up to the switch block, key C on 1.4.0 from it", () => {
    const p = parsePins(`zisk=1.3.2-alpha\n${base}zisk@100 = 1.4.0-alpha\nprogramVK@100=${VK2}\nrootC@100=${ROOT2}\n`, "x.txt");
    expect(p.keys).toEqual([{ fromBlock: 0, programVK: VK, rootC: ROOT, zisk: "1.3.2", kind: "plonk" }, { fromBlock: 100, programVK: VK2, rootC: ROOT2, zisk: "1.4.0", kind: "plonk" }]);
    expect(keyFor(p, 99)).toMatchObject({ programVK: VK, rootC: ROOT, zisk: "1.3.2", kind: "plonk" });
    expect(keyFor(p, 100)).toMatchObject({ programVK: VK2, rootC: ROOT2, zisk: "1.4.0", kind: "plonk" });
    expect(() => parsePins(`zisk=1.4.1\n${base}`, "x.txt")).toThrow(/not a ZisK release/);
  });

  it("reads a two-range file, 1.3.1 and then 1.3.2, with the release at the block where it changes", () => {
    const p = parsePins(`zisk=1.3.1-alpha\n${base}zisk@100 = 1.3.2-alpha\nprogramVK@100=${VK2}\nrootC@100=${ROOT2}\n`, "x.txt");
    expect(p.keys).toEqual([{ fromBlock: 0, programVK: VK, rootC: ROOT, zisk: "1.3.1", kind: "plonk" }, { fromBlock: 100, programVK: VK2, rootC: ROOT2, zisk: "1.3.2", kind: "plonk" }]);
    expect(keyFor(p, 99)).toMatchObject({ programVK: VK, zisk: "1.3.1", kind: "plonk" });
    expect(keyFor(p, 100)).toMatchObject({ programVK: VK2, zisk: "1.3.2", kind: "plonk" });
  });

  it("puts a first range that names no release on 1.3.1, and a first range on 1.3.2 when it says so", () => {
    expect(parsePins(base, "x.txt").keys[0]!.zisk).toBe("1.3.1");
    expect(parsePins(`zisk=1.3.2\n${base}`, "x.txt").keys[0]!.zisk).toBe("1.3.2");
  });

  it("refuses a later range that names no ZisK release, whatever the first range says: the release is never guessed", () => {
    const later = `programVK@100=${VK2}\nrootC@100=${ROOT2}\n`;
    for (const head of [base, `zisk=1.3.1\n${base}`, `zisk=1.3.2-alpha\n${base}`]) {
      expect(() => parsePins(head + later, "x.txt"), head).toThrow(/the key from block 100 needs zisk@100= .*release/);
    }
    // The second later range is the one that is missing it.
    expect(() => parsePins(`${base}zisk@100=1.3.2\n${later}programVK@200=${VK3}\nrootC@200=${ROOT3}\n`, "x.txt")).toThrow(/block 200 needs zisk@200=/);
    // The first range alone, with a switch to 1.4.0 that forgot its release, is the case the switch day must not reach.
    expect(() => load({}, `zisk=1.3.2\n${base}${later}`)).toThrow(ConfigError);
  });

  it("reads DevNet's live shape, base on 1.3.1 and key B on 1.3.2 from block 15573, and the coming switch to 1.4.0 on top of it", () => {
    const B = `zisk=1.3.1\n${base}zisk@15573=1.3.2-alpha\nprogramVK@15573=${VK2}\nrootC@15573=${ROOT2}\n`;
    expect(parsePins(B, "x.txt").keys.map((k) => [k.fromBlock, k.zisk])).toEqual([[0, "1.3.1"], [15573, "1.3.2"]]);
    const C = `${B}zisk@20000=1.4.0-alpha\nprogramVK@20000=${VK3}\nrootC@20000=${ROOT3}\n`;
    const p = parsePins(C, "x.txt");
    expect(p.keys.map((k) => [k.fromBlock, k.zisk])).toEqual([[0, "1.3.1"], [15573, "1.3.2"], [20000, "1.4.0"]]);
    expect(p).toMatchObject({ programVK: VK3, rootC: ROOT3 });
  });

  it("refuses a release it does not know, a release given twice, and a release for a range that has no key", () => {
    const bad = (extra: string, re: RegExp) => expect(() => parsePins(base + extra, "x.txt"), extra).toThrow(re);
    bad("zisk=1.2.0\n", /zisk= is "1.2.0", which is not a ZisK release/);
    bad("zisk=\n", /zisk= is ""/);
    bad("zisk=1.3.2\nzisk=1.3.1\n", /zisk= is given twice/);
    bad(`zisk@100=1.4.1\nprogramVK@100=${VK2}\nrootC@100=${ROOT2}\n`, /zisk@100= is "1.4.1"/);
    bad(`zisk@100=1.3.2\nzisk@100=1.3.2\nprogramVK@100=${VK2}\nrootC@100=${ROOT2}\n`, /zisk@100= is given twice/);
    bad("zisk@100=1.3.2\n", /needs both programVK@100= and rootC@100=/);
    bad(`zisk@0=1.3.2\n`, /block number above 0/);
    bad(`zisk @100=1.3.2\n`, /not a key line/);
  });

  it("refuses at startup, naming the file", () => {
    expect(() => load({}, `${base}zisk@100=1.3.1\nprogramVK@100=${VK2}\n`)).toThrow(ConfigError);
    expect(load({}, two).pins.keys).toHaveLength(2);
  });
});

describe("pin proof kinds and the fold chain", () => {
  const VK2 = "0x" + "a2".repeat(32), ROOT2 = "0x" + "b3".repeat(32), VK3 = "0x" + "a3".repeat(32), ROOT3 = "0x" + "b4".repeat(32);
  const FOLD1 = "0x" + "f1".repeat(32), FOLD2 = "0x" + "f2".repeat(32);
  const base = `zisk=1.4.0-alpha\nprogramVK=${VK}\nrootC=${ROOT}\n`;
  /** The switch to the STARK at block 100, as the runbook writes it: all three lines at N, the program key and root of the key before N when the program does not change. */
  const stark = `${base}zisk@100=1.4.0-stark\nprogramVK@100=${VK}\nrootC@100=${ROOT}\n`;
  const fail = (text: string, re: RegExp) => expect(() => parsePins(text, "x.txt"), text).toThrow(re);

  it("reads `1.4.0-stark` as the plain STARK on ZisK 1.4.0, and `1.4.0` as PLONK", () => {
    const p = parsePins(stark, "x.txt");
    expect(p.keys).toEqual([{ fromBlock: 0, programVK: VK, rootC: ROOT, zisk: "1.4.0", kind: "plonk" }, { fromBlock: 100, programVK: VK, rootC: ROOT, zisk: "1.4.0", kind: "stark" }]);
    expect(keyFor(p, 99).kind).toBe("plonk");
    expect(keyFor(p, 100).kind).toBe("stark");
    expect(keyFor(p, 5000).kind).toBe("stark");
    expect(p.foldKeys).toEqual([]);
  });

  it("takes -alpha before -stark, as the confirmers' key ranges do, and a STARK key from block 0", () => {
    expect(parsePins(`zisk@100=1.4.0-alpha-stark\nprogramVK@100=${VK2}\nrootC@100=${ROOT2}\n${base}`, "x.txt").keys[1]).toMatchObject({ zisk: "1.4.0", kind: "stark" });
    expect(parsePins(`zisk=1.4.0-stark\nprogramVK=${VK}\nrootC=${ROOT}\n`, "x.txt").keys).toEqual([{ fromBlock: 0, programVK: VK, rootC: ROOT, zisk: "1.4.0", kind: "stark" }]);
  });

  it("refuses a STARK on a release that has none, and a STARK range with no release of its own", () => {
    fail(`${base}zisk@100=1.3.2-stark\nprogramVK@100=${VK}\nrootC@100=${ROOT}\n`, /only ZisK 1.4.0 has a STARK check/);
    fail(`zisk=1.3.1-stark\nprogramVK=${VK}\nrootC=${ROOT}\n`, /only ZisK 1.4.0 has a STARK check/);
    fail(`${base}programVK@100=${VK}\nrootC@100=${ROOT}\n`, /block 100 needs zisk@100=/);
    fail(`${base}zisk@100=1.4.0-starks\nprogramVK@100=${VK}\nrootC@100=${ROOT}\n`, /not a ZisK release/);
  });

  it("refuses a PLONK key after a STARK key: the kind never goes back", () => {
    fail(`${stark}zisk@200=1.4.0\nprogramVK@200=${VK2}\nrootC@200=${ROOT2}\n`, /block 200 goes back to PLONK proofs after a STARK key/);
    // A later STARK key (a program switch) is fine, and keeps the kind.
    const p = parsePins(`${stark}zisk@200=1.4.0-stark\nprogramVK@200=${VK2}\nrootC@200=${ROOT2}\n`, "x.txt");
    expect(p.keys.map((k) => [k.fromBlock, k.kind])).toEqual([[0, "plonk"], [100, "stark"], [200, "stark"]]);
    expect(p).toMatchObject({ programVK: VK2, rootC: ROOT2 });
  });

  it("keeps a block's key in its own range when both ranges carry the same program key and root", () => {
    const p = parsePins(stark, "x.txt");
    expect(keyFor(p, 99)).toMatchObject({ programVK: VK, rootC: ROOT, kind: "plonk" });
    expect(keyFor(p, 100)).toMatchObject({ programVK: VK, rootC: ROOT, kind: "stark" });
  });

  it("reads the fold keys as a chain of their own, from `foldRoot@<fromBlock>=`, with or without 0x", () => {
    const p = parsePins(`${stark}foldRoot@100=${FOLD1}\nfoldRoot@150=${FOLD1}\n`, "x.txt");
    expect(p.foldKeys).toEqual([{ fromBlock: 100, foldRoot: FOLD1 }, { fromBlock: 150, foldRoot: FOLD1 }]);
    expect(parsePins(`${stark}foldRoot@120=${FOLD2.slice(2).toUpperCase()}\n`, "x.txt").foldKeys).toEqual([{ fromBlock: 120, foldRoot: FOLD2 }]);
    // A fold line never replaces a leaf line.
    expect(p.keys).toEqual(parsePins(stark, "x.txt").keys);
  });

  it("refuses a fold key before the first STARK block, or with no STARK key at all", () => {
    fail(`${stark}foldRoot@99=${FOLD1}\n`, /foldRoot@99= starts before the first STARK block \(100\)/);
    fail(`${base}foldRoot@50=${FOLD1}\n`, /foldRoot@50= starts where no key has STARK proofs/);
    fail(`zisk=1.4.0-stark\nprogramVK=${VK}\nrootC=${ROOT}\nfoldRoot@1=${FOLD1}\n`.replace("foldRoot@1=", "foldRoot@0="), /needs a block number above 0/);
  });

  it("refuses a fold key that lies across a leaf switch, and takes one fold key for each side", () => {
    const switched = `${stark}zisk@200=1.4.0-stark\nprogramVK@200=${VK2}\nrootC@200=${ROOT2}\n`;
    fail(`${switched}foldRoot@100=${FOLD1}\n`, /foldRoot@100= covers blocks up to no end, and the key switches at block 200 inside it/);
    fail(`${switched}foldRoot@100=${FOLD1}\nfoldRoot@250=${FOLD2}\n`, /foldRoot@100= covers blocks up to 250, and the key switches at block 200/);
    const ok = parsePins(`${switched}foldRoot@100=${FOLD1}\nfoldRoot@200=${FOLD2}\n`, "x.txt");
    expect(ok.foldKeys).toEqual([{ fromBlock: 100, foldRoot: FOLD1 }, { fromBlock: 200, foldRoot: FOLD2 }]);
    // A fold key that starts after the switch is inside the later range.
    expect(parsePins(`${switched}foldRoot@230=${FOLD2}\n`, "x.txt").foldKeys).toEqual([{ fromBlock: 230, foldRoot: FOLD2 }]);
  });

  it("refuses a fold line that is malformed, repeated, out of order or has no block", () => {
    fail(`${stark}foldRoot@120=0x12\n`, /foldRoot@120= needs 64 hex digits/);
    fail(`${stark}foldRoot@120=\n`, /foldRoot@120= needs 64 hex digits/);
    fail(`${stark}foldRoot=${FOLD1}\n`, /not a key line/);
    fail(`${stark}foldRoot @120=${FOLD1}\n`, /not a key line/);
    fail(`${stark}foldRoot@120=${FOLD1}\nfoldRoot@120=${FOLD2}\n`, /foldRoot@120= is given twice/);
    fail(`${stark}foldRoot@130=${FOLD1}\nfoldRoot@120=${FOLD2}\n`, /foldRoot@120= does not come after the fold key before it/);
    fail(`${stark}foldRoot@01=${FOLD1}\n`, /block number above 0/);
  });

  it("starts the server with the kinds and the fold keys, and refuses at startup a file with a wrong one", () => {
    const c = load({}, `${stark}foldRoot@100=${FOLD1}\n`);
    expect(c.pins.keys.map((k) => k.kind)).toEqual(["plonk", "stark"]);
    expect(c.pins.foldKeys).toEqual([{ fromBlock: 100, foldRoot: FOLD1 }]);
    expect(() => load({}, `${stark}foldRoot@50=${FOLD1}\n`)).toThrow(ConfigError);
  });
});

describe("the builder grant's settings", () => {
  const on = { FAUCET_GITHUB_CLIENT_ID: "Iv1.abc123", FAUCET_GITHUB_CLIENT_SECRET_FILE: "/run/gh-secret", FAUCET_CLIENT_KEY_FILE: "/run/ck", FAUCET_GITHUB_REDIRECT_URL: "https://explorer.example.org/api/faucet/github/callback" };

  it("is off until a client id is set, and then has its defaults", () => {
    expect(load().faucet.github).toBeNull();
    expect(load({ FAUCET_GITHUB_CLIENT_ID: "  " }).faucet.github).toBeNull();
    expect(load(on).faucet.github).toEqual({
      clientId: "Iv1.abc123", clientSecretFile: "/run/gh-secret", redirectUrl: "https://explorer.example.org/api/faucet/github/callback", amountWei: 100n * 10n ** 18n,
      perAccountSeconds: 604800, minAccountAgeDays: 30, maxPerDay: 200,
    });
  });

  it("takes its own amount, period, age and daily cap", () => {
    const g = load({ ...on, FAUCET_BUILDER_AMOUNT: "2.5", FAUCET_BUILDER_PER_ACCOUNT_SECONDS: "3600", FAUCET_BUILDER_MIN_ACCOUNT_AGE_DAYS: "0", FAUCET_BUILDER_MAX_PER_DAY: "7" }).faucet.github!;
    expect(g).toMatchObject({ amountWei: 25n * 10n ** 17n, perAccountSeconds: 3600, minAccountAgeDays: 0, maxPerDay: 7 });
    expect(() => load({ ...on, FAUCET_BUILDER_AMOUNT: "lots" })).toThrow(/FAUCET_BUILDER_AMOUNT/);
    expect(() => load({ ...on, FAUCET_BUILDER_AMOUNT: "0" })).toThrow(/FAUCET_BUILDER_AMOUNT/);
    expect(() => load({ ...on, FAUCET_BUILDER_MAX_PER_DAY: "0" })).toThrow(/FAUCET_BUILDER_MAX_PER_DAY/);
  });

  it("refuses to start without what it needs: the secret's file, the key file, and the callback address", () => {
    expect(() => load({ ...on, FAUCET_GITHUB_CLIENT_SECRET_FILE: "" })).toThrow(/FAUCET_GITHUB_CLIENT_SECRET_FILE must be set/);
    expect(() => load({ ...on, FAUCET_CLIENT_KEY_FILE: "" })).toThrow(/FAUCET_CLIENT_KEY_FILE must be set/);
    expect(() => load({ ...on, FAUCET_GITHUB_REDIRECT_URL: "" })).toThrow(/FAUCET_GITHUB_REDIRECT_URL/);
    expect(() => load({ ...on, FAUCET_GITHUB_REDIRECT_URL: "http://explorer.example.org/api/faucet/github/callback" })).toThrow(/FAUCET_GITHUB_REDIRECT_URL/);
    expect(() => load({ ...on, FAUCET_GITHUB_REDIRECT_URL: "https://explorer.example.org/faucet" })).toThrow(/FAUCET_GITHUB_REDIRECT_URL/);
    expect(load({ ...on, FAUCET_GITHUB_REDIRECT_URL: "http://localhost:8088/api/faucet/github/callback" }).faucet.github).not.toBeNull();
    expect(() => load({ ...on, FAUCET_GITHUB_CLIENT_ID: "a b" })).toThrow(/FAUCET_GITHUB_CLIENT_ID/);
  });
});

describe("the notice file", () => {
  it("is off until OSTIA_NOTICE_FILE names a file", () => {
    expect(load().noticeFile).toBeNull();
    expect(load({ OSTIA_NOTICE_FILE: "  " }).noticeFile).toBeNull();
    expect(load({ OSTIA_NOTICE_FILE: "/var/lib/explorer/notice.json" }).noticeFile).toBe("/var/lib/explorer/notice.json");
  });
});

describe("the producer status file", () => {
  it("is off until PRODUCER_STATUS_FILE names a file", () => {
    expect(load().producerStatusFile).toBeNull();
    expect(load({ PRODUCER_STATUS_FILE: "  " }).producerStatusFile).toBeNull();
    expect(load({ PRODUCER_STATUS_FILE: "/run/explorer/producer/status.json" }).producerStatusFile).toBe("/run/explorer/producer/status.json");
  });
});

describe("the custody worker's limits file", () => {
  it("is off until CUSTODY_LIMITS_FILE names a file", () => {
    expect(load().custodyLimitsFile).toBeNull();
    expect(load({ CUSTODY_LIMITS_FILE: "  " }).custodyLimitsFile).toBeNull();
    expect(load({ CUSTODY_LIMITS_FILE: "/run/explorer/producer/custody-limits.json" }).custodyLimitsFile).toBe("/run/explorer/producer/custody-limits.json");
  });
});

describe("the buy worker's status file", () => {
  it("is off until PAID_PATH_FILE names a file", () => {
    expect(load().paidPathFile).toBeNull();
    expect(load({ PAID_PATH_FILE: "  " }).paidPathFile).toBeNull();
    expect(load({ PAID_PATH_FILE: "/run/explorer/buy/buy-status.json" }).paidPathFile).toBe("/run/explorer/buy/buy-status.json");
  });
});

describe("FAUCET_QUANTUM_AMOUNT", () => {
  const withDb = { EXPLORER_DATABASE_URL: "postgres://u@h/d" };
  it("is off, with no amount at all, when it is not set or is empty", () => {
    expect(load(withDb).faucet.quantumAmountWei).toBeUndefined();
    expect(load({ ...withDb, FAUCET_QUANTUM_AMOUNT: "" }).faucet.quantumAmountWei).toBeUndefined();
    expect(load().faucet.quantumAmountWei).toBeUndefined();
  });
  it("is a number of coins, as the builder amount is", () => {
    expect(load({ ...withDb, FAUCET_QUANTUM_AMOUNT: "5" }).faucet.quantumAmountWei).toBe(5n * 10n ** 18n);
    expect(load({ ...withDb, FAUCET_QUANTUM_AMOUNT: "2.5" }).faucet.quantumAmountWei).toBe(25n * 10n ** 17n);
    for (const bad of ["lots", "0", "-1"]) expect(() => load({ ...withDb, FAUCET_QUANTUM_AMOUNT: bad })).toThrow(/FAUCET_QUANTUM_AMOUNT/);
  });
  it("stops the server, naming it, when there is no database or the Quantum Safe page is off, and starts with both", () => {
    expect(() => load({ FAUCET_QUANTUM_AMOUNT: "5" })).toThrow(ConfigError);
    expect(() => load({ FAUCET_QUANTUM_AMOUNT: "5" })).toThrow(/FAUCET_QUANTUM_AMOUNT.*database/);
    expect(() => load({ ...withDb, FAUCET_QUANTUM_AMOUNT: "5", EXPLORER_QUANTUM: "0" })).toThrow(/FAUCET_QUANTUM_AMOUNT.*Quantum accounts page/);
    expect(load({ ...withDb, FAUCET_QUANTUM_AMOUNT: "5" }).faucet.quantumAmountWei).toBe(5n * 10n ** 18n);
  });
});

describe("GENESIS_FILE, the chain's own SLH-DSA settings", () => {
  const SLH = { time: 100, base128s: 1000, base192s: 2000, base256s: 3000, perWord: 6 };
  const genesis = (config: unknown) => (env: Record<string, string> = { GENESIS_FILE: "/g" }) =>
    loadConfig({ PINS_FILE: "/run/net/guest.txt", READER_PARTY: "reader::1220ab", ...env }, (p) => { if (p === "/g") return JSON.stringify({ config, alloc: {} }); if (p === "/run/net/guest.txt") return pinsFile; throw new Error("no such file"); });

  it("is read once from the config's ostiaSlhDsa: exactly its five keys, each a whole number", () => {
    expect(genesis({ ostiaSlhDsa: SLH })().slhDsa).toEqual(SLH);
  });

  it("is null where the file is not named or the genesis has no ostiaSlhDsa, and an ostiaMlDsa beside it does not change that", () => {
    expect(genesis({ ostiaSlhDsa: SLH })({}).slhDsa).toBeNull();
    expect(genesis({})().slhDsa).toBeNull();
    expect(genesis({ ostiaMlDsa: { time: 5, base44: 1, base65: 2, perWord: 3, extra: 4 } })().slhDsa).toBeNull();
  });

  it("stops the server, naming the setting, for a missing key, an extra key, a value that is not a whole number and a field that is not an object", () => {
    const bad: unknown[] = [
      { ...SLH, time: undefined }, { ...SLH, extra: 1 }, { ...SLH, base128s: "1000" }, { ...SLH, base192s: -1 }, { ...SLH, base256s: 1.5 }, { ...SLH, perWord: null }, { ...SLH, time: 2 ** 53 },
      null, [], 7, "ostiaSlhDsa",
    ];
    for (const v of bad) expect(() => genesis({ ostiaSlhDsa: v })(), JSON.stringify(v)).toThrow(/GENESIS_FILE \/g: ostiaSlhDsa/);
  });

  it("stops the server for a file it cannot read, as ostiaMlDsa's reader does", () => {
    expect(() => loadConfig({ PINS_FILE: "/run/net/guest.txt", READER_PARTY: "reader::1220ab", GENESIS_FILE: "/g" }, (p) => { if (p === "/g") return "not json"; return pinsFile; })).toThrow(/GENESIS_FILE \/g cannot be read/);
  });
});
