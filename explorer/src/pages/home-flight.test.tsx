// @vitest-environment jsdom
import { act, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { fakeApi, inFlight, renderApp, reply, route } from "../test-utils.tsx";
import { summary } from "./stats-fixtures.ts";

/** The stats routes with `n` accepted transactions pending in the journal. */
const pendingStats = (n: number) => (path: string) => (path.includes("/summary") ? reply(summary({ acceptedNotFinal: { ...summary().acceptedNotFinal, waiting: n } })) : reply({ error: "no" }, 404));

const NOT_READ = "The explorer cannot read what is in flight right now.";
const FINAL_LINE = "Nothing is in flight: every block made so far is final.";
const card = () => within(screen.getByRole("region", { name: "Numbers" })).getByText("Not final yet").closest(".stat")!;
const settle = () => act(async () => { await new Promise((r) => setTimeout(r, 30)); });

describe("the home page when it cannot tell what is in flight", () => {
  it("does not say every block is final when the in-flight route fails, and leaves the card at a dash", async () => {
    fakeApi(route({ inFlight: () => reply({ error: "down" }, 503) }));
    renderApp("/");
    expect(await screen.findByText(NOT_READ)).toBeInTheDocument();
    expect(screen.queryByText(FINAL_LINE)).toBeNull();
    expect(card()).toHaveTextContent("—");
    expect(card()).toHaveTextContent("cannot be read right now");
    expect(card()).not.toHaveTextContent("0 ·");
    // The status on the same page still says a block is being proven.
    expect(screen.getAllByText(/4 being proven/).length).toBeGreaterThan(0);
  });

  it("says Reading while the in-flight route has not answered, and nothing about final", async () => {
    fakeApi(route({}));
    const answered = fetch as unknown as ReturnType<typeof vi.fn>;
    const inner = answered.getMockImplementation()! as (input: string) => Promise<Response>;
    answered.mockImplementation((input: string) => (input.startsWith("/api/in-flight") ? new Promise(() => {}) : inner(input)));
    renderApp("/");
    await screen.findByText("Latest final blocks");
    await settle();
    expect(within(screen.getByRole("region", { name: "In flight" })).getByText("Reading…")).toBeInTheDocument();
    expect(screen.queryByText(FINAL_LINE)).toBeNull();
    expect(card()).toHaveTextContent("—");
    expect(card()).toHaveTextContent("Reading…");
  });

  it("says the pending count is not known when the stats cannot give it, and shows no pending count; reth's pool count is not used in its place", async () => {
    fakeApi(route({ inFlight: () => reply(inFlight({ poolWaiting: { waiting: 5, at: "2026-10-04T01:37:25.000Z" } })) }));
    renderApp("/");
    await screen.findByText("The pending count is not known right now.");
    expect(card()).toHaveTextContent("3");
    expect(card()).toHaveTextContent("pending count not known");
    expect(card()).not.toHaveTextContent("0 pending");
    expect(card()).not.toHaveTextContent("5 pending");
  });

  it("says every block is final only when the route answered with no attempts", async () => {
    fakeApi(route({ inFlight: () => reply(inFlight({ attempts: [], poolWaiting: { waiting: 0, at: "2026-10-04T01:37:25.000Z" } })), stats: pendingStats(0) }));
    renderApp("/");
    expect(await screen.findByText(FINAL_LINE)).toBeInTheDocument();
    await act(async () => { await new Promise((r) => setTimeout(r, 30)); });
    expect(card()).toHaveTextContent("0 pending");
    expect(within(card() as HTMLElement).getByRole("tooltip")).toHaveTextContent("0 in blocks being made or proven");
  });

  it("gives the card and the panel the same pending count, the journal's, not reth's pool count", async () => {
    fakeApi(route({ inFlight: () => reply(inFlight({ poolWaiting: { waiting: 1, at: "2026-10-04T01:37:25.000Z" } })), stats: pendingStats(16) }));
    renderApp("/");
    await screen.findByText(/16 pending in the pool/);
    expect(card()).toHaveTextContent("19");
    expect(card()).toHaveTextContent("16 pending");
    expect(within(card() as HTMLElement).getByRole("tooltip")).toHaveTextContent("3 in blocks being made or proven, and the rest pending in the pool for the next block.");
    expect(screen.queryByText(/1 pending in the pool/)).toBeNull();
  });
});
