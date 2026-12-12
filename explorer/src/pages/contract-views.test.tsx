// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "@testing-library/user-event";
import { MemoryRouter, useLocation } from "react-router-dom";
import { describe, expect, it } from "vitest";
import { App } from "../App.tsx";
import { addr, contractItem, fakeApi, labelsOf, page, reply, route, status } from "../test-utils.tsx";
import type { PrecompileRow } from "../api.ts";
import { PRECOMPILE_DOCS, precompilesFor } from "../../server/precompiles.ts";
import { mlDsaAt } from "../../server/quantum.ts";
import { T, V1 } from "../../test/ml-dsa.ts";

const precompileRows = (): PrecompileRow[] => precompilesFor(mlDsaAt(V1, T)).map((p) => ({ ...p, docsUrl: PRECOMPILE_DOCS }));

const Where = () => { const l = useLocation(); return <output data-testid="where">{l.pathname + l.search + l.hash}</output>; };
/** The whole app at a route, with the router's address on the page, so a test can read where a click went. */
function open(path: string) {
  fakeApi(route({
    status: () => reply(status({ quantumSafe: true })),
    precompiles: () => reply({ items: precompileRows() }),
    contracts: () => reply({ ...page([contractItem(0xb1)]), total: 1, counts: { all: 1, verified: 1, notVerified: 0 }, derived: true }),
    addresses: () => reply({ ...page([{ address: addr(0x11), kind: "account", balance: "1", balanceBlock: 2, txCount: 3 }]), derived: true }),
    labels: labelsOf([]),
  }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  window.scrollTo = () => {};
  render(<QueryClientProvider client={client}><MemoryRouter initialEntries={[path]}><App /><Where /></MemoryRouter></QueryClientProvider>);
}
const where = () => screen.getByTestId("where").textContent;
const pressed = (name: string) => screen.getByRole("button", { name }).getAttribute("aria-pressed");
const show = () => within(screen.getByRole("group", { name: "Show" }));

describe("the Contracts page's views", () => {
  it("opens on the contracts, with no view in its address, and offers the three views in order", async () => {
    open("/contracts");
    await screen.findByRole("table");
    expect(show().getAllByRole("button").map((b) => b.textContent)).toEqual(["Contracts", "Precompiles", "Addresses"]);
    expect(pressed("Contracts")).toBe("true");
    expect(where()).toBe("/contracts");
    expect(screen.getByRole("table")).toHaveTextContent("TestUSD");
  });

  it("shows the precompile list, every row, under ?view=precompiles", async () => {
    open("/contracts?view=precompiles");
    const t = await screen.findByRole("table", { name: "Precompiles" });
    expect(within(t).getAllByRole("row").slice(1)).toHaveLength(precompileRows().length);
    expect(within(t).getAllByRole("columnheader").map((h) => h.textContent)).toEqual(["Address", "Name", "What it does", "Gas", "Quantum-safe", "Status"]);
    expect(pressed("Precompiles")).toBe("true");
    expect(screen.queryByRole("group", { name: "Which contracts" })).toBeNull();
  });

  it("shows the addresses, with their labels and their sort, under ?view=addresses", async () => {
    open("/contracts?view=addresses");
    const t = await screen.findByRole("table");
    expect(within(t).getAllByRole("columnheader").map((h) => h.textContent)).toEqual(["Address", "Kind", "Balance", "As of", "Transactions"]);
    expect(pressed("Addresses")).toBe("true");
    expect(screen.getByRole("group", { name: "Sort addresses by" })).toBeInTheDocument();
  });

  it("takes each view to its own address, and back to the contracts with none", async () => {
    open("/contracts");
    await screen.findByRole("table");
    await userEvent.click(screen.getByRole("button", { name: "Precompiles" }));
    await screen.findByRole("table", { name: "Precompiles" });
    expect(where()).toBe("/contracts?view=precompiles");
    await userEvent.click(screen.getByRole("button", { name: "Addresses" }));
    await waitFor(() => expect(where()).toBe("/contracts?view=addresses"));
    expect(await screen.findByRole("group", { name: "Sort addresses by" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Contracts" }));
    await waitFor(() => expect(where()).toBe("/contracts"));
    expect(await screen.findByRole("group", { name: "Which contracts" })).toBeInTheDocument();
  });

  it("reads a view from its address, so a link opens it, and takes a view it does not know for the contracts", async () => {
    open("/contracts?view=nonsense");
    await screen.findByRole("table");
    expect(pressed("Contracts")).toBe("true");
  });

  it("sends the old /precompiles and /addresses addresses to their views, keeping a row's #address", async () => {
    open("/precompiles#0x0000000000000000000000000000000000000013");
    await screen.findByRole("table", { name: "Precompiles" });
    expect(where()).toBe("/contracts?view=precompiles#0x0000000000000000000000000000000000000013");
  });

  it("sends /addresses to the Addresses view", async () => {
    open("/addresses");
    await screen.findByRole("group", { name: "Sort addresses by" });
    expect(where()).toBe("/contracts?view=addresses");
  });
});
