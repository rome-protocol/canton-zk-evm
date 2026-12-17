import { describe, expect, it } from "vitest";
import { SOFT_DEFAULTS, softRow, type SoftMeasures, type UndoEntry } from "./soft.ts";

const calm: SoftMeasures = {
  undone: { count: 0, first: null, atStop: 0, takenBack: 0, firstUnplanned: null },
  confirm: { count: 40, p50Ms: 9_700, p99Ms: 13_700 },
  sent: { p99Ms: 5_600 },
  rerunFailed: { count: 0, first: null },
  cantonSide: { blocks: 0, events: [] },
};
const at = (h: number, m: number, s = 0) => Date.UTC(2026, 11, 9, h, m, s);
/** One undo event whose cause was a Canton-side answer that never came: a failed Advance and the blocks cancelled behind it. */
const event = (when: number, blocks = 2, answerSeconds: number | null = 20, notFinal = 0, lost = 0) => ({ at: when, blocks, answerSeconds, notFinal, lost });

describe("the row that watches soft confirmation", () => {
  it("is ok when nothing was undone, the confirmation is quick and no transaction that ran again ended failed", () => {
    const r = softRow(calm, SOFT_DEFAULTS);
    expect(r).toMatchObject({ id: "soft_confirmation", status: "ok", detail: null });
    expect(r.value).toEqual({
      undoneBlocksLastDay: 0, undoneAtPlannedStopLastDay: 0, undoneTakenBackLastDay: 0, firstUndoneBlock: null,
      inBlockToConfirmedMs: { p50: 9_700, p99: 13_700, transactions: 40 }, sentToInBlockP99Ms: 5_600,
      rerunFailedLastDay: 0, firstRerunFailed: null,
      undoneCantonSideLastDay: 0, undoEventsLastDay: 0, undoLostTransactionsLastDay: 0, undoEvents: [],
    });
    expect(r.threshold).toEqual({ undoneBlocksPerDay: 0, confirmP99Ms: 60_000, rerunFailedPerDay: 0, undoEventsPerHour: 3 });
  });

  it("is ok on a quiet chain: no transaction in the last hour has no time to measure", () => {
    expect(softRow({ ...calm, confirm: { count: 0, p50Ms: null, p99Ms: null }, sent: { p99Ms: null } }, SOFT_DEFAULTS).status).toBe("ok");
  });

  it("is degraded when a block with transactions was undone, and names the first one", () => {
    const r = softRow({ ...calm, undone: { count: 2, first: 9_001, atStop: 0, takenBack: 0, firstUnplanned: 9_001 } }, SOFT_DEFAULTS);
    expect(r.status).toBe("degraded");
    expect(r.detail).toBe("2 blocks with transactions were undone in the last day, not at a planned stop (the first is block 9001)");
  });

  it("keeps the blocks dropped at a planned stop in the value and does not degrade for them; only the rest count against the limit", () => {
    const stopOnly = softRow({ ...calm, undone: { count: 3, first: 10, atStop: 3, takenBack: 0, firstUnplanned: null } }, SOFT_DEFAULTS);
    expect(stopOnly.status).toBe("ok");
    expect(stopOnly.value).toMatchObject({ undoneBlocksLastDay: 3, undoneAtPlannedStopLastDay: 3, firstUndoneBlock: 10 });
    const mixed = softRow({ ...calm, undone: { count: 3, first: 10, atStop: 2, takenBack: 0, firstUnplanned: 12 } }, SOFT_DEFAULTS);
    expect(mixed.status).toBe("degraded");
    expect(mixed.detail).toBe("1 block with transactions was undone in the last day, not at a planned stop (the first is block 12)");
  });

  it("keeps the blocks dropped for a held deposit that was taken back in its own field, and does not degrade the row for them", () => {
    const only = softRow({ ...calm, undone: { count: 2, first: 119_882, atStop: 0, takenBack: 2, firstUnplanned: null } }, SOFT_DEFAULTS);
    expect(only.status).toBe("ok");
    expect(only.detail).toBeNull();
    expect(only.value).toMatchObject({ undoneBlocksLastDay: 2, undoneAtPlannedStopLastDay: 0, undoneTakenBackLastDay: 2, firstUndoneBlock: 119_882 });
    const mixed = softRow({ ...calm, undone: { count: 4, first: 10, atStop: 1, takenBack: 2, firstUnplanned: 15 } }, SOFT_DEFAULTS);
    expect(mixed.status).toBe("degraded");
    expect(mixed.detail).toBe("1 block with transactions was undone in the last day, not at a planned stop (the first is block 15)");
  });

  it("is degraded when the confirmation takes longer than the limit at the 99th percentile of the last hour", () => {
    const r = softRow({ ...calm, confirm: { count: 40, p50Ms: 20_000, p99Ms: 61_000 } }, SOFT_DEFAULTS);
    expect(r.status).toBe("degraded");
    expect(r.detail).toBe("a block takes 61 s to be confirmed at the 99th percentile of the last hour, over the limit of 60 s");
    expect(softRow({ ...calm, confirm: { count: 40, p50Ms: 20_000, p99Ms: 60_000 } }, SOFT_DEFAULTS).status).toBe("ok");
  });

  it("is degraded when a transaction that ran more than once ended failed, and names the first", () => {
    const hash = "0x" + "ab".repeat(32);
    const r = softRow({ ...calm, rerunFailed: { count: 1, first: hash } }, SOFT_DEFAULTS);
    expect(r.status).toBe("degraded");
    expect(r.detail).toBe(`1 transaction that ran more than once ended failed in the last day (the first is ${hash})`);
  });

  it("the limits are settings: a count up to the limit is ok, and the row says the limits it was held to", () => {
    const m = { ...calm, undone: { count: 3, first: 5, atStop: 0, takenBack: 0, firstUnplanned: 5 }, rerunFailed: { count: 2, first: "0x01" } };
    expect(softRow(m, { ...SOFT_DEFAULTS, undonePerDay: 3, rerunFailedPerDay: 2 }).status).toBe("ok");
    const r = softRow(m, { ...SOFT_DEFAULTS, undonePerDay: 2, confirmP99Ms: 10_000, rerunFailedPerDay: 1 });
    expect(r.status).toBe("degraded");
    expect(r.threshold).toEqual({ undoneBlocksPerDay: 2, confirmP99Ms: 10_000, rerunFailedPerDay: 1, undoEventsPerHour: 3 });
    expect(r.detail!.split("; ")).toHaveLength(3);
  });

  it("never carries a path, a host or a URL", () => {
    expect(JSON.stringify(softRow({ ...calm, undone: { count: 1, first: 1, atStop: 0, takenBack: 0, firstUnplanned: 1 } }, SOFT_DEFAULTS))).not.toMatch(/\/|:\/\//);
  });
});

describe("an undo whose cause is a Canton-side answer that never came", () => {
  const one = { ...calm, undone: { count: 2, first: 166_889, atStop: 0, takenBack: 0, firstUnplanned: null }, cantonSide: { blocks: 2, events: [event(at(6, 1, 26))] } };

  it("is information: the row stays ok and its detail and value name the event and its cause", () => {
    const r = softRow(one, SOFT_DEFAULTS);
    expect(r.status).toBe("ok");
    expect(r.detail).toBe("1 event at 06:01Z: Canton did not answer in 20 s; 2 blocks re-run, all final");
    expect(r.value).toMatchObject({
      undoneBlocksLastDay: 2, undoneCantonSideLastDay: 2, firstUndoneBlock: 166_889, undoEventsLastDay: 1,
      undoEvents: [{ at: "2026-12-09T06:01:26.000Z", blocks: 2, answerSeconds: 20, notFinal: 0 }],
    });
  });

  it("says a block that is not final yet, a single block, and an answer time that is not known", () => {
    const m = (e: ReturnType<typeof event>) => softRow({ ...one, undone: { ...one.undone, count: e.blocks }, cantonSide: { blocks: e.blocks, events: [e] } }, SOFT_DEFAULTS);
    expect(m(event(at(6, 1, 26), 1, 20, 0)).detail).toBe("1 event at 06:01Z: Canton did not answer in 20 s; 1 block re-run, all final");
    expect(m(event(at(6, 1, 26), 2, 20, 3)).detail).toBe("1 event at 06:01Z: Canton did not answer in 20 s; 2 blocks re-run, 3 transactions not final yet");
    expect(m(event(at(6, 1, 26), 2, 20, 1)).detail).toBe("1 event at 06:01Z: Canton did not answer in 20 s; 2 blocks re-run, 1 transaction not final yet");
    expect(m(event(at(6, 1, 26), 2, null, 0)).detail).toBe("1 event at 06:01Z: Canton did not answer; 2 blocks re-run, all final");
    expect(m(event(at(6, 1, 26), 2, 20, 3)).status).toBe("ok");
  });

  it("names the latest of several events when there are fewer than the limit within an hour, and stays ok", () => {
    const events = [event(at(1, 0)), event(at(1, 30)), event(at(6, 1, 26))];
    const r = softRow({ ...one, undone: { count: 6, first: 10, atStop: 0, takenBack: 0, firstUnplanned: null }, cantonSide: { blocks: 6, events } }, SOFT_DEFAULTS);
    expect(r.status).toBe("ok");
    expect(r.detail).toBe("3 events in the last day, the latest at 06:01Z: Canton did not answer in 20 s; 2 blocks re-run, all final");
    expect(r.value).toMatchObject({ undoEventsLastDay: 3 });
  });

  it("is degraded when 3 or more events fall within one hour, and says so; 2 events, or 3 spread over more than an hour, are ok", () => {
    const burst = (times: number[]) => softRow({ ...one, undone: { count: 2 * times.length, first: 10, atStop: 0, takenBack: 0, firstUnplanned: null }, cantonSide: { blocks: 2 * times.length, events: times.map((t) => event(t)) } }, SOFT_DEFAULTS);
    const three = burst([at(6, 0), at(6, 20), at(6, 40)]);
    expect(three.status).toBe("degraded");
    expect(three.detail).toContain("3 undo events within one hour, the first at 06:00Z (the row is degraded from 3)");
    expect(burst([at(6, 0), at(6, 20)]).status).toBe("ok");
    expect(burst([at(6, 0), at(6, 40), at(7, 20)]).status).toBe("ok");
    expect(burst([at(6, 0), at(6, 30), at(7, 0)]).status).toBe("degraded");   // exactly one hour apart is within the hour
    expect(burst([at(6, 0), at(6, 30), at(7, 0, 1)]).status).toBe("ok");
    // the burst may be in the middle of the day's events
    expect(burst([at(1, 0), at(6, 0), at(6, 10), at(6, 20), at(9, 0)]).status).toBe("degraded");
  });

  it("holds the events per hour to a setting", () => {
    const m = { ...one, undone: { count: 4, first: 10, atStop: 0, takenBack: 0, firstUnplanned: null }, cantonSide: { blocks: 4, events: [event(at(6, 0)), event(at(6, 5))] } };
    expect(softRow(m, SOFT_DEFAULTS).status).toBe("ok");
    const r = softRow(m, { ...SOFT_DEFAULTS, undoEventsPerHour: 2 });
    expect(r.status).toBe("degraded");
    expect(r.threshold).toMatchObject({ undoEventsPerHour: 2 });
  });

  it("does not hide an undo with no such cause: only the blocks not counted as Canton-side count against the limit", () => {
    const m = { ...calm, undone: { count: 5, first: 10, atStop: 1, takenBack: 1, firstUnplanned: 40 }, cantonSide: { blocks: 2, events: [event(at(6, 1, 26))] } };
    const r = softRow(m, SOFT_DEFAULTS);
    expect(r.status).toBe("degraded");
    expect(r.detail).toBe("1 block with transactions was undone in the last day, not at a planned stop (the first is block 40); 1 event at 06:01Z: Canton did not answer in 20 s; 2 blocks re-run, all final");
    // with the other cause gone the same Canton-side event is ok
    expect(softRow({ ...m, undone: { count: 4, first: 10, atStop: 1, takenBack: 1, firstUnplanned: null } }, SOFT_DEFAULTS).status).toBe("ok");
  });

  it("is degraded when a transaction of the undone blocks was lost, and says it; a transaction still waiting is not lost", () => {
    const m = (e: ReturnType<typeof event>) => softRow({ ...one, cantonSide: { blocks: 2, events: [e] } }, SOFT_DEFAULTS);
    const lost = m(event(at(6, 1, 26), 2, 20, 0, 1));
    expect(lost.status).toBe("degraded");
    expect(lost.detail).toBe("1 transaction of the undo at 06:01Z was lost; 1 event at 06:01Z: Canton did not answer in 20 s; 2 blocks re-run, 1 transaction lost");
    expect(lost.value).toMatchObject({ undoLostTransactionsLastDay: 1, undoEvents: [{ blocks: 2, notFinal: 0, lost: 1 }] });
    expect(m(event(at(6, 1, 26), 2, 20, 0, 3)).detail).toContain("3 transactions of the undo at 06:01Z were lost");
    expect(m(event(at(6, 1, 26), 2, 20, 2, 1)).detail).toBe("1 transaction of the undo at 06:01Z was lost; 1 event at 06:01Z: Canton did not answer in 20 s; 2 blocks re-run, 2 transactions not final yet, 1 transaction lost");
    expect(m(event(at(6, 1, 26), 2, 20, 2, 0)).status).toBe("ok");
    // an older event with a lost transaction is named too, though it is not the newest
    const old = softRow({ ...one, cantonSide: { blocks: 4, events: [event(at(2, 0), 2, 20, 0, 1), event(at(6, 1, 26))] } }, SOFT_DEFAULTS);
    expect(old.status).toBe("degraded");
    expect(old.detail).toContain("1 transaction of the undo at 02:00Z was lost");
  });

  it("does not hide a re-run that failed, or a slow confirmation", () => {
    expect(softRow({ ...one, rerunFailed: { count: 1, first: "0x01" } }, SOFT_DEFAULTS).status).toBe("degraded");
    expect(softRow({ ...one, confirm: { count: 40, p50Ms: 20_000, p99Ms: 61_000 } }, SOFT_DEFAULTS).status).toBe("degraded");
  });

  it("keeps the value to the newest 10 events", () => {
    const events = Array.from({ length: 12 }, (_, i) => event(at(0, 0) + i * 2 * 3_600_000));
    const r = softRow({ ...one, undone: { count: 24, first: 10, atStop: 0, takenBack: 0, firstUnplanned: null }, cantonSide: { blocks: 24, events } }, SOFT_DEFAULTS);
    expect((r.value as { undoEvents: unknown[]; undoEventsLastDay: number }).undoEvents).toHaveLength(10);
    expect(r.value).toMatchObject({ undoEventsLastDay: 12 });
  });
});

describe("an undo whose transactions are all final is history, not an open problem", () => {
  const entry = (over: Partial<UndoEntry> = {}): UndoEntry => ({ at: at(0, 28, 36), first: 213_375, last: 213_375, attempts: 5, transactions: 7, cause: "proof failed", notFinal: 0, lost: 0, ...over });
  const undone = (count: number, resolved: number, firstUnplanned: number | null) => ({ count, first: 213_375, atStop: 0, takenBack: 0, firstUnplanned, resolved });

  it("is ok when every unplanned undone block is resolved, and lists the entry as history in the value", () => {
    const r = softRow({ ...calm, undone: undone(5, 5, null), history: [entry()] }, SOFT_DEFAULTS);
    expect(r.status).toBe("ok");
    expect(r.detail).toBeNull();
    expect(r.value).toMatchObject({
      undoneBlocksLastDay: 5,
      undoHistory: [{ at: "2026-12-09T00:28:36.000Z", first: 213_375, last: 213_375, attempts: 5, transactions: 7, cause: "proof failed", notFinal: 0, lost: 0 }],
    });
  });

  it("counts only the blocks that are not resolved against the limit, and names the first of those", () => {
    const r = softRow({ ...calm, undone: undone(5, 3, 213_375), history: [entry({ notFinal: 1 })] }, SOFT_DEFAULTS);
    expect(r.status).toBe("degraded");
    expect(r.detail).toBe("2 blocks with transactions were undone in the last day, not at a planned stop (the first is block 213375)");
    expect(r.value).toMatchObject({ undoHistory: [{ notFinal: 1 }] });
  });

  it("does not hide a burst of Canton-side events, nor a re-run that ended failed, beside a resolved undo", () => {
    const events = [event(at(6, 0)), event(at(6, 20)), event(at(6, 40))];
    const burst = softRow({ ...calm, undone: undone(11, 5, null), cantonSide: { blocks: 6, events }, history: [entry()] }, SOFT_DEFAULTS);
    expect(burst.status).toBe("degraded");
    expect(burst.detail).toContain("3 undo events within one hour, the first at 06:00Z");
    expect(softRow({ ...calm, undone: undone(5, 5, null), rerunFailed: { count: 1, first: "0x01" }, history: [entry()] }, SOFT_DEFAULTS).status).toBe("degraded");
  });

  it("keeps the newest 10 entries, oldest first, and leaves the key out when there are none", () => {
    const history = Array.from({ length: 12 }, (_, i) => entry({ first: i, last: i, at: at(0, 0) + i * 60_000 }));
    const r = softRow({ ...calm, undone: undone(60, 60, null), history }, SOFT_DEFAULTS);
    const listed = (r.value as { undoHistory: { first: number }[] }).undoHistory;
    expect(listed.map((e) => e.first)).toEqual([2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
    expect(softRow({ ...calm, history: [] }, SOFT_DEFAULTS).value).not.toHaveProperty("undoHistory");
  });
});
