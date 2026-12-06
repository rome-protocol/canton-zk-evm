import { afterEach, describe, expect, it, vi } from "vitest";
import { BLOCK_RECORD_TEMPLATE, CHECKPOINT_RECORD_TEMPLATE, READER_ENDPOINTS, createLedger, LedgerError, type CheckpointRecord } from "./ledger.ts";
import {
  checkpoint, checkpointFields, CHECKPOINT_RECORD_ID, createdEvent, FAKE_CONFIRMER, FAKE_OPERATOR, FAKE_PARTICIPANT, FAKE_READER, RECORD_ID, recordFields, startFakeLedger, transaction, type FakeLedger,
} from "../test/fake-ledger.ts";

let fake: FakeLedger | undefined;
afterEach(async () => { await fake?.close(); fake = undefined; });
const ledger = async (items: ReturnType<typeof transaction>[], opts: Parameters<typeof startFakeLedger>[1] = {}, party: string | null = FAKE_READER, pageSize?: number) => {
  fake = await startFakeLedger(items, opts);
  return createLedger(fake.url, 2000, party, pageSize);
};

describe("the ledger end", () => {
  it("reads the offset, and takes a ledger with no offset to be empty", async () => {
    const l = await ledger([], { ledgerEnd: 41 });
    expect(await l.ledgerEnd()).toBe(41);
    expect(await (await ledger([])).ledgerEnd()).toBe(0);
  });
});

