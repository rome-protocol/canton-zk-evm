// @vitest-environment jsdom
import { render, screen, within } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it } from "vitest";
import type { Label } from "../api.ts";
import { labelKeys } from "../labels.ts";
import { addr, addressDetail, fakeApi, hash, labelsOf, page, renderApp, reply, route, tx, txItem } from "../test-utils.tsx";
import { AccountTag, ACCOUNT_TYPE_WORD } from "./AccountType.tsx";
import { AddressCell } from "./AddressCell.tsx";

const label = (over: Partial<Label> = {}): Label => ({ address: addr(0xa1), name: null, symbol: null, kind: "account", standard: null, decimals: null, verified: false, warning: null, logo: null, ...over });
const cell = (l?: Label) => render(<MemoryRouter><AddressCell address={addr(0xa1)} label={l} /></MemoryRouter>);

describe("the account label beside an address: Quantum-safe, Contract or Standard", () => {
  it("has one word for each of the three, and the same rule everywhere", () => {
    expect(ACCOUNT_TYPE_WORD).toEqual({ "quantum-safe": "Quantum-safe", contract: "Contract", standard: "Standard" });
  });

  it("follows an address in a cell, whether it has a name or not", () => {
    const { unmount } = cell(label({ accountType: "standard" }));
    expect(screen.getByText("Standard")).toHaveAttribute("data-account-type", "standard");
    expect(screen.getByRole("link")).toHaveAttribute("href", `/address/${addr(0xa1)}`);
    unmount();
    cell(label({ accountType: "quantum-safe", kind: "contract", name: "Smart account" }));
    expect(screen.getByText("Quantum-safe")).toHaveClass("atag-quantum-safe");
    expect(screen.getByRole("link", { name: "Smart account" })).toBeInTheDocument();
  });

  it("shows no label where the status is not known yet (null), where an older answer has none, and for an address with no label at all", () => {
    for (const l of [label({ accountType: null }), label(), undefined]) {
      const { unmount } = cell(l);
      expect(document.querySelector("[data-account-type]")).toBeNull();
      unmount();
    }
    const { container } = render(<AccountTag type={null} />);
    expect(container).toBeEmptyDOMElement();
  });

  it("is read with the names, one request for the whole page and none for each row", async () => {
    const A = addr(0xa1), B = addr(0xa2);
    const known = labelsOf([label({ address: A, accountType: "quantum-safe", kind: "contract" }), label({ address: B, accountType: "standard" })]);
    const calls = fakeApi(route({
      txs: () => reply(page([txItem(3, { from: B, to: A }), txItem(2, { from: B, to: A })])),
      labels: (p) => known(p),
    }));
    renderApp("/txs");
    const table = await screen.findByRole("table");
    await screen.findAllByText("Quantum-safe");
    expect(within(table).getAllByText("Quantum-safe")).toHaveLength(2);
    expect(within(table).getAllByText("Standard")).toHaveLength(2);
    expect(calls.filter((c) => c.includes("/api/labels"))).toHaveLength(1);
  });

  it("labels the sender, the recipient and a created contract of a transaction", async () => {
    const A = addr(0xa1), B = addr(0xa2), C = addr(0xa3);
    const known = labelsOf([label({ address: A, accountType: "quantum-safe", kind: "contract" }), label({ address: B, accountType: "standard" }), label({ address: C, accountType: "contract", kind: "contract" })]);
    fakeApi(route({ tx: () => reply(tx({ from: B, to: A, created: C })), labels: (p) => known(p) }));
    renderApp(`/tx/${hash(0xf6)}`);
    await screen.findByRole("heading", { name: "Transaction" });
    const value = (name: string) => screen.getByText(name, { selector: "dt" }).nextElementSibling as HTMLElement;
    expect(await within(value("From")).findByText("Standard")).toBeInTheDocument();
    expect(await within(value("To")).findByText("Quantum-safe")).toBeInTheDocument();
    expect(await within(value("Created contract")).findByText("Contract")).toBeInTheDocument();
  });

  it("labels an address of the Addresses list from one read of the labels, and none where it is not known yet", async () => {
    const A = addr(0xa1), B = addr(0xa2);
    const known = labelsOf([label({ address: A, accountType: "standard" }), label({ address: B, accountType: null })]);
    const calls = fakeApi(route({
      addresses: () => reply({ ...page([{ address: A, kind: "account", balance: "1", balanceBlock: 1, txCount: 2 }, { address: B, kind: "account", balance: "1", balanceBlock: 1, txCount: 1 }]), derived: true }),
      labels: (p) => known(p),
    }));
    renderApp("/contracts?view=addresses");
    const table = await screen.findByRole("table");
    await within(table).findByText("Standard");
    const rows = within(table).getAllByRole("row").slice(1);
    expect(rows[0]).toHaveTextContent("Standard");
    expect(rows[1]!.querySelector("[data-account-type]")).toBeNull();
    expect(calls.filter((c) => c.includes("/api/labels"))).toHaveLength(1);
  });

  it("asks for the labels of an address once, in lowercase, and not at all for what is not an address", () => {
    expect(labelKeys([addr(0xa1).toUpperCase().replace("0X", "0x"), addr(0xa1), null, "nope"])).toEqual([addr(0xa1)]);
    expect(addressDetail().address).toMatch(/^0x/);
  });
});
