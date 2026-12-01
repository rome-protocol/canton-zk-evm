// @vitest-environment jsdom
import { act, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { fakeApi, inFlight, renderApp, reply, route } from "../test-utils.tsx";

/** The in-flight answer's pending count: the journal's, counted with its rows. */
const pending = (count: number) => ({ count, at: "2026-10-04T01:37:25.000Z" });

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

  it("says Reading, and not that the pending count is not known, while the in-flight route has not answered, and gives no pending count of its own", async () => {
    fakeApi(route({}));
    const answered = fetch as unknown as ReturnType<typeof vi.fn>;
    const inner = answered.getMockImplementation()! as (input: string) => Promise<Response>;
    answered.mockImplementation((input: string) => (input.startsWith("/api/in-flight") ? new Promise(() => {}) : inner(input)));
    renderApp("/");
    await screen.findByText("Latest final blocks");
    await settle();
    expect(card()).toHaveTextContent("Reading…");
    expect(card()).not.toHaveTextContent("not known");
    expect(card()).not.toHaveTextContent("pending");
    expect(document.body).not.toHaveTextContent("The pending count is not known");
  });

  it("reads the pending count from the in-flight answer, and not from the stats, which may fail or lag", async () => {
    fakeApi(route({ inFlight: () => reply(inFlight({ poolWaiting: { waiting: 5, at: "2026-10-04T01:37:25.000Z" }, pending: pending(2) })), stats: () => reply({ error: "down" }, 500) }));
    renderApp("/");
    await screen.findByText(/2 pending in the pool/);
    expect(card()).toHaveTextContent("5");
    expect(card()).toHaveTextContent("2 pending");
    expect(card()).not.toHaveTextContent("5 pending");
  });

  it("says every block is final only when the route answered with no attempts", async () => {
    fakeApi(route({ inFlight: () => reply(inFlight({ attempts: [], poolWaiting: { waiting: 0, at: "2026-10-04T01:37:25.000Z" }, pending: pending(0) })) }));
    renderApp("/");
    expect(await screen.findByText(FINAL_LINE)).toBeInTheDocument();
    await act(async () => { await new Promise((r) => setTimeout(r, 30)); });
    expect(card()).toHaveTextContent("0 pending");
    expect(within(card() as HTMLElement).getByRole("tooltip")).toHaveTextContent("0 in blocks being made or proven");
  });

  it("gives the card and the panel the same pending count, the journal's, not reth's pool count", async () => {
    fakeApi(route({ inFlight: () => reply(inFlight({ poolWaiting: { waiting: 1, at: "2026-10-04T01:37:25.000Z" }, pending: pending(16) })) }));
    renderApp("/");
    await screen.findByText(/16 pending in the pool/);
    expect(card()).toHaveTextContent("19");
    expect(card()).toHaveTextContent("16 pending");
    expect(within(card() as HTMLElement).getByRole("tooltip")).toHaveTextContent("3 in blocks being made or proven, and the rest pending, in no block yet.");
    expect(screen.queryByText(/1 pending in the pool/)).toBeNull();
  });
});