describe("checkpoint records", () => {
  const cp = (offset: number, over: Record<string, unknown> = {}, updateId = `cp${offset}`) =>
    transaction(offset, updateId, [createdEvent(offset, checkpointFields(over), CHECKPOINT_RECORD_ID)], "2026-12-07T10:00:00.000Z");
  /** The pages of a walk, with the checkpoints each page of the walk handed over before it. */
  async function walk(items: ReturnType<typeof transaction>[], opts: Parameters<typeof startFakeLedger>[1] = {}, pageSize?: number) {
    const l = await ledger(items, opts, FAKE_READER, pageSize);
    const log: string[] = [];
    const cps: CheckpointRecord[] = [];
    for await (const page of l.recordPages(0, 100, async (rows) => { cps.push(...rows); log.push(`checkpoints ${rows.map((r) => r.firstNumber)}`); })) log.push(`blocks ${page.map((r) => r.number)}`);
    return { log, cps, l };
  }

  it("reads every field of a checkpoint record, with its update id and times, and the keys as 0x", async () => {
    const { cps } = await walk([cp(7)]);
    expect(cps).toEqual([{
      updateId: "cp7", offset: 7, recordTime: "2026-12-07T10:00:00.000Z", contractId: "0000000007", chainId: 770101, firstNumber: 10, lastNumber: 13, count: 4,
      startHashChain: "0x" + "a1".repeat(32), endHashChain: "0x" + "a2".repeat(32), programVK: "0x" + "31".repeat(32), rootC: "0x" + "32".repeat(32), foldRoot: "0x" + "33".repeat(32),
      proofHex: "ff".repeat(64),
    }]);
  });

  it("hands the checkpoints of a page over before the page's block records, and a page with only a checkpoint gives no empty page", async () => {
    const block = (n: number) => transaction(n, `u${n}`, [createdEvent(n, recordFields({ number: String(n) }))]);
    const { log } = await walk([block(1), block(2), cp(3), block(4), cp(5)], {}, 3);
    expect(log).toEqual(["checkpoints 10", "blocks 1,2", "checkpoints 10", "blocks 4"]);
    // A page of a checkpoint alone is handed over with no block page after it.
    expect((await walk([cp(5)])).log).toEqual(["checkpoints 10"]);
  });

  it("reads one update that holds a block record and a checkpoint record, and the block-record walk without a callback keeps only the blocks", async () => {
    const both = transaction(7, "u7", [createdEvent(7), createdEvent(7, checkpointFields(), CHECKPOINT_RECORD_ID)]);
    const { log } = await walk([both]);
    expect(log).toEqual(["checkpoints 10", "blocks 3"]);
    expect((await (await ledger([both])).records(0, 7)).map((r) => r.number)).toEqual([3]);
  });

  it("refuses a checkpoint record whose window or keys are not valid", async () => {
    for (const over of [{ count: "1", lastNumber: "10" }, { lastNumber: "14" }, { firstNumber: "-1" }, { programVK: "zz".repeat(32) }, { foldRoot: "33".repeat(31) }, { startHashChain: "0x" + "a1".repeat(32) }, { proofHex: "" }, { proofHex: "f" }, { proofHex: undefined }, { chainId: "x" }]) {
      await expect(walk([cp(7, over)]), JSON.stringify(over)).rejects.toThrow(LedgerError);
    }
  });

  it("asks for the checkpoint template too, and when the participant has not vetted the package that has it (Daml before 0.9.0) it reads the block records without it and does not ask again for a while", async () => {
    const block = (n: number) => transaction(n, `u${n}`, [createdEvent(n, recordFields({ number: String(n) }))]);
    const l = await ledger([block(1), block(2)], { lacks: ["CheckpointRecord"] });
    expect((await l.records(0, 2)).map((r) => r.number)).toEqual([1, 2]);
    const asked = () => fake!.requests.filter((r) => r.path === "/v2/updates").map((r) => JSON.stringify(r.body).includes("CheckpointRecord"));
    expect(asked()).toEqual([true, false]); // refused, then the same call without it
    await l.records(0, 2);
    expect(asked().slice(2)).toEqual([false]);
  });

  it("falls back on the participant's other not-found code too (the package name is unknown), and on a code of the template by package id", async () => {
    for (const lackCode of ["PACKAGE_NAMES_NOT_FOUND", "TEMPLATES_OR_INTERFACES_NOT_FOUND"]) {
      const l = await ledger([transaction(1, "u1", [createdEvent(1, recordFields({ number: "1" }))])], { lacks: ["CheckpointRecord"], lackCode });
      expect((await l.records(0, 1)).map((r) => r.number), lackCode).toEqual([1]);
    }
  });

  it("falls back only on the participant's not-found code for the template: any other 404 stops the walk, so no checkpoint record is passed by the cursor", async () => {
    const l = await ledger([], { updatesNotFound: true });
    await expect(l.records(0, 5)).rejects.toThrow(/HTTP 404/);
    // One call only: no fallback request, and no pause that would skip records.
    expect(fake!.requests.filter((r) => r.path === "/v2/updates")).toHaveLength(1);
  });

  it("says once that the checkpoint template is left out, when the fallback starts", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    try {
      const l = await ledger([], { lacks: ["CheckpointRecord"] });
      await l.records(0, 5);
      await l.records(0, 5);
      expect(warn).toHaveBeenCalledTimes(1);
      expect(String(warn.mock.calls[0]?.[0])).toMatch(/checkpoint/i);
      // Ten minutes on, the template is asked for again and refused again: still the one warning.
      const now = Date.now();
      const clock = vi.spyOn(Date, "now").mockReturnValue(now + 11 * 60_000);
      try {
        await l.records(0, 5);
        expect(warn).toHaveBeenCalledTimes(1);
      } finally { clock.mockRestore(); }
    } finally { warn.mockRestore(); }
  });

  it("does not take a refusal of the block record's own template for a missing checkpoint template", async () => {
    const l = await ledger([], { lacks: ["BlockRecord"] });
    await expect(l.records(0, 5)).rejects.toThrow(/HTTP 404/);
  });
});

