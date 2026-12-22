/** The internal calls of a frame transaction follow each frame's own result (and its atomic batch), not the receipt's single status. */
import { describe, expect, it } from "vitest";
import { voidedFrames } from "../../src/pages/txFrames.ts";
import { COUNTER, ENTRY_POINT, REVERTER, SENDER, SINK, WB, WB_STATUSES, asRead, entry, facts, made, root, wbEntries, wbFrames } from "../../test/frame-results.ts";
import { deriveFrames, PARENT_FAILED } from "./calls.ts";

/** The trace as the indexer reads it from the node: the empty root, then the frames' entries. */
const traced = (entries: ReturnType<typeof wbEntries>) => [root(), ...entries].map(asRead);
const errors = (r: ReturnType<typeof deriveFrames>) => r.calls.map((c) => [c.traceAddress.join("."), c.error]);
/** The trace the recorded run gave, with a creation under the last frame and a failed inner call under it that holds a call under it. */
const nested = () => [...wbEntries(), made([3, 0], "0x" + "c1".repeat(20)), entry([3, 1], { value: "2", error: "Reverted" }), entry([3, 1, 0], { value: "3" }), entry([3, 2], { to: SINK, value: "4" })];

describe("the internal calls of a frame transaction", () => {
  it("T1: keeps the effect of a frame that worked when another frame failed, and voids the one that reverted", () => {
    const r = deriveFrames(0, false, traced(wbEntries()), WB());
    expect(errors(r)).toEqual([["1", null]]);
    expect(r.calls[0]).toMatchObject({ value: 7n, to: SINK });
    expect(voidedFrames(wbEntries(), false, WB())).toEqual([false, false, true, false]);
    expect(voidedFrames([root(), ...wbEntries()], false, WB())).toEqual([false, false, false, true, false]);
  });

  it("T2: writes a created row for a contract a successful frame made, with a call row of no error", () => {
    const r = deriveFrames(0, false, traced([...wbEntries(), made([3, 0], "0x" + "c1".repeat(20))]), WB());
    expect(r.created.map((c) => [c.address, c.traceAddress])).toEqual([["0x" + "c1".repeat(20), [3, 0]]]);
    expect(errors(r)).toEqual([["1", null], ["3.0", null]]);
  });

  it("T3: a call that failed inside a frame that worked keeps its own error, voids what is under it, and leaves its sibling alone", () => {
    const r = deriveFrames(0, false, traced(nested()), WB());
    expect(errors(r)).toEqual([["1", null], ["3.0", null], ["3.1", "Reverted"], ["3.1.0", PARENT_FAILED], ["3.2", null]]);
    expect(r.created).toHaveLength(1);
  });

  it("T4: an atomic batch that a later failure undid voids the frame before it, which shows no error of its own, and leaves a frame outside the batch alone", () => {
    const flagged = facts(wbFrames(), WB_STATUSES, [2]);
    const r = deriveFrames(0, false, traced(nested()), flagged);
    expect(errors(r)).toEqual([["1", PARENT_FAILED], ["3.0", null], ["3.1", "Reverted"], ["3.1.0", PARENT_FAILED], ["3.2", null]]);
    expect(voidedFrames(wbEntries(), false, flagged)).toEqual([false, true, true, false]);
  });

  it("T4: the skipped form of the batch, where the frame after the failed one was skipped and has no entry", () => {
    const skipped = facts(wbFrames(), [1, 1, 1, 0, 2], [2, 3]);
    expect(voidedFrames(wbEntries().slice(0, 3), false, skipped)).toEqual([false, true, true]);
    expect(errors(deriveFrames(0, false, traced(wbEntries().slice(0, 3)), skipped))).toEqual([["1", PARENT_FAILED]]);
  });

  it("T5: voids nothing when every frame worked", () => {
    const frames = wbFrames().filter((_, i) => i !== 3);
    const entries = [wbEntries()[0]!, wbEntries()[1]!, wbEntries()[3]!].map((e, i) => ({ ...e, traceAddress: [i] }));
    const all = facts(frames, [1, 1, 1, 1]);
    expect(voidedFrames(entries, true, all)).toEqual([false, false, false]);
    expect(errors(deriveFrames(0, true, traced(entries), all))).toEqual([["1", null]]);
  });

  it("T6: gives every frame its own error when all the sender frames failed, and voids what is under them", () => {
    const frames = wbFrames().map((f) => (f.mode === 2 ? { ...f, value: 5n } : f));
    const failed = facts(frames, [1, 1, 0, 0, 0]);
    const entries = [
      wbEntries()[0]!,
      entry([1], { to: SINK, value: "5", error: "Reverted" }), entry([1, 0], { value: "1" }),
      entry([2], { to: wbFrames()[3]!.target!, value: "5", error: "Reverted" }),
      entry([3], { to: COUNTER, value: "5", error: "Reverted" }),
    ];
    expect(errors(deriveFrames(0, false, traced(entries), failed))).toEqual([["1", "Reverted"], ["1.0", PARENT_FAILED], ["2", "Reverted"], ["3", "Reverted"]]);
  });

  it("decides a child that matches no frame by errors alone, and never reads the transaction's status once it has the frames", () => {
    const strange = [...wbEntries(), entry([4], { to: "0x" + "ee".repeat(20), value: "9" })];
    expect(voidedFrames(strange, true, WB())).toEqual([false, false, true, false, false]);
  });

  it("reads a trace whose root is a frame, not the empty root, as before: the entries under the root are the calls the frames made, never matched to the transaction's frames", () => {
    const X = "0x" + "11".repeat(20);
    // A batch of a frame that sends 5 to X and one that reverts, then the last frame, which itself sends 5 to X and 2 to SINK.
    const frames = [wbFrames()[1]!, { ...wbFrames()[2]!, target: X, value: 5n }, wbFrames()[3]!, wbFrames()[4]!];
    const oneFrame = [entry([], { from: SENDER, to: COUNTER }), entry([0], { from: COUNTER, to: X, value: "5" }), entry([1], { from: COUNTER, to: SINK, value: "2" })].map(asRead);
    const undone = facts(frames, [1, 1, 0, 1], [1]);
    expect(deriveFrames(0, false, oneFrame, undone)).toEqual(deriveFrames(0, false, oneFrame));
    expect(errors(deriveFrames(0, false, oneFrame, undone))).toEqual([["0", PARENT_FAILED], ["1", PARENT_FAILED]]);
    const worked = facts(frames, [1, 1, 1, 1], [1]);
    expect(deriveFrames(0, true, oneFrame, worked)).toEqual(deriveFrames(0, true, oneFrame));
    expect(errors(deriveFrames(0, true, oneFrame, worked))).toEqual([["0", null], ["1", null]]);
  });

  it("leaves every other transaction as it was: a failed one has all its calls undone, a successful one only what is under a failed call", () => {
    const calls = [root(), entry([0], { value: "1" }), entry([1], { value: "2", error: "Reverted" }), entry([1, 0], { value: "3" })].map(asRead);
    expect(errors(deriveFrames(0, false, calls))).toEqual([["0", PARENT_FAILED], ["1", "Reverted"], ["1.0", PARENT_FAILED]]);
    expect(errors(deriveFrames(0, true, calls))).toEqual([["0", null], ["1", "Reverted"], ["1.0", PARENT_FAILED]]);
  });

  describe("the match of a child of the root to its frame: each case has an atomic batch that a later failure undid, and drops out if only its own filter is removed", () => {
    const X = "0x" + "11".repeat(20), Y = "0x" + "12".repeat(20), C = "0x" + "13".repeat(20), PRECOMPILE = "0x" + "0".repeat(39) + "1", ATOMIC = 4;
    /** A frame as the rule reads it: [mode, flags, target (null is the sender), value]. */
    type F = [number, number, string | null, number];
    const rule = (frames: F[], statuses: number[], entries: ReturnType<typeof entry>[]) =>
      voidedFrames(entries, false, { sender: SENDER, frames: frames.map(([mode, flags, target, value]) => ({ mode, flags, target, value: String(value) })), statuses });
    const to = (path: number[], target: string, over: Partial<ReturnType<typeof entry>> = {}) => entry(path, { to: target, ...over });
    const revert = (path: number[]) => to(path, REVERTER, { error: "Reverted" });
    const LAST_FAILS: F = [2, 0, REVERTER, 0];

    it("status: a frame that was skipped is not the one a later frame's child belongs to", () => {
      const frames: F[] = [[1, 3, null, 0], [2, ATOMIC, REVERTER, 0], [2, 0, X, 0], [2, 0, X, 0]];
      expect(rule(frames, [1, 0, 2, 1], [to([0], SENDER, { callType: "staticcall", from: ENTRY_POINT }), revert([1]), to([2], X)])).toEqual([false, true, false]);
    });

    it("value: a call with a value is not the frame of a value-0 call to a precompile, which leaves no entry", () => {
      const frames: F[] = [[2, 0, PRECOMPILE, 0], [2, ATOMIC, PRECOMPILE, 1], LAST_FAILS];
      expect(rule(frames, [1, 1, 0], [to([0], PRECOMPILE, { value: "1" }), revert([1])])).toEqual([true, true]);
    });

    it("target: a call to one account is not the frame of a value-0 call to a precompile, which leaves no entry", () => {
      const frames: F[] = [[2, 0, PRECOMPILE, 0], [2, ATOMIC, X, 0], LAST_FAILS];
      expect(rule(frames, [1, 1, 0], [to([0], X), revert([1])])).toEqual([true, true]);
    });

    it("cursor: of two identical frames the second child takes the second, the one that was undone", () => {
      const frames: F[] = [[2, 0, X, 1], [2, ATOMIC, X, 1], LAST_FAILS];
      expect(rule(frames, [1, 1, 0], [to([0], X, { value: "1" }), to([1], X, { value: "1" }), revert([2])])).toEqual([false, true, true]);
    });

    it("child with an error: it takes no frame, so the next child takes the frame after the one that reverted", () => {
      const frames: F[] = [[2, 0, X, 1], [2, ATOMIC, X, 1], LAST_FAILS];
      expect(rule(frames, [0, 1, 0], [to([0], X, { value: "1", error: "Reverted" }), to([1], X, { value: "1" }), revert([2])])).toEqual([true, true, true]);
    });

    it("depth: only a child of the root takes a frame, not a call inside a frame", () => {
      const frames: F[] = [[2, 0, null, 0], [2, ATOMIC, X, 1], LAST_FAILS];
      expect(rule(frames, [1, 1, 0], [to([0], SENDER), to([0, 0], X, { value: "1" }), to([1], X, { value: "1" }), revert([2])])).toEqual([false, false, true, true]);
    });

    it("proof: a proof frame leaves no entry, so it is not the frame of a default frame's call to the same contract", () => {
      const frames: F[] = [[3, 0, C, 0], [0, ATOMIC, C, 0], [0, 0, REVERTER, 0], [1, 3, null, 0]];
      expect(rule(frames, [1, 1, 0, 1], [to([0], C, { from: ENTRY_POINT }), revert([1]), to([2], SENDER, { callType: "staticcall", from: ENTRY_POINT })])).toEqual([true, true, false]);
    });

    it("no target: a frame with no target is a call to the sender, so its child takes it and the calls under it are undone with the batch", () => {
      const frames: F[] = [[1, 3, null, 0], [2, ATOMIC, null, 0], LAST_FAILS];
      expect(rule(frames, [1, 1, 0], [to([0], SENDER, { callType: "staticcall", from: ENTRY_POINT }), to([1], SENDER), to([1, 0], X, { value: "1" }), revert([2])])).toEqual([false, true, true, true]);
    });
  });
});
