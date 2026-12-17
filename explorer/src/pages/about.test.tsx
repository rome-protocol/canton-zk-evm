// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { fakeApi, health, renderApp, reply, route } from "../test-utils.tsx";

describe("the About page", () => {
  it("holds what the home page and the footer used to say: what the chain is, what is shown and not, and where the numbers come from", async () => {
    fakeApi(route({}));
    renderApp("/about");
    const page = within(await screen.findByRole("heading", { level: 1, name: "What this explorer shows" }).then((h) => h.closest("section")!));
    expect(page.getByText("Ostia is an EVM chain on Canton. Every block is proven with ZisK and then committed to Canton as one transaction, so a transaction is final when its block is final on Canton.")).toBeInTheDocument();
    expect(page.getByText("Every EVM block, transaction and address, and for each final block its record on Canton: update id, record time, synchronizer, offset and the proof.")).toBeInTheDocument();
    expect(page.getByText("Anything else on Canton. Daml legs settled with a block are seen only by their parties, the chain's operator, confirmer, gateway and builder, and each token's registry.")).toBeInTheDocument();
    expect(page.getByText(/reads Canton as the chain's reader party, which is shown the record of every block and nothing else on Canton\. Every number on this site is read from the chain/)).toBeInTheDocument();
  });

  /** What /api/health says when the soft-confirmation row carries these entries of the undo history. */
  const withHistory = (undoHistory?: unknown[]) => {
    const h = health(3);
    return reply({ ...h, checks: [...h.checks, { id: "soft_confirmation", role: "indexer", status: "ok", detail: null, value: undoHistory ? { undoneBlocksLastDay: 5, undoHistory } : { undoneBlocksLastDay: 0 } }] });
  };
  const live = { at: "2026-12-17T00:28:36.000Z", first: 213375, last: 213375, attempts: 5, transactions: 7, cause: "proof failed", notFinal: 0, lost: 0 };
  const card = async () => (await screen.findByRole("heading", { name: "Undone blocks, last day" })).closest("section")!;

  it("lists the undone blocks of the last day, one line each: the time, the blocks, the attempts, the transactions, the cause and what became of them", async () => {
    fakeApi(route({ health: () => withHistory([live, { ...live, at: "2026-12-17T03:10:00.000Z", first: 300, last: 302, attempts: 1, transactions: 1, cause: null, notFinal: 1, lost: 2 }]) }));
    renderApp("/about");
    const lines = within(await card()).getAllByRole("listitem");
    expect(lines).toHaveLength(2);
    // newest first
    expect(lines[0]).toHaveTextContent("2026-12-17 03:10 UTC · blocks 300–302 · 1 attempt · 1 transaction · cause not known · 1 not final, 2 lost");
    expect(lines[1]).toHaveTextContent("2026-12-17 00:28 UTC · block 213375 · 5 attempts · 7 transactions · proof failed · all final");
  });

  it("says so when no block with transactions was undone in the last day", async () => {
    fakeApi(route({ health: () => withHistory() }));
    renderApp("/about");
    expect(await within(await card()).findByText("No block with transactions was undone in the last day.")).toBeInTheDocument();
  });

  it("draws no history while /api/health cannot be read", async () => {
    fakeApi(route({}));
    renderApp("/about");
    await screen.findByRole("heading", { level: 1, name: "What this explorer shows" });
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.queryByRole("heading", { name: "Undone blocks, last day" })).toBeNull();
  });
});
