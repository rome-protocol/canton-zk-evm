import { describe, expect, it } from "vitest";
import { finalSpread, pendingPoll, summarize, usualProof } from "./stats.ts";
import { blockItem, inFlight, status } from "./test-utils.tsx";

describe("the home page's numbers from the status and the in-flight route", () => {
  it("takes the height and the block being proven from the status, the blocks' transactions from the in-flight route, and the pending count from the stats' journal, not reth's pool count", () => {
    const s = summarize(status(), inFlight({ poolWaiting: { waiting: 1, at: "2026-10-04T01:37:25.000Z" } }), 16);
    expect(s).toEqual({ height: 3, proving: 4, notFinal: { inBlocks: 3, waiting: 16 } });
  });

  it("has no height with no final block", () => {
    const s = summarize(status({ final: null, proving: null }), inFlight({ attempts: [], poolWaiting: null }), null);
    expect(s).toEqual({ height: null, proving: null, notFinal: { inBlocks: 0, waiting: null } });
  });

  it("does not know what is not final when the in-flight route has not answered, and does not know the pending count when the stats have none", () => {
    expect(summarize(status(), null, 4).notFinal).toBeNull();
    expect(summarize(status(), inFlight(), null).notFinal).toEqual({ inBlocks: 3, waiting: null });
  });
});

describe("the proof time a block usually takes", () => {
  it("is the 10th to the 90th percentile of the served proof times, so one slow proof does not stretch it", () => {
    const blocks = [7.0, 7.1, 7.2, 7.3, 7.4, 7.5, 7.6, 7.7, 7.7, 88].map((s, i) => blockItem(i + 1, { proofSeconds: s }));
    expect(usualProof(blocks)).toEqual({ lowMs: 7000, highMs: 7700 });
  });

  it("is not claimed from fewer than three blocks with a proof time", () => {
    expect(usualProof([blockItem(1, { proofSeconds: 7 }), blockItem(2, { proofSeconds: 7.4 }), blockItem(3, { proofSeconds: null })])).toBeNull();
  });
});

describe("the time to final of the newest blocks", () => {
  it("is the middle and the 95th percentile of the blocks the producer's log has a time for, and never negative", () => {
    const blocks = [blockItem(5, { finalSeconds: 9 }), blockItem(4, { finalSeconds: 8.2 }), blockItem(3, { finalSeconds: 8.5 }), blockItem(2, { finalSeconds: null })];
    expect(finalSpread(blocks)).toEqual({ medianMs: 8500, p95Ms: 9000, blocks: 3 });
    expect(finalSpread([blockItem(5, { finalSeconds: -0.5 })])!.medianMs).toBe(0);
  });

  it("is nothing when no block has a time", () => {
    expect(finalSpread([blockItem(4, { finalSeconds: null })])).toBeNull();
    expect(finalSpread([])).toBeNull();
  });
});

describe("how the pending count is read", () => {
  it("is read every few seconds like the rows when the live stream is not up, and kept to 30 s as a backstop when it is (the stream refreshes it with the rows)", () => {
    expect(pendingPoll(false)).toBe(5000);
    expect(pendingPoll(true)).toBe(30_000);
  });
});
