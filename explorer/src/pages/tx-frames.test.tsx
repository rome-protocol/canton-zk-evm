// @vitest-environment jsdom
import { cleanup, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ApiTx } from "../api.ts";
import { WB, WB_STATUSES, entry, facts, wbEntries, wbFrames } from "../../test/frame-results.ts";
import { fakeApi, labelsOf, renderApp, reply, route, tx, txDetail } from "../test-utils.tsx";

vi.mock("../verify/verifier.ts", async (orig) => ({ ...(await orig<typeof import("../verify/verifier.ts")>()), fetchVerifier: vi.fn(async () => ({ verify: () => "", bytes: 1 })) }));

type H = Parameters<typeof route>[0];
async function open(h: H, t: ApiTx) {
  fakeApi(route({ tx: () => reply(t), txDetail: () => reply(txDetail()), labels: labelsOf([]), ...h }));
  renderApp(`/tx/${t.hash}?tab=internal`);
  await screen.findByRole("heading", { name: "Transaction" });
  return screen.findAllByRole("row");
}
afterEach(cleanup);

describe("the Internal calls tab of a frame transaction", () => {
  it("T8: shows each frame by its own result when the transaction's status is failed", async () => {
    const rows = await open({ txTrace: () => reply({ frames: wbEntries(), truncated: false, frameTx: WB() }) }, tx({ success: false }));
    expect(rows[2]).toHaveTextContent("true");
    expect(rows[2]).toHaveTextContent("0.000000000000000007");
    expect(rows[3]).toHaveTextContent("Reverted");
    expect(rows[4]).toHaveTextContent("true");
    expect(screen.getByRole("button", { name: "Only those moving tROME (1)" })).toBeInTheDocument();
    cleanup();
    // The same answer with frame 2 flagged as the start of an atomic batch that the failure undid: call 1 was undone with it.
    const batch = await open({ txTrace: () => reply({ frames: [...wbEntries(), entry([3, 2], { value: "4" })], truncated: false, frameTx: facts(wbFrames(), WB_STATUSES, [2]) }) }, tx({ success: false }));
    expect(batch[2]).toHaveTextContent("parent call failed");
    expect(batch[2]).not.toHaveTextContent("true");
    expect(batch[5]).toHaveTextContent("true");
    expect(screen.getByRole("button", { name: "Only those moving tROME (1)" })).toBeInTheDocument();
  });
});