describe("block records", () => {
  it("reads every field of a record, with its update id and record time, and the hashes as 0x", async () => {
    const l = await ledger([transaction(7, "1220" + "19".repeat(32), [createdEvent(7)], "2026-10-04T01:37:15.412Z")]);
    expect(await l.records(0, 7)).toEqual([{
      updateId: "1220" + "19".repeat(32), offset: 7, recordTime: "2026-10-04T01:37:15.412Z", chainId: 770101, number: 3,
      blockHash: "0x" + "35".repeat(32), parentHash: "0x" + "0b".repeat(32),
      headerHex: "f9".repeat(40), txsHex: "02".repeat(20), proofHex: "ee".repeat(1344), proofSha256: null, operator: FAKE_OPERATOR, confirmer: FAKE_CONFIRMER,
      synchronizerId: "sync::1220" + "99".repeat(32), effectiveAt: "2026-10-04T01:37:15.412Z", contractId: "0000000007",
      template: { packageId: "abc123def456", module: "Zk.Chain", entity: "BlockRecord" }, signatories: [FAKE_OPERATOR, FAKE_CONFIRMER],
    }]);
  });

  it("keeps the synchronizer, effective time, contract, template and signatories, and drops the observers, the builder and the reader", async () => {
    const event = createdEvent(7);
    (event.CreatedEvent as Record<string, unknown>).observers = ["observer::1220" + "77".repeat(32)];
    const l = await ledger([transaction(7, "u1", [event])]);
    const [r] = await l.records(0, 7);
    const everything = JSON.stringify(r);
    expect(everything).not.toContain("observer::");
    expect(everything).not.toContain("builder::");
    expect(everything).not.toContain(FAKE_READER);
    expect(r!.signatories).toEqual([FAKE_OPERATOR, FAKE_CONFIRMER]);
  });

  it("refuses a record whose template id or signatories are not valid", async () => {
    const noSigners = createdEvent(7);
    (noSigners.CreatedEvent as Record<string, unknown>).signatories = [];
    await expect((await ledger([transaction(7, "u1", [noSigners])])).records(0, 7)).rejects.toThrow(/signatories/);
    await expect((await ledger([transaction(7, "u1", [createdEvent(7, recordFields(), "a:b:Zk.Chain:BlockRecord")])])).records(0, 7)).rejects.toThrow(/template/);
  });

  describe("the proof of a record", () => {
    const SHA = "ab".repeat(32);
    const read = async (over: Record<string, unknown>) => (await (await ledger([transaction(7, "u1", [createdEvent(7, recordFields(over))])])).records(0, 7))[0]!;

    it("reads a record with no proofSha256 (absent, as under the older package, or null) as a PLONK block, as it always did", async () => {
      expect(await read({})).toMatchObject({ proofHex: "ee".repeat(1344), proofSha256: null });
      expect(await read({ proofSha256: null })).toMatchObject({ proofHex: "ee".repeat(1344), proofSha256: null });
    });

    it("reads a record with a proofSha256 and an empty proofHex, as Daml sends a STARK block, with no proof bytes", async () => {
      expect(await read({ proofSha256: SHA, proofHex: "" })).toMatchObject({ proofHex: "", proofSha256: SHA, number: 3, headerHex: "f9".repeat(40) });
    });

    it("still refuses a PLONK record with an empty or missing proofHex", async () => {
      await expect(read({ proofHex: "" })).rejects.toThrow(/proofHex/);
      await expect(read({ proofSha256: null, proofHex: "" })).rejects.toThrow(/proofHex/);
      await expect(read({ proofHex: undefined })).rejects.toThrow(/has no proofHex/);
    });

    it("refuses a hash that is not 64 lowercase hex digits, and a record that has a hash and proof bytes", async () => {
      for (const bad of ["AB".repeat(32), "ab".repeat(31), "0x" + SHA, "zz".repeat(32), "", 7, {}]) {
        await expect(read({ proofSha256: bad, proofHex: "" }), String(bad)).rejects.toThrow(/proofSha256 that is not 64 lowercase hex digits/);
      }
      await expect(read({ proofSha256: SHA })).rejects.toThrow(/proofSha256 and also proof bytes/);
    });

    it("needs the proofHex field even when the record has a hash: Daml sends it empty, never leaves it out", async () => {
      await expect(read({ proofSha256: SHA, proofHex: undefined })).rejects.toThrow(/has no proofHex/);
    });
  });

  it("reads the participant's own id", async () => {
    const l = await ledger([]);
    expect(await l.participantId()).toBe(FAKE_PARTICIPANT);
  });

  it("keeps a block with no transactions, with its txsHex as the empty string the record holds", async () => {
    const l = await ledger([transaction(7, "u1", [createdEvent(7, recordFields({ txsHex: "" }))])]);
    const got = await l.records(0, 7);
    expect(got).toHaveLength(1);
    expect(got[0]!.txsHex).toBe("");
    await expect((await ledger([transaction(7, "u1", [createdEvent(7, recordFields({ txsHex: "0" }))])])).records(0, 7)).rejects.toThrow(/txsHex/);
  });

  it("asks only for the reader party and the block record template, as the ACS delta, up to the ledger end it was given", async () => {
    const l = await ledger([transaction(7, "u1", [createdEvent(7)])]);
    await l.records(4, 9);
    expect(fake!.requests).toHaveLength(2); // the second, from offset 7, comes back empty and ends the walk
    expect(fake!.requests.map((r) => r.body?.beginExclusive)).toEqual([4, 7]);
    const { method, path, body } = fake!.requests[0]!;
    expect([method, path]).toEqual(["POST", "/v2/updates"]);
    expect(body).toEqual({
      beginExclusive: 4, endInclusive: 9,
      updateFormat: { includeTransactions: {
        eventFormat: { filtersByParty: { [FAKE_READER]: { cumulative: [BLOCK_RECORD_TEMPLATE, CHECKPOINT_RECORD_TEMPLATE].map((templateId) => ({ identifierFilter: { TemplateFilter: { value: { templateId, includeCreatedEventBlob: false } } } })) } }, verbose: false },
        transactionShape: "TRANSACTION_SHAPE_ACS_DELTA",
      } },
    });
  });

  it("calls only the ledger end and the updates, and refuses any other endpoint before it makes a call", async () => {
    const l = await ledger([transaction(7, "u1", [createdEvent(7)])]);
    await l.ledgerEnd();
    await l.records(0, 7);
    expect(fake!.requests.map((r) => `${r.method} ${r.path}`)).toEqual(["GET /v2/state/ledger-end", "POST /v2/updates"]);
    expect([...READER_ENDPOINTS]).toEqual(["GET /v2/state/ledger-end", "POST /v2/updates", "GET /v2/parties/participant-id"]);
    for (const [m, p] of [["POST", "/v2/commands/submit-and-wait"], ["POST", "/v2/state/active-contracts"], ["GET", "/v2/updates"], ["POST", "/v2/updates/update-by-offset"]] as const) {
      await expect(l.call(m, p)).rejects.toThrow(/not on the list/);
    }
    expect(fake!.requests).toHaveLength(2);
  });

  it("follows the pages of an answer, in offset order, and skips checkpoints", async () => {
    const items = [1, 2, 3, 4, 5].map((n) => transaction(n * 2, `u${n}`, [createdEvent(n * 2, recordFields({ number: String(n) }))]));
    const l = await ledger([...items.slice(0, 2), checkpoint(5), ...items.slice(2)], {}, FAKE_READER, 2);
    const got = await l.records(0, 10);
    expect(got.map((r) => r.number)).toEqual([1, 2, 3, 4, 5]);
    expect(fake!.requests.map((r) => r.body?.beginExclusive)).toEqual([0, 4, 6]);
    expect(fake!.requests.every((r) => r.query.get("limit") === "2")).toBe(true);
  });

  it("gives the records a page at a time, asking for the next page only when the caller comes back for it", async () => {
    const items = [1, 2, 3, 4, 5].map((n) => transaction(n * 2, `u${n}`, [createdEvent(n * 2, recordFields({ number: String(n) }))]));
    const l = await ledger(items, {}, FAKE_READER, 2);
    const seen: number[][] = [];
    const asked: number[] = [];
    for await (const page of l.recordPages(0, 10)) {
      seen.push(page.map((r) => r.number));
      asked.push(fake!.requests.length);
    }
    expect(seen).toEqual([[1, 2], [3, 4], [5]]);
    expect(asked).toEqual([1, 2, 3]);
  });

  it("keeps going when a page is shorter than the limit but records remain, as when Canton caps the limit below ours", async () => {
    const items = [1, 2, 3, 4, 5].map((n) => transaction(n, `u${n}`, [createdEvent(n, recordFields({ number: String(n) }))]));
    const l = await ledger(items, { cap: 2 }, FAKE_READER, 100);
    expect((await l.records(0, 5)).map((r) => r.number)).toEqual([1, 2, 3, 4, 5]);
    expect(fake!.requests.map((r) => r.body?.beginExclusive)).toEqual([0, 2, 4]);
  });

  it("stops at an empty answer, even when the ledger end is further on", async () => {
    const l = await ledger([transaction(2, "u1", [createdEvent(2)])]);
    expect(await l.records(0, 9)).toHaveLength(1);
    expect(fake!.requests.map((r) => r.body?.beginExclusive)).toEqual([0, 2]);
  });

  it("asks for nothing when there is nothing new", async () => {
    const l = await ledger([]);
    expect(await l.records(9, 9)).toEqual([]);
    expect(fake!.requests).toHaveLength(0);
  });

  it("keeps nothing but the block record: other contracts and archived events in the same update are ignored", async () => {
    const other = createdEvent(7, { secret: "u and v's terms" }, "abc123def456:Zk.Chain:DvpTerms");
    const archived = { ArchivedEvent: { offset: 7, nodeId: 1, contractId: "00", templateId: RECORD_ID } };
    const l = await ledger([transaction(7, "u1", [other, archived as never, createdEvent(7)])]);
    const got = await l.records(0, 7);
    expect(got).toHaveLength(1);
    expect(JSON.stringify(got)).not.toContain("terms");
  });
});

