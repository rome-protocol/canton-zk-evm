import { describe, expect, it } from "vitest";
import { IndexerSettingsError, loadIndexerSettings } from "./settings.ts";

const GW = "0x" + "9A".repeat(20);

describe("the indexer's settings", () => {
  it("defaults to stage 2 behind (W1 measured inline over B1), and lowercases the gateway", () => {
    expect(loadIndexerSettings({ GATEWAY_ADDRESS: GW })).toEqual({ gateway: "0x" + "9a".repeat(20), derive: "behind", pollMs: 250, rethBehindMs: 10_000, traceTimeoutMs: 60_000, readCallGas: 100_000, genesisFile: null, journalDir: null, producerStatusFile: null, journalMs: 1000, custody: null, soft: { undonePerDay: 0, confirmP99Ms: 60_000, rerunFailedPerDay: 0, undoEventsPerHour: 3 } });
  });
  it("takes inline and the timers", () => {
    expect(loadIndexerSettings({ GATEWAY_ADDRESS: GW, INDEX_DERIVE: "inline", INDEX_POLL_MS: "500", INDEX_TRACE_TIMEOUT_MS: "90000", READ_CALL_GAS: "500000" })).toMatchObject({ derive: "inline", pollMs: 500, traceTimeoutMs: 90_000, readCallGas: 500_000 });
  });
  it("takes the genesis file's path", () => {
    expect(loadIndexerSettings({ GATEWAY_ADDRESS: GW, GENESIS_FILE: "/state/genesis.json" }).genesisFile).toBe("/state/genesis.json");
  });
  it("takes the producer's journal folder and status file, and how often the journal is read", () => {
    expect(loadIndexerSettings({ GATEWAY_ADDRESS: GW, JOURNAL_DIR: "/work/journal", PRODUCER_STATUS_FILE: "/work/status.json", INDEX_JOURNAL_MS: "500" })).toMatchObject({ journalDir: "/work/journal", producerStatusFile: "/work/status.json", journalMs: 500 });
    expect(() => loadIndexerSettings({ GATEWAY_ADDRESS: GW, INDEX_JOURNAL_MS: "10" })).toThrow(IndexerSettingsError);
  });
  it("takes the limits the soft-confirmation row is held to", () => {
    expect(loadIndexerSettings({ GATEWAY_ADDRESS: GW, SOFT_UNDONE_BLOCKS_PER_DAY: "3", SOFT_CONFIRM_P99_MS: "45000", SOFT_RERUN_FAILED_PER_DAY: "1" }).soft).toEqual({ undonePerDay: 3, confirmP99Ms: 45_000, rerunFailedPerDay: 1, undoEventsPerHour: 3 });
    expect(loadIndexerSettings({ GATEWAY_ADDRESS: GW, SOFT_UNDO_EVENTS_PER_HOUR: "5" }).soft.undoEventsPerHour).toBe(5);
    for (const env of [{ SOFT_UNDONE_BLOCKS_PER_DAY: "-1" }, { SOFT_UNDONE_BLOCKS_PER_DAY: "x" }, { SOFT_CONFIRM_P99_MS: "0" }, { SOFT_RERUN_FAILED_PER_DAY: "1.5" }, { SOFT_UNDO_EVENTS_PER_HOUR: "0" }, { SOFT_UNDO_EVENTS_PER_HOUR: "x" }]) {
      expect(() => loadIndexerSettings({ GATEWAY_ADDRESS: GW, ...env })).toThrow(IndexerSettingsError);
    }
  });
  it("takes the custody read's party and token file together, and its interval", () => {
    const party = "gateway::1220" + "cd".repeat(32);
    const env = { GATEWAY_ADDRESS: GW, GATEWAY_PARTY: party, GATEWAY_LEDGER_TOKEN_FILE: "/state/gateway.token" };
    const read = loadIndexerSettings(env).custody;
    expect(read).toMatchObject({ party, ms: 30_000, limit: 200, held: false });
    expect(read?.tokenFile).toBe(env.GATEWAY_LEDGER_TOKEN_FILE);
    expect(loadIndexerSettings({ GATEWAY_ADDRESS: GW, GATEWAY_PARTY: party, GATEWAY_LEDGER_TOKEN_FILE: "/state/gateway.token", CUSTODY_MS: "5000", CUSTODY_LIMIT: "50" }).custody).toMatchObject({ ms: 5000, limit: 50 });
    // The read is the one place the explorer reads as the gateway, so it needs both, or it is off: never the reader's own token for the gateway's party.
    for (const env of [{ GATEWAY_PARTY: party }, { GATEWAY_LEDGER_TOKEN_FILE: "/state/gateway.token" }, { GATEWAY_PARTY: party, GATEWAY_LEDGER_TOKEN_FILE: "/t", CUSTODY_MS: "10" }, { GATEWAY_PARTY: party, GATEWAY_LEDGER_TOKEN_FILE: "/t", CUSTODY_LIMIT: "0" }]) {
      expect(() => loadIndexerSettings({ GATEWAY_ADDRESS: GW, ...env })).toThrow(IndexerSettingsError);
    }
  });
  it("reads the held deposits (Daml 0.8.0) only when CUSTODY_HELD is 1, and refuses any other value", () => {
    const base = { GATEWAY_ADDRESS: GW, GATEWAY_PARTY: "gateway::1220" + "cd".repeat(32), GATEWAY_LEDGER_TOKEN_FILE: "/state/gateway.token" };
    for (const v of [undefined, "", "0"]) expect(loadIndexerSettings({ ...base, CUSTODY_HELD: v }).custody).toMatchObject({ held: false });
    expect(loadIndexerSettings({ ...base, CUSTODY_HELD: "1" }).custody).toMatchObject({ held: true });
    for (const v of ["true", "yes", "2", " 1"]) expect(() => loadIndexerSettings({ ...base, CUSTODY_HELD: v })).toThrow(/CUSTODY_HELD/);
  });
  it("refuses a missing or wrong gateway, a wrong shape and a bad number", () => {
    for (const env of [{}, { GATEWAY_ADDRESS: "0x12" }, { GATEWAY_ADDRESS: GW, INDEX_DERIVE: "later" }, { GATEWAY_ADDRESS: GW, INDEX_POLL_MS: "5" }, { GATEWAY_ADDRESS: GW, INDEX_POLL_MS: "x" }]) {
      expect(() => loadIndexerSettings(env)).toThrow(IndexerSettingsError);
    }
  });
});
