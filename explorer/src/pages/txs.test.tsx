// @vitest-environment jsdom
import { screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { StatsSummary } from "../api.ts";
import { summary } from "./stats-fixtures.ts";
import type { Label } from "../api.ts";
import { addr, fakeApi, hash, inFlight, labelsOf, page, renderApp, reply, route, tx, txItem, update, waitingTx } from "../test-utils.tsx";

/** The route `base` plus a labels route that answers only the addresses asked, as the server does (so a page that forgot to ask gets no name). */
const withLabels = (base: (path: string) => { status: number; body: unknown }, items: unknown[]) => {
  const known = labelsOf(items as Label[]);
  return Object.assign((path: string) => (path.includes("/api/labels") ? known(path) : base(path)), { routed: true as const });
};
const labelsAsked = (calls: string[]) => calls.filter((c) => c.includes("/api/labels")).map((c) => decodeURIComponent(c)).join(" ");

const NOW = Date.parse("2026-10-04T01:38:00Z");
async function open(h: Parameters<typeof route>[0] = {}) {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(NOW);
  const calls = fakeApi(route(h));
  renderApp("/txs");
  await screen.findByRole("heading", { name: "Transactions" });
  await screen.findByRole("table");
  return calls;
}
const rows = () => within(screen.getByRole("table")).getAllByRole("row").slice(1);
/** The journal's pending count as the in-flight answer carries it, counted at NOW unless said: the count the title, the card and the notes read, from the same answer and the same journal as the rows. */
const pending = (count: number, at = "2026-10-04T01:38:00Z") => ({ count, at });
const flight = (at = "2026-10-04T01:37:58Z") => inFlight({ attempts: [], poolWaiting: { waiting: 1, at }, transactions: [{ hash: hash(0xd1), stage: "waiting", at }, { hash: hash(0xd2), stage: "proving", at }] });
const byHash = (h: string) => (x: string) => (x === hash(0xd1) ? reply(waitingTx({ hash: hash(0xd1) })) : x === hash(0xd2) ? reply(tx({ hash: hash(0xd2), status: "proving", state: "proving", block: { number: 4, hash: null, updateId: null }, success: null })) : reply(tx({ hash: h })));

describe("the transactions page", () => {
  it("lists the transactions in a block that is being proven above the final ones, and no pending one", async () => {
    await open({ inFlight: () => reply(flight()), tx: byHash("") });
    await waitFor(() => expect(rows()[0]).toHaveTextContent("4"));
    const r = rows();
    expect(r).toHaveLength(3);
    expect(r[0]).toHaveTextContent("Being proven");
    expect(r[1]).toHaveTextContent("Final");
    expect(within(r[1]!).getAllByRole("link")[0]).toHaveAttribute("href", `/tx/${hash(0xa3)}`);
    expect(within(r[1]!).getByRole("link", { name: "3" })).toHaveAttribute("href", "/block/3");
    expect(screen.getByRole("table")).not.toHaveTextContent("Pending");
    expect(screen.queryByRole("link", { name: new RegExp(hash(0xd1).slice(0, 10)) })).toBeNull();
  });

  it("names the Canton update of each final transaction, linked to its page, and says 'not final yet' for the rest", async () => {
    await open({ inFlight: () => reply(flight()), tx: byHash("") });
    expect(within(screen.getByRole("table")).getAllByRole("columnheader").map((c) => c.textContent)).toContain("Canton update");
    expect(rows()[0]).toHaveTextContent("not final yet");
    expect(rows()[0]).toHaveTextContent(/Canton update\s*not final yet/);
    // rows 1 and 2 are the transactions of blocks 3 and 2: each links to the update of its own block
    expect(within(rows()[1]!).getByRole("link", { name: /^1220/ })).toHaveAttribute("href", `/canton/${update(3)}`);
    expect(within(rows()[2]!).getByRole("link", { name: /^1220/ })).toHaveAttribute("href", `/canton/${update(2)}`);
    // a phone has no column heads, so the cell names its own id
    expect(rows()[1]).toHaveTextContent(/Canton update\s*1220/);
  });

  it("marks a failed transaction and shows the fee with every digit", async () => {
    await open({ txs: () => reply(page([txItem(3, { success: false, gasUsed: 21000, gasPrice: "1670000000" })])) });
    expect(within(rows()[0]!).getByRole("img", { name: "Failed (reverted)" })).toBeInTheDocument();
    expect(rows()[0]).toHaveTextContent("0.00003507");
  });

  it("asks the server for the failed ones and for contract calls, and offers a CSV of the filter", async () => {
    const calls = await open({ txs: () => reply(page([txItem(3)])) });
    await userEvent.click(screen.getByRole("button", { name: "Failed" }));
    await waitFor(() => expect(calls.some((c) => c.includes("filter=failed"))).toBe(true));
    expect(screen.getByRole("link", { name: "CSV" })).toHaveAttribute("href", "/api/txs?format=csv&filter=failed");
    await userEvent.click(screen.getByRole("button", { name: "Contract calls" }));
    expect(screen.getByRole("link", { name: "CSV" })).toHaveAttribute("href", "/api/txs?format=csv&filter=calls");
  });

  it("Not final yet shows only the transactions that are not final: the pending one, with its pool block and its nonce, and the one being proven", async () => {
    await open({ inFlight: () => reply(flight()), tx: byHash("") });
    await userEvent.click(screen.getByRole("button", { name: "Not final yet" }));
    await waitFor(() => expect(rows()).toHaveLength(2));
    expect(screen.queryByText("Final")).toBeNull();
    expect(rows()[0]).toHaveTextContent("Pending");
    expect(rows()[0]).toHaveTextContent("pool");
    expect(rows()[0]).not.toHaveTextContent("Waiting");
  });

  it("has a Nonce column in Not final yet only, after Method, with the nonce of each transaction", async () => {
    await open({ inFlight: () => reply(flight()), tx: (x) => (x === hash(0xd1) ? reply(waitingTx({ hash: hash(0xd1), nonce: 15 })) : byHash("")(x)) });
    const heads = () => within(screen.getByRole("table")).getAllByRole("columnheader").map((c) => c.textContent);
    expect(heads()).not.toContain("Nonce");
    await userEvent.click(screen.getByRole("button", { name: "Not final yet" }));
    await waitFor(() => expect(rows()).toHaveLength(2));
    expect(heads()).toEqual(["Transaction hash", "Method", "Nonce", "Block", "Age", "From", "To", "Value", "Fee (tROME)", "Canton update", "Stage"]);
    await waitFor(() => expect(rows()[0]!.querySelectorAll("td")[2]).toHaveTextContent("15"));
    await userEvent.click(screen.getByRole("button", { name: "All" }));
    await waitFor(() => expect(heads()).not.toContain("Nonce"));
  });

  it("says a dash for the nonce of a pending transaction it has not read", async () => {
    await open({ inFlight: () => reply(flight()) });
    await userEvent.click(screen.getByRole("button", { name: "Not final yet" }));
    await waitFor(() => expect(rows()).toHaveLength(2));
    expect(rows()[0]!.querySelectorAll("td")[2]).toHaveTextContent("—");
  });

  it("shows nothing for a transaction it has not read, never a made-up value", async () => {
    await open({ inFlight: () => reply(flight()) });
    expect(rows()[0]!.querySelectorAll("td")[7]).toHaveTextContent("—");
  });

  it("pages by the server's cursor", async () => {
    const calls = await open({ txs: () => reply(page([txItem(3)], "3:0")) });
    await userEvent.click(await screen.findByRole("button", { name: "Older page" }));
    await waitFor(() => expect(calls.some((c) => c.includes("before=3%3A0"))).toBe(true));
  });
});

describe("the count of what is not final yet", () => {
  const at = "2026-10-04T01:37:58Z";
  /** A burst: the in-flight route lists only the newest ten, the rest are counted by the attempts and the journal's pending count (reth's own pool count is lower: it leaves out a transaction that waits for an earlier nonce). */
  const burst = () => inFlight({
    attempts: [{ ...inFlight().attempts[0]!, txCount: 40 }], poolWaiting: { waiting: 1, at }, pending: pending(1000),
    transactions: Array.from({ length: 10 }, (_, i) => ({ hash: hash(0xe0 + i), stage: "waiting" as const, at })),
  });
  const total = "1,040";

  it("says the total in the title, from the journal's pending count and not the pool's, never the ten rows as the count", async () => {
    await open({ inFlight: () => reply(burst()) });
    const title = screen.getByRole("heading", { name: "Transactions" }).parentElement!;
    await waitFor(() => expect(title).toHaveTextContent("40 being proven · 1,000 pending"));
    expect(title).not.toHaveTextContent(/(^|\D)10 (being proven|pending)/);
    expect(title).not.toHaveTextContent("1 pending");
  });

  it("in All, says how many in blocks being proven are not listed; the pending ones are in Not final yet", async () => {
    await open({ inFlight: () => reply(burst()) });
    expect(await screen.findByText("40 more being proven are not listed.")).toBeInTheDocument();
    expect(screen.queryByText(/1,030/)).toBeNull();
  });

  it("in Not final yet, counts the total, labels the list as the newest ten, and says the rest are older and not listed", async () => {
    await open({ inFlight: () => reply(burst()) });
    await userEvent.click(screen.getByRole("button", { name: "Not final yet" }));
    const list = await screen.findByRole("region", { name: "Transactions not final yet" });
    await waitFor(() => expect(list).toHaveTextContent(`The newest 10 of ${total} not final yet`));
    expect(list).toHaveTextContent("1,030 more, older than these, are not listed");
    expect(list).not.toHaveTextContent("newer than");
  });

  it("does not say nothing is pending when the list is empty but the journal counts some", async () => {
    await open({ inFlight: () => reply(inFlight({ attempts: [], poolWaiting: { waiting: 0, at }, pending: pending(7), transactions: [] })) });
    await userEvent.click(screen.getByRole("button", { name: "Not final yet" }));
    const list = await screen.findByRole("region", { name: "Transactions not final yet" });
    await waitFor(() => expect(list).toHaveTextContent("7 not final yet, none listed"));
    expect(list).not.toHaveTextContent("Nothing is pending or being proven.");
  });

  it("says nothing is pending only when the total is zero", async () => {
    await open({ inFlight: () => reply(inFlight({ attempts: [], poolWaiting: { waiting: 0, at }, pending: pending(0), transactions: [] })) });
    await userEvent.click(screen.getByRole("button", { name: "Not final yet" }));
    expect(await screen.findByText("Nothing is pending or being proven.")).toBeInTheDocument();
  });

  it("says it is reading, and not that nothing is pending or that the count is not known, while the in-flight answer has not come", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(NOW);
    fakeApi(route({}));
    const answered = fetch as unknown as ReturnType<typeof vi.fn>;
    const inner = answered.getMockImplementation()! as (input: string) => Promise<Response>;
    answered.mockImplementation((input: string) => (input.startsWith("/api/in-flight") ? new Promise(() => {}) : inner(input)));
    renderApp("/txs");
    await screen.findByRole("heading", { name: "Transactions" });
    await userEvent.click(screen.getByRole("button", { name: "Not final yet" }));
    expect(await screen.findByText("Reading what is not final yet…")).toBeInTheDocument();
    expect(document.body).not.toHaveTextContent("Nothing is pending or being proven.");
    expect(document.body).not.toHaveTextContent("not known");
  });

  it("heads the fee column with the chain's coin and offers no CSV for the not-final view", async () => {
    await open({ inFlight: () => reply(flight()), tx: byHash("") });
    expect(screen.getByRole("columnheader", { name: "Fee (tROME)" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Not final yet" }));
    await screen.findByRole("region", { name: "Transactions not final yet" });
    expect(screen.queryByRole("link", { name: "CSV" })).toBeNull();
  });
});

describe("the all-time total", () => {
  const at = "2026-10-04T01:37:58Z";
  const counted = (total: number | null) => ({ ...page([txItem(3), txItem(2)], "2:0"), total, totalAsOfBlock: total === null ? null : 21, totalAsOf: total === null ? null : at });
  const title = () => screen.getByRole("heading", { name: "Transactions" }).parentElement!;
  const some = () => inFlight({ attempts: [{ ...inFlight().attempts[0]!, number: 22, txCount: 3 }], poolWaiting: { waiting: 1, at }, pending: pending(1), transactions: [] });

  it("says the total, how many are final, being proven and pending; the rows of All are the final ones and those being proven, so their total leaves out the pending", async () => {
    await open({ txs: () => reply(counted(1017)), inFlight: () => reply(some()) });
    await waitFor(() => expect(title()).toHaveTextContent("1,021 in all · 1,017 final · 3 being proven · 1 pending"));
    expect(screen.getByText("Showing 2 of 1,020")).toBeInTheDocument();
  });

  it("says not counted yet when the server cannot count, and never writes 0 or a guess", async () => {
    await open({ txs: () => reply(counted(null)), inFlight: () => reply(some()) });
    await waitFor(() => expect(title()).toHaveTextContent("total not counted yet · 3 being proven · 1 pending"));
    expect(title()).not.toHaveTextContent(/(^|\D)0 in all/);
    expect(title()).not.toHaveTextContent("in all");
    expect(screen.getByText(/Showing the newest 2 on this page · total not counted yet/)).toBeInTheDocument();
  });

  it("on page 2 and later, tells the page against the final total, or says the total is not counted", async () => {
    await open({ txs: () => reply(counted(1017)), inFlight: () => reply(some()) });
    await userEvent.click(await screen.findByRole("button", { name: "Next page" }));
    expect(await screen.findByText("Showing 2 on page 2 · 1,017 final in all")).toBeInTheDocument();
  });

  it("on page 2, says the total is not counted yet when the server cannot count", async () => {
    await open({ txs: () => reply(counted(null)), inFlight: () => reply(some()) });
    await userEvent.click(await screen.findByRole("button", { name: "Older page" }));
    expect(await screen.findByText("Showing 2 on page 2 · total not counted yet")).toBeInTheDocument();
  });

  it("on page 1 with a row in a block being proven, counts it in the rows shown and adds the in-block total to the figure", async () => {
    const held = inFlight({ attempts: [{ ...inFlight().attempts[0]!, number: 22, txCount: 1 }], transactions: flight().transactions });
    await open({ txs: () => reply(counted(1017)), inFlight: () => reply(held), tx: byHash("") });
    expect(await screen.findByText("Showing the newest 3 of 1,018")).toBeInTheDocument();
  });

  it("does not count twice the transactions of a block the final total already holds", async () => {
    const seen = inFlight({ attempts: [{ ...inFlight().attempts[0]!, number: 21, txCount: 3 }, { ...inFlight().attempts[0]!, number: 22, txCount: 2 }], poolWaiting: { waiting: 1, at }, pending: pending(1), transactions: [] });
    await open({ txs: () => reply(counted(1017)), inFlight: () => reply(seen) });
    await waitFor(() => expect(title()).toHaveTextContent("1,020 in all · 1,017 final · 2 being proven · 1 pending"));
    expect(screen.getByText("Showing 2 of about 1,019")).toBeInTheDocument();
    // The Not final yet card counts the same attempts as the title: one total, not two.
    const card = within(screen.getByRole("region", { name: "Numbers" })).getByText("Not final yet").closest(".stat")!;
    await waitFor(() => expect(within(card as HTMLElement).getByRole("tooltip")).toHaveTextContent("2 being proven, and the rest pending"));
    expect(card).toHaveTextContent("1 pending");
    expect(card).not.toHaveTextContent("5 being proven");
  });

  it("says 0 pending, from the in-flight answer, when the journal has none, while Last and the page count rest on the exact final total", async () => {
    await open({ txs: () => reply(counted(1017)), inFlight: () => reply(inFlight({ attempts: [], poolWaiting: null, pending: pending(0), transactions: [] })) });
    await waitFor(() => expect(title()).toHaveTextContent("1,017 in all · 1,017 final · 0 being proven · 0 pending"));
    expect(await screen.findByRole("button", { name: "Last" })).toBeEnabled();
    expect(screen.getByRole("navigation", { name: "Pages of transactions" })).toHaveTextContent("Page 1 of 41");
  });

  it("makes no claim about a total on the failed list, which the server does not total", async () => {
    await open({ txs: () => reply(counted(1017)), inFlight: () => reply(some()) });
    await userEvent.click(screen.getByRole("button", { name: "Failed" }));
    await waitFor(() => expect(screen.getByText(/Showing the newest 2 on this page/)).toBeInTheDocument());
    expect(screen.queryByText(/of 1,021/)).toBeNull();
  });
});

describe("the four cards, from the stats routes", () => {
  const tile = (label: string) => Array.from(screen.getByRole("region", { name: "Numbers" }).querySelectorAll(".stat")).find((e) => e.querySelector(".stat-k")!.textContent!.startsWith(label))! as HTMLElement;
  const stats = (hour: Partial<StatsSummary> = {}, day: Partial<StatsSummary> = {}) => (path: string) => {
    const w = new URL(path, "http://x").searchParams.get("window");
    return w === "1h" ? reply(summary(hour)) : w === "24h" ? reply(summary(day)) : reply({ error: "no" }, 404);
  };
  const dayOf = (over: Partial<StatsSummary> = {}): Partial<StatsSummary> => ({
    txs: { count: 1017, failed: 1, reverted: 1, successRate: 1016 / 1017, accepted: 1017, acceptedFinal: 1017, lost: 0, droppedByChain: 0, delayedByRedo: 0, allTime: { total: 1021, asOfBlock: 21, asOf: "2026-10-04T12:49:00.000Z" } },
    blocks: { count: 21, empty: 0, busy: 0, firstTry: null, bySize: [] }, ...over,
  });

  it("shows, as screen 04 does, the day's transactions with the all-time total, the last hour's time to final, what is not final with how many are stuck, and the lost ones", async () => {
    await open({ stats: stats({}, dayOf()), inFlight: () => reply(inFlight({ attempts: [{ ...inFlight().attempts[0]!, number: 22, txCount: 3 }], poolWaiting: { waiting: 9, at: "2026-10-04T01:37:58Z" }, pending: pending(1), transactions: [] })) });
    await waitFor(() => expect(tile("Transactions · 24\u00a0h")).toHaveTextContent("1,017"));
    expect(tile("Transactions · 24\u00a0h")).toHaveTextContent("1,021 since launch, test and load runs included · 21 blocks");
    expect(within(tile("Transactions · 24\u00a0h")).getByRole("tooltip")).toHaveTextContent("1,021 final in all, as of block 21");
    expect(tile("Time to final · last hour")).toHaveTextContent(/p95/);
    await waitFor(() => expect(tile("Not final yet")).toHaveTextContent("1 pending · 0 stuck"));
    expect(within(tile("Not final yet")).getByRole("tooltip")).toHaveTextContent("3 being proven, and the rest pending, in no block yet. Stuck means waiting over 120 s.");
    expect(tile("Lost · all time")).toHaveTextContent("0");
    expect(tile("Lost · all time")).toHaveClass("stat-ok");
    expect(tile("Lost · all time")).toHaveTextContent("none lost");
    expect(within(tile("Lost · all time")).getByRole("tooltip")).toHaveTextContent("Accepted by Ostia and never made final. Stats would list any such transaction with its reason.");
  });

  it("leaves the Lost card red and leads to the stats page when some were lost", async () => {
    await open({ stats: stats({}, dayOf({ lost: { window: 2, total: 2, listed: [], since: null } })) });
    await waitFor(() => expect(tile("Lost · all time")).toHaveTextContent("2"));
    expect(tile("Lost · all time")).not.toHaveClass("stat-ok");
    expect(within(tile("Lost · all time")).getByRole("link", { name: "each with its reason" })).toHaveAttribute("href", "/stats");
  });

  it("says since when the Lost card counts when the server sets a start, in place of all time", async () => {
    await open({ stats: stats({}, dayOf({ lost: { window: 0, total: 1, listed: [], since: "2026-11-17T00:00:00.000Z" } })) });
    await waitFor(() => expect(tile("Lost · since 2026-11-17")).toHaveTextContent("1"));
    expect(screen.queryByText(/all time/, { selector: ".faint" })).toBeNull();
  });

  it("says a dash and why for each card the stats cannot give, never a made-up number", async () => {
    await open({ stats: () => reply({ error: "down" }, 500) });
    await waitFor(() => expect(tile("Transactions · 24\u00a0h")).toHaveTextContent("the stats cannot be read right now"));
    expect(tile("Lost").querySelector(".stat-v")!.textContent).toBe("—");
    expect(tile("Time to final · last hour").querySelector(".stat-v")!.textContent).toBe("—");
  });
});

describe("the rows, with names, token chips and the screen's cuts", () => {
  const usd = { address: addr(0xcb), name: "Test USD", symbol: "tUSD", kind: "token", standard: "ERC-20", decimals: 6, verified: true };
  const moved = { count: 1, more: false, first: { token: addr(0xcb), amount: "100000000", tokenId: null, standard: "ERC-20", decimals: 6 } };
  const labelled = (items: unknown[]) => {
    const base = route({ txs: () => reply(page(items as never[])) });
    fakeApi(withLabels(base, [usd]));
    renderApp("/txs");
  };

  it("shows the receiver by name, the token moved as a chip, and cuts the hash 8 and 6", async () => {
    labelled([txItem(3, { value: "0", tokenMoves: moved, methodId: "0xa9059cbb" })]);
    const row = (await screen.findAllByRole("row"))[1]!;
    expect(await within(row).findByRole("link", { name: "Test USD (tUSD)" })).toHaveAttribute("href", `/token/${addr(0xcb)}`);
    expect(within(row).getByText("100 tUSD")).toHaveClass("tname");
    expect(within(row).getByText("transfer")).toBeInTheDocument();
    expect(within(row).getByRole("link", { name: "0xa3a3a3a3…a3a3a3" })).toHaveAttribute("href", `/tx/${txItem(3).hash}`);
    expect(within(row).getByRole("link", { name: "0x5b5b5b…5b5b" })).toHaveAttribute("href", `/address/${addr(0x5b)}`);
  });

  describe("a transfer that is being proven", () => {
    const at = "2026-10-04T01:37:58Z";
    const proving = (value: string) => tx({ hash: hash(0xd2), status: "proving", state: "proving", block: { number: 4, hash: null, updateId: null }, success: null, to: addr(0xcb), value, transfer: { symbol: "tUSD", decimals: 6, to: addr(0x72), value: "100000000" } });
    const run = async (value: string) => {
      const base = route({ inFlight: () => reply(inFlight({ attempts: [], poolWaiting: null, transactions: [{ hash: hash(0xd2), stage: "proving", at }] })), tx: () => reply(proving(value)) });
      fakeApi(withLabels(base, [usd]));
      renderApp("/txs");
      const row = (await screen.findAllByRole("row"))[1]!;
      expect(await within(row).findByText("100 tUSD")).toHaveClass("tname");
      return row;
    };
    it("is the token chip, never 0 of the coin", async () => { expect(await run("0")).not.toHaveTextContent("tROME"); });
    it("has the coin beside the chip when some is sent", async () => { expect(await run("1000000000000000000")).toHaveTextContent("1 tROME"); });
    it("is reverted, with a cross and no chip, when the receipt says it reverted", async () => {
      const base = route({ inFlight: () => reply(inFlight({ attempts: [], poolWaiting: null, transactions: [{ hash: hash(0xd2), stage: "proving", at }] })), tx: () => reply({ ...proving("0"), success: false, logs: [] }) });
      fakeApi(withLabels(base, [usd]));
      renderApp("/txs");
      const row = (await screen.findAllByRole("row"))[1]!;
      await waitFor(() => expect(row).toHaveTextContent("reverted"));
      expect(row.querySelector(".tchip")).toBeNull();
      expect(within(row).getByRole("img", { name: "Failed (reverted)" })).toBeInTheDocument();
    });
    it("takes the chip from the Transfer log of the receipt over the decoded input", async () => {
      const logs = [{ address: addr(0xcb), topics: ["0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef", "0x" + "0".repeat(24) + "71".repeat(20), "0x" + "0".repeat(24) + "72".repeat(20)], data: "0x" + (7_000_000n).toString(16).padStart(64, "0") }];
      const base = route({ inFlight: () => reply(inFlight({ attempts: [], poolWaiting: null, transactions: [{ hash: hash(0xd2), stage: "proving", at }] })), tx: () => reply({ ...proving("0"), success: true, logs }) });
      fakeApi(withLabels(base, [usd]));
      renderApp("/txs");
      const row = (await screen.findAllByRole("row"))[1]!;
      expect(await within(row).findByText("7 tUSD")).toHaveClass("tname");
      expect(row).not.toHaveTextContent("100 tUSD");
    });
    it("names the token of the receipt's Transfer when it is another token than the one the transaction was sent to", async () => {
      const other = { ...usd, address: addr(0xa5), name: "Other USD", symbol: "tOTH" };
      const logs = [{ address: addr(0xa5), topics: ["0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef", "0x" + "0".repeat(24) + "71".repeat(20), "0x" + "0".repeat(24) + "72".repeat(20)], data: "0x" + (2_000_000n).toString(16).padStart(64, "0") }];
      const base = route({ inFlight: () => reply(inFlight({ attempts: [], poolWaiting: null, transactions: [{ hash: hash(0xd2), stage: "proving", at }] })), tx: () => reply({ ...proving("0"), success: true, logs, transfer: null }) });
      const calls = fakeApi(withLabels(base, [usd, other]));
      renderApp("/txs");
      const row = (await screen.findAllByRole("row"))[1]!;
      expect(await within(row).findByText("2 tOTH")).toHaveClass("tname");
      expect(labelsAsked(calls)).toContain(addr(0xa5));
    });

    it("asks for the same token in Not final yet, which lists them from their receipts alone", async () => {
      const other = { ...usd, address: addr(0xa5), name: "Other USD", symbol: "tOTH" };
      const logs = [{ address: addr(0xa5), topics: ["0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef", "0x" + "0".repeat(24) + "71".repeat(20), "0x" + "0".repeat(24) + "72".repeat(20)], data: "0x" + (2_000_000n).toString(16).padStart(64, "0") }];
      const base = route({ inFlight: () => reply(inFlight({ attempts: [], poolWaiting: null, transactions: [{ hash: hash(0xd2), stage: "proving", at }] })), tx: () => reply({ ...proving("0"), success: true, logs, transfer: null }) });
      const calls = fakeApi(withLabels(base, [usd, other]));
      renderApp("/txs");
      await userEvent.click(await screen.findByRole("button", { name: "Not final yet" }));
      const row = (await screen.findAllByRole("row"))[1]!;
      expect(await within(row).findByText("2 tOTH")).toHaveClass("tname");
      expect(labelsAsked(calls)).toContain(addr(0xa5));
    });
  });

  it("calls a frame transaction (type 6, no recipient) a frame transaction, never a creation", async () => {
    labelled([txItem(3, { type: 6, to: null, created: null, value: "0" }), txItem(2)]);
    const rows = (await screen.findAllByRole("row")).slice(1);
    expect(rows[0]).toHaveTextContent("Frame transaction");
    expect(rows[0]).not.toHaveTextContent("Create contract");
    expect(rows[0]).not.toHaveTextContent("Create:");
    const to = within(rows[0]!).getAllByRole("cell", { hidden: true })[6]!;
    expect(to).toHaveTextContent("in its frames");
    expect(to).not.toHaveTextContent("creates a contract");
  });

  it("still says a row of another type with no recipient and no created address creates a contract", async () => {
    labelled([txItem(3, { type: 2, to: null, created: null, value: "0" })]);
    const rows = (await screen.findAllByRole("row")).slice(1);
    expect(within(rows[0]!).getAllByRole("cell", { hidden: true })[6]).toHaveTextContent("creates a contract");
  });

  it("says Create: and what the transaction made, and shows a plain send as the coin", async () => {
    labelled([txItem(3, { to: null, created: addr(0xd1), value: "0" }), txItem(2)]);
    const rows = (await screen.findAllByRole("row")).slice(1);
    expect(rows[0]).toHaveTextContent("Create contract");
    expect(rows[0]).toHaveTextContent("Create:");
    expect(within(rows[0]!).getByRole("link", { name: "0xd1d1d1…d1d1" })).toHaveAttribute("href", `/address/${addr(0xd1)}`);
    expect(rows[1]).toHaveTextContent("0.25 tROME");
  });

  it("asks for the names of a page of rows in one call, not one per row", async () => {
    const calls = (() => { const c: string[] = []; return c; })();
    const base = route({ txs: () => reply(page([txItem(3), txItem(2), txItem(1)])) });
    fakeApi(Object.assign((path: string) => { calls.push(path); return path.includes("/api/labels") ? reply({ items: [] }) : base(path); }, { routed: true }));
    renderApp("/txs");
    await screen.findAllByRole("row");
    await waitFor(() => expect(calls.some((c) => c.includes("/api/labels"))).toBe(true));
    expect(calls.filter((c) => c.includes("/api/labels")).length).toBeLessThanOrEqual(2);
  });
});

describe("the subtitle and the list header add up", () => {
  // The pending count is counted with the in-flight rows, which the tests count at NOW (01:38:00); the final total is as of the time each test gives.
  const counted = (asOf: string) => ({ ...page([txItem(3), txItem(2)], "2:0"), total: 1017, totalAsOfBlock: 21, totalAsOf: asOf });
  const title = () => screen.getByRole("heading", { name: "Transactions" }).parentElement!;
  const proving = (txCount = 3, number = 22, count = 1) => inFlight({ attempts: [{ ...inFlight().attempts[0]!, number, txCount }], pending: pending(count), transactions: [] });

  it("calls the in-all figure about when the pending count was read before the final total, since a pending transaction may be final by then", async () => {
    await open({ txs: () => reply(counted("2026-10-04T01:38:30Z")), inFlight: () => reply(proving()) });
    await waitFor(() => expect(title()).toHaveTextContent("about 1,021 in all · 1,017 final · 3 being proven · 1 pending"));
  });

  it("says the figure exactly when nothing is pending, whenever the count was read: with none pending nothing can be counted twice", async () => {
    await open({ txs: () => reply(counted("2026-10-04T01:38:30Z")), inFlight: () => reply(proving(3, 22, 0)) });
    await waitFor(() => expect(title()).toHaveTextContent("1,020 in all · 1,017 final · 3 being proven · 0 pending"));
    expect(title()).not.toHaveTextContent("about");
    expect(await screen.findByText("Showing 2 of 1,020")).toBeInTheDocument();
  });

  it("says about when an attempt's block is already in the final total, even with none pending", async () => {
    await open({ txs: () => reply(counted("2026-10-04T01:37:58Z")), inFlight: () => reply(proving(3, 21, 0)) });
    await waitFor(() => expect(title()).toHaveTextContent("about 1,017 in all · 1,017 final · 0 being proven · 0 pending"));
  });

  it("says the figure exactly when the pending count was read at or after the final total", async () => {
    await open({ txs: () => reply(counted("2026-10-04T01:37:58Z")), inFlight: () => reply(proving()) });
    await waitFor(() => expect(title()).toHaveTextContent("1,021 in all · 1,017 final"));
    expect(title()).not.toHaveTextContent("about");
  });

  it("does not call the rows the newest of the total when rows in blocks being proven are cut off", async () => {
    const at = "2026-10-04T01:37:58Z";
    const burst = inFlight({
      attempts: [{ ...inFlight().attempts[0]!, number: 22, txCount: 40 }],
      pending: pending(1000),
      transactions: Array.from({ length: 10 }, (_, i) => ({ hash: hash(0xe0 + i), stage: "proving" as const, at })),
    });
    await open({ txs: () => reply(counted(at)), inFlight: () => reply(burst) });
    expect(await screen.findByText("Showing 12 of 1,057")).toBeInTheDocument();
    expect(screen.queryByText(/newest 12/)).toBeNull();
  });
});

describe("the Transactions card is a panel, as on screen 04", () => {
  it("is a panel, so the list header has its strip and the table lines run to the card's edges", async () => {
    await open({});
    expect(screen.getByRole("region", { name: "Transactions" })).toHaveClass("card", "panel");
  });
  it("keeps the panel when the list is switched to Not final yet", async () => {
    await open({});
    await userEvent.click(screen.getByRole("button", { name: "Not final yet" }));
    expect(await screen.findByRole("region", { name: "Transactions not final yet" })).toHaveClass("card", "panel");
  });
});

describe("the pages of All: Page x of y and Last", () => {
  const at = "2026-10-04T01:37:58Z";
  const withTotal = (items: ReturnType<typeof txItem>[], next: string | null, total: number | null = 53) => ({ ...page(items, next), total, totalAsOfBlock: total === null ? null : 99, totalAsOf: total === null ? null : at });
  // 53 transactions, one per block, block 53 the newest.
  const all = Array.from({ length: 53 }, (_, i) => txItem(i + 1));
  const newestFirst = (a: number, b: number) => all.slice(a, b).reverse();
  const blocks = () => rows().map((r) => r.querySelectorAll("td")[2]!.textContent);
  const nav = () => screen.getByRole("navigation", { name: "Pages of transactions" });
  const feed = (p: string) => {
    if (p.includes("order=asc") && !p.includes("after=")) return reply(withTotal(all.slice(0, 3), "1:0"));
    if (p.includes("order=asc") && p.includes("after=1%3A0")) return reply(withTotal(all.slice(3, 28), "28:0"));
    return reply(withTotal(newestFirst(28, 53), "29:0"));
  };

  it("says Page 1 of 3 from the exact total, with First and Last", async () => {
    await open({ txs: feed });
    expect(await within(await screen.findByRole("navigation", { name: "Pages of transactions" })).findByText("Page 1 of 3")).toBeInTheDocument();
    expect(within(nav()).getByRole("button", { name: "Last" })).toBeEnabled();
    expect(within(nav()).getByRole("button", { name: "First" })).toBeDisabled();
  });

  it("reads the first page of All once: the subtitle total, the rows and Page x of y come from one read", async () => {
    const calls = await open({ txs: feed });
    await within(await screen.findByRole("navigation", { name: "Pages of transactions" })).findByText("Page 1 of 3");
    expect(calls.filter((c) => c === "/api/txs?limit=25")).toHaveLength(1);
  });

  it("opens the last page from the other end with only what it holds (total mod page size), so it never overlaps the page before", async () => {
    const calls = await open({ txs: feed });
    await userEvent.click(await within(await screen.findByRole("navigation", { name: "Pages of transactions" })).findByRole("button", { name: "Last" }));
    await screen.findByText("Page 3 of 3");
    expect(calls).toContain("/api/txs?order=asc&limit=3");
    // The oldest three, drawn newest first like the rest of the list.
    expect(blocks()).toEqual(["3", "2", "1"]);
    await userEvent.click(within(nav()).getByRole("button", { name: "Previous page" }));
    await screen.findByText("Page 2 of 3");
    expect(calls).toContain("/api/txs?order=asc&limit=25&after=1%3A0");
    expect(blocks()[0]).toBe("28");
    expect(blocks()[24]).toBe("4");
    expect(blocks()).not.toContain("3");
    await userEvent.click(within(nav()).getByRole("button", { name: "First" }));
    await screen.findByText("Page 1 of 3");
    expect(blocks()[0]).toBe("53");
  });

  it("reads the last page in full when the total is a whole number of pages", async () => {
    const calls = await open({ txs: (p) => reply(withTotal([txItem(3)], "3:0", 75)) });
    await userEvent.click(await within(await screen.findByRole("navigation", { name: "Pages of transactions" })).findByRole("button", { name: "Last" }));
    await waitFor(() => expect(calls).toContain("/api/txs?order=asc&limit=25"));
  });

  it("keeps the older/newer pager on the filtered lists, which have no total", async () => {
    await open({ txs: () => reply(withTotal([txItem(3)], "3:0")) });
    await userEvent.click(screen.getByRole("button", { name: "Failed" }));
    const n = await screen.findByRole("navigation", { name: "Pages of transactions" });
    expect(n).toHaveTextContent("Page 1");
    expect(n).not.toHaveTextContent("of");
    expect(within(n).queryByRole("button", { name: "Last" })).toBeNull();
    expect(within(n).getByRole("button", { name: "Older page" })).toBeEnabled();
  });

  it("keeps the older/newer pager on All while the server cannot count", async () => {
    await open({ txs: () => reply(withTotal([txItem(3)], "3:0", null)) });
    const n = await screen.findByRole("navigation", { name: "Pages of transactions" });
    expect(within(n).queryByRole("button", { name: "Last" })).toBeNull();
    expect(within(n).getByRole("button", { name: "Older page" })).toBeEnabled();
  });
});

describe("the fee column", () => {
  it("writes the fee in whole coins to ten decimals, cut and never rounded, and a fee below the tenth place as '<'", async () => {
    await open({ txs: () => reply(page([txItem(3, { gasUsed: 21000, gasPrice: "1670000000" }), txItem(2, { gasUsed: 1, gasPrice: "99999999" }), txItem(1, { gasUsed: 21000, gasPrice: "1999999999999" })])) });
    expect(rows()[0]).toHaveTextContent("0.00003507");
    expect(rows()[1]).toHaveTextContent("<0.0000000001");
    expect(rows()[2]).toHaveTextContent("0.0419999999");
  });
});
