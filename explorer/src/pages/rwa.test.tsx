// @vitest-environment jsdom
import { cleanup, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { RwaBacking, RwaView } from "../api.ts";
import { addr, contractDetail, fakeApi, hash, KYC_LINK, renderApp, reply, route, rwaBacking, rwaView, tokenDetail } from "../test-utils.tsx";

afterEach(() => { cleanup(); vi.useRealTimers(); });
const A = addr(0xcb);

const missing = () => reply({ error: "No ERC-3643 asset is listed at that address." }, 404);
async function open(v: RwaView | null = rwaView(), b: RwaBacking | null = rwaBacking(), path = `/rwa/${A}`) {
  const calls = fakeApi(route({
    rwa: (_a, sub) => (sub === "backing" ? (b === null ? missing() : reply(b)) : v === null ? missing() : reply(v)),
    tokens: () => reply(tokenDetail(0xcb, { erc3643: true, rwaView: true })),
    contracts: () => reply(contractDetail(0xcb)),
  }));
  renderApp(path);
  return calls;
}
const section = (name: string) => screen.findByRole("region", { name });
/** The backing card once its own read has come back. */
const backing = async () => { await screen.findByText(/Backed:|Not backed|Not all of it/); return section("Backing"); };

describe("the ERC-3643 page", () => {
  it("names the token and marks it ERC-3643, with a link back to the token's own page", async () => {
    await open();
    expect(await screen.findByRole("heading", { level: 1 })).toHaveTextContent("Acme Bond");
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("ACME");
    expect(screen.getAllByText("ERC-3643").length).toBeGreaterThan(0);
    expect(screen.getByRole("link", { name: "Token page" })).toHaveAttribute("href", `/token/${A}`);
  });

  it("shows the token's own state as of the block it was read at", async () => {
    await open();
    const s = await section("Token");
    expect(s).toHaveTextContent("Acme Bond");
    expect(s).toHaveTextContent("700"); // supply, 6 decimals
    expect(s).toHaveTextContent("4.1.3");
    expect(s).toHaveTextContent("Not paused");
    expect(s).toHaveTextContent("block 100");
    expect(within(s).getByRole("link", { name: "0x2020…2020" })).toHaveAttribute("href", `/address/${addr(0x20)}`);
  });

  it("says a token is paused", async () => {
    await open(rwaView({ paused: true }));
    expect(await section("Token")).toHaveTextContent("Paused");
  });

  it("names the KYC provider from the setting with its link, the claim topics and the trusted issuers", async () => {
    await open();
    const s = await section("KYC provider and claims");
    expect(within(s).getByRole("link", { name: "Acme KYC" })).toHaveAttribute("href", KYC_LINK);
    expect(s).toHaveTextContent("Claim topics");
    expect(within(within(s).getByRole("table", { name: "Trusted claim issuers" })).getByRole("link", { name: "0x2828…2828" })).toHaveAttribute("href", `/address/${addr(0x28)}`);
  });

  it("says plainly when no provider is named, and shows a provider that has no link as a name", async () => {
    await open(rwaView({ kycProvider: null }));
    expect(await section("KYC provider and claims")).toHaveTextContent("No KYC provider is named for this asset.");
    cleanup();
    await open(rwaView({ kycProvider: { name: "Rome test KYC", url: null } }));
    const s = await section("KYC provider and claims");
    expect(s).toHaveTextContent("Rome test KYC");
    expect(within(s).queryByRole("link", { name: "Rome test KYC" })).toBeNull();
  });

  it("shows the identity registry: its address, how many wallets are registered, its agents and its newest changes", async () => {
    await open();
    const s = await section("Identity registry");
    expect(s).toHaveTextContent("3 wallets registered");
    expect(within(s).getByRole("table", { name: "Registry changes" })).toHaveTextContent("registered");
    expect(within(s).getByRole("link", { name: "0x9090…9090" })).toHaveAttribute("href", `/tx/${hash(0x90)}`);
  });

  it("lists the agents and names the issuer gate", async () => {
    await open();
    const s = await section("Agents");
    expect(s).toHaveTextContent("issuer gate");
    expect(within(s).getAllByRole("row").length).toBe(3);
  });

  it("lists the frozen wallets and the amounts frozen, and the forced transfers and recoveries with their transactions", async () => {
    await open();
    const f = await section("Freezes");
    expect(f).toHaveTextContent("Frozen");
    expect(f).toHaveTextContent("25 ACME");
    const t = await section("Forced transfers");
    expect(t).toHaveTextContent("500");
    expect(within(t).getByRole("link", { name: "0x9595…9595" })).toHaveAttribute("href", `/tx/${hash(0x95)}`);
    const r = await section("Recoveries");
    expect(within(r).getByRole("link", { name: "0x9696…9696" })).toHaveAttribute("href", `/tx/${hash(0x96)}`);
  });

  it("says an empty list is empty", async () => {
    await open(rwaView({ frozen: [], forcedTransfers: [], recoveries: [], agents: [] }));
    expect(await section("Freezes")).toHaveTextContent("No wallet is frozen.");
    expect(await section("Forced transfers")).toHaveTextContent("No forced transfer has been sent to the token.");
    expect(await section("Recoveries")).toHaveTextContent("No wallet has been recovered.");
    expect(await section("Agents")).toHaveTextContent("The token has no agent.");
  });

  it("says nothing was found for a token the setting does not list", async () => {
    await open(null, null);
    expect(await screen.findByText("No ERC-3643 asset is listed at that address.")).toBeInTheDocument();
  });
});

describe("the backing card", () => {
  it("says the token is backed when every sum holds, and shows each amount in the token's units", async () => {
    await open();
    const s = await backing();
    expect(s).toHaveTextContent("Backed");
    expect(within(s).getByRole("table", { name: "Backing by chain" })).toHaveTextContent("700");
    expect(within(s).getByRole("table", { name: "Backing by chain" })).toHaveTextContent("250");
    expect(s).toHaveTextContent("1,000"); // the Canton lock, 10 decimals
    expect(s).toHaveTextContent("50"); // on the way
    for (const c of rwaBacking().checks) expect(s).toHaveTextContent(c.text);
  });

  it("nets what is in transit on Canton and says so", async () => {
    await open(rwaView(), rwaBacking({ canton: { ...rwaBacking().canton!, custody: "10000000000600", openReceipts: "300", openPayouts: "200", fundedClaims: "100" } }));
    const s = await backing();
    expect(s).toHaveTextContent("receipts");
    expect(s).toHaveTextContent("payouts");
    expect(s).toHaveTextContent("funded claims");
  });

  it("is red, and says which sum does not hold, when one does not", async () => {
    await open(rwaView(), rwaBacking({ status: "red", checks: [{ id: "ostia", ok: false, text: "The token on Ostia equals what the issuer gate says is backed there." }, ...rwaBacking().checks] }));
    const s = await backing();
    expect(s).toHaveTextContent("Not backed");
    expect(s).toHaveTextContent("A sum does not hold");
    expect(within(s).getByText("The token on Ostia equals what the issuer gate says is backed there.").closest("li")).toHaveAttribute("data-ok", "false");
  });

  it("is not red when a chain could not be read: it says that chain cannot be read right now", async () => {
    const b = rwaBacking({ status: "unknown" });
    b.chains[1] = { ...b.chains[1]!, supply: null, net: null, cap: null, error: "cannot be read right now" };
    await open(rwaView(), b);
    const s = await backing();
    expect(s).toHaveTextContent("Not all of it could be read");
    expect(s).toHaveTextContent("Sepolia");
    expect(s).toHaveTextContent("cannot be read right now");
    expect(s).not.toHaveTextContent("Not backed");
  });

  it("names the cap of each chain, and says when none is bound", async () => {
    const b = rwaBacking();
    b.chains[0] = { ...b.chains[0]!, cap: { module: null, feed: null, channels: null, answer: null } };
    await open(rwaView(), b);
    const s = await backing();
    expect(s).toHaveTextContent("No cap is bound");
  });

  it("says what is on the way over CCIP", async () => {
    await open(rwaView(), rwaBacking({ ccip: { inFlight: "100000000" } }));
    expect(await backing()).toHaveTextContent("Over CCIP: 100 ACME");
  });

  it("says that what is on the way over CCIP was not read when a pool could not be", async () => {
    await open(rwaView(), rwaBacking({ ccip: { inFlight: null }, status: "unknown" }));
    expect(await backing()).toHaveTextContent("Over CCIP: not read");
  });

  it("says nothing of CCIP where no chain has a pool", async () => {
    await open();
    expect(await backing()).not.toHaveTextContent("CCIP");
  });

  it("lists a chain that has pools and no gate with the others, and does not say there is no other chain", async () => {
    const b = rwaBacking({ ccip: { inFlight: "0" }, flights: [] });
    b.chains.push({ name: "X Layer testnet", ostia: false, decimals: 6, supply: "100000000", net: "100000000", cap: null, error: null });
    await open(rwaView(), b);
    const s = await backing();
    expect(within(s).getByRole("table", { name: "Backing by chain" })).toHaveTextContent("X Layer testnet");
    expect(s).not.toHaveTextContent("No other chain");
  });

  it("says there is no Canton read yet when the indexer has none", async () => {
    await open(rwaView(), rwaBacking({ canton: null, status: "unknown" }));
    expect(await backing()).toHaveTextContent("The Canton lock has not been read yet.");
  });
});

describe("the tables of the page, on a phone", () => {
  it("each sits in a .scroll of its card, as the explorer's other wide tables do, so the table scrolls and the page stays in the width", async () => {
    await open(rwaView(), rwaBacking({ chains: [...rwaBacking().chains, { name: "Sepolia (2)", ostia: false, decimals: null, supply: null, net: null, cap: null, error: "the chain did not answer" }] }));
    await backing();
    await screen.findByRole("region", { name: "Recoveries" });
    const tables = screen.getAllByRole("table");
    expect(tables.length).toBeGreaterThanOrEqual(7);
    expect(tables.map((t) => t.getAttribute("aria-label"))).toContain("Backing by chain");
    for (const t of tables) {
      const wrap = t.parentElement!;
      expect(wrap, t.getAttribute("aria-label") ?? "").toHaveClass("scroll");
      expect(wrap.parentElement!, t.getAttribute("aria-label") ?? "").toHaveClass("card");
    }
  });
});

describe("the token page", () => {
  it("marks an ERC-3643 token as ERC-3643, not ERC-20, and links its ERC-3643 page when the setting lists it", async () => {
    fakeApi(route({ tokenPages: (_a, sub) => (sub === "" ? reply(tokenDetail(0xcb, { erc3643: true, rwaView: true })) : reply({ items: [], next: null, derived: true })), contracts: () => reply(contractDetail(0xcb)), rwa: () => reply(rwaView()) }));
    renderApp(`/token/${A}`);
    await screen.findByRole("heading", { level: 1 });
    expect(await screen.findByRole("link", { name: "ERC-3643 view" })).toHaveAttribute("href", `/rwa/${A}`);
    const title = screen.getByRole("heading", { level: 1 }).parentElement!;
    expect(within(title).getByText("ERC-3643")).toBeInTheDocument();
    expect(within(title).queryByText("ERC-20")).toBeNull();
  });

  it("marks a token that is not an ERC-3643 as it was, and asks for no ERC-3643 page", async () => {
    const calls = fakeApi(route({ tokenPages: (_a, sub) => (sub === "" ? reply(tokenDetail(0xcb)) : reply({ items: [], next: null, derived: true })), contracts: () => reply(contractDetail(0xcb)) }));
    renderApp(`/token/${A}`);
    await screen.findByRole("heading", { level: 1 });
    expect(screen.queryByRole("link", { name: "ERC-3643 view" })).toBeNull();
    expect(screen.getAllByText("ERC-20").length).toBeGreaterThan(0);
    expect(calls.some((c) => c.startsWith("/api/rwa"))).toBe(false);
  });

  it("marks an ERC-3643 token the setting does not list, with no link and no request for a page that does not exist (that request is a 404 each time)", async () => {
    const calls = fakeApi(route({ tokenPages: (_a, sub) => (sub === "" ? reply(tokenDetail(0xcb, { erc3643: true, rwaView: false })) : reply({ items: [], next: null, derived: true })), contracts: () => reply(contractDetail(0xcb)), rwa: missing }));
    renderApp(`/token/${A}`);
    await screen.findByRole("heading", { level: 1 });
    expect(screen.getAllByText("ERC-3643").length).toBeGreaterThan(0);
    expect(screen.queryByRole("link", { name: "ERC-3643 view" })).toBeNull();
    await new Promise((r) => setTimeout(r, 50)); // the view's query, were it enabled, would have gone by now
    expect(calls.some((c) => c.startsWith("/api/rwa"))).toBe(false);
  });

  it("still shows the ERC-3643 mark on a token whose answer has no rwaView at all (an older server)", async () => {
    const calls = fakeApi(route({ tokenPages: (_a, sub) => (sub === "" ? reply((({ rwaView: _r, ...d }) => d)(tokenDetail(0xcb, { erc3643: true }))) : reply({ items: [], next: null, derived: true })), contracts: () => reply(contractDetail(0xcb)), rwa: missing }));
    renderApp(`/token/${A}`);
    await screen.findByRole("heading", { level: 1 });
    expect(screen.getAllByText("ERC-3643").length).toBeGreaterThan(0);
    expect(calls.some((c) => c.startsWith("/api/rwa"))).toBe(false);
  });
});