describe("updates with no block record", () => {
  it("skips a gas-cap change (other contracts created and archived, no record), and a transaction with no events, between records", async () => {
    const cap = createdEvent(4, { operator: FAKE_OPERATOR, confirmer: FAKE_CONFIRMER, gasCap: "60000000" }, "abc123def456:Zk.Chain:ZkChain");
    const archived = { ArchivedEvent: { offset: 4, nodeId: 1, contractId: "00", templateId: "abc123def456:Zk.Chain:GasCapProposal" } };
    const items = [
      transaction(2, "u1", [createdEvent(2, recordFields({ number: "1" }))]),
      transaction(4, "u2", [archived as never, cap]),
      transaction(5, "u3", []),
      transaction(6, "u4", [createdEvent(6, recordFields({ number: "2", txsHex: "" }))]),
    ];
    const l = await ledger(items);
    expect((await l.records(0, 6)).map((r) => r.number)).toEqual([1, 2]);
  });

  it("gives no records for a range whose only update is a gas-cap change", async () => {
    const cap = createdEvent(4, { operator: FAKE_OPERATOR, confirmer: FAKE_CONFIRMER, gasCap: "60000000" }, "abc123def456:Zk.Chain:ZkChain");
    const l = await ledger([transaction(4, "u2", [cap])]);
    expect(await l.records(0, 4)).toEqual([]);
  });
});

describe("when Canton's answer cannot be used", () => {
  const bad = (over: Record<string, unknown>) => ledger([transaction(7, "u1", [createdEvent(7, recordFields(over))])]);

  it("names the update and the field of a record that is malformed", async () => {
    await expect((await bad({ proofHex: undefined })).records(0, 7)).rejects.toThrow(/u1.*proofHex/);
    await expect((await bad({ blockHash: "35" })).records(0, 7)).rejects.toThrow(/blockHash/);
    await expect((await bad({ headerHex: "F9" })).records(0, 7)).rejects.toThrow(/headerHex/);
    await expect((await bad({ number: "three" })).records(0, 7)).rejects.toThrow(/number/);
    await expect((await bad({ operator: "" })).records(0, 7)).rejects.toThrow(/operator/);
  });

  it("refuses a record time that is not a time", async () => {
    const l = await ledger([transaction(7, "u1", [createdEvent(7)], "yesterday")]);
    await expect(l.records(0, 7)).rejects.toThrow(/recordTime/);
  });

  it("reports an HTTP error, and a ledger that cannot be reached", async () => {
    const down = await ledger([], { httpStatus: 503 });
    await expect(down.ledgerEnd()).rejects.toThrow(/HTTP 503/);
    await fake!.close();
    await expect(down.ledgerEnd()).rejects.toThrow(LedgerError);
  });

  it("needs the reader party, and says which setting names it", async () => {
    const l = await ledger([], {}, null);
    await expect(l.records(0, 1)).rejects.toThrow(/READER_PARTY/);
    expect(fake!.requests).toHaveLength(0);
  });
});
