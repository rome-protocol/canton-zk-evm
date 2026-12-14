// @vitest-environment jsdom
import { cleanup, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { PrecompileRow } from "../api.ts";
import { REST_FIELDS } from "../../server/rest/fields.ts";
import { PRECOMPILE_DOCS, precompilesFor } from "../../server/precompiles.ts";
import { mlDsaAt, slhDsaAt } from "../../server/quantum.ts";
import { SLH, T, V1 } from "../../test/ml-dsa.ts";
import { addr, addressDetail, fakeApi, labelsOf, renderApp, reply, route, status, tx, type Reply } from "../test-utils.tsx";
import { quantumSignature } from "./signature.test.tsx";

/** The answer of /api/precompiles as Ostia TestNet's node gives it: the server's own list, with the docs link. */
export const precompileRows = (): PrecompileRow[] => precompilesFor(mlDsaAt(V1, T)).map((p) => ({ ...p, docsUrl: PRECOMPILE_DOCS }));
/** The same where the chain's genesis has `ostiaSlhDsa` too (made-up prices and time): the server's own rows for 0x15 to 0x17 beside the ML-DSA ones. */
const withSlh = (): PrecompileRow[] => precompilesFor([...mlDsaAt(V1, T), ...slhDsaAt(SLH, T)]).map((p) => ({ ...p, docsUrl: PRECOMPILE_DOCS }));
const ML65 = "0x0000000000000000000000000000000000000013";

async function open(path = "/contracts?view=precompiles", answer: () => Reply = () => reply({ items: precompileRows() })) {
  const calls = fakeApi(route({ status: () => reply(status({ quantumSafe: true })), precompiles: answer }));
  renderApp(path);
  return calls;
}
const table = async () => within(await screen.findByRole("region", { name: "Precompiles" })).getByRole("table", { name: "Precompiles" });
const rowOf = (t: HTMLElement, name: string) => within(t).getAllByRole("row").find((r) => within(r).queryByRole("rowheader", { name }))!;

describe("the Precompiles view of the Contracts page", () => {
  it("holds the fields the server's answer names", () => {
    expect(Object.keys(precompileRows()[0]!).sort()).toEqual([...REST_FIELDS.precompile].sort());
  });

  it("is a filter of the Contracts page, not a link of the header", async () => {
    await open("/stats");
    await screen.findByRole("navigation", { name: "Pages" });
    expect(screen.queryByRole("link", { name: "Precompiles" })).toBeNull();
    cleanup();
    await open();
    await table();
    expect(screen.getByRole("heading", { name: "Contracts" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Precompiles" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: "Contracts" })).toHaveAttribute("aria-pressed", "false");
  });

  it("sends the old /precompiles address to the filter, and keeps the row a link points at", async () => {
    await open("/precompiles");
    await table();
    expect(screen.getByRole("button", { name: "Precompiles" })).toHaveAttribute("aria-pressed", "true");
  });

  it("lists every precompile the node serves, one row each, in address order, with its address, what it does and its gas", async () => {
    await open();
    const t = await table();
    const rows = within(t).getAllByRole("row").slice(1);
    expect(rows).toHaveLength(21);
    expect(rows.map((r) => r.id)).toEqual(precompileRows().map((p) => p.address));
    const ecrecover = rowOf(t, "ecrecover");
    expect(ecrecover).toHaveTextContent("0x01");
    expect(ecrecover).toHaveTextContent("Recovers the address that signed");
    expect(ecrecover).toHaveTextContent("3,000");
    expect(screen.getByText("21 precompiles served by the node")).toBeInTheDocument();
  });

  it("answers quantum-safe yes for the hashes and ML-DSA, no for ecrecover, BN254, BLS12-381, KZG and P-256, and not applicable for identity and modexp", async () => {
    await open();
    const t = await table();
    const answer = (name: string) => within(rowOf(t, name)).getByText(/^(Yes|No|Not applicable)$/).closest("[data-quantum-safe]")!.getAttribute("data-quantum-safe");
    for (const name of ["SHA-256", "RIPEMD-160", "BLAKE2 compression", "ML-DSA-44", "ML-DSA-65"]) expect(answer(name), name).toBe("yes");
    for (const name of ["ecrecover", "BN254 add", "BN254 multiply", "BN254 pairing", "KZG point evaluation", "BLS12-381 G1 add", "BLS12-381 pairing", "P256VERIFY"]) expect(answer(name), name).toBe("no");
    for (const name of ["identity", "modexp"]) expect(answer(name), name).toBe("n/a");
    expect(rowOf(t, "ecrecover")).toHaveTextContent("Shor's algorithm");
  });

  it("says live, and for BN254 that it will be disabled in a future upgrade", async () => {
    await open();
    const t = await table();
    expect(within(rowOf(t, "SHA-256")).getByText("Live").closest("[data-status]")).toHaveAttribute("data-status", "live");
    for (const name of ["BN254 add", "BN254 multiply", "BN254 pairing"]) {
      const r = rowOf(t, name);
      expect(within(r).getByText("To be disabled").closest("[data-status]")).toHaveAttribute("data-status", "to be disabled");
      expect(r).toHaveTextContent("a future upgrade will disable it");
    }
    expect(rowOf(t, "ML-DSA-65")).toHaveTextContent("Live since 2026-12-07T13:42:00Z. This price since 2026-12-12T09:00:00Z.");
    expect(rowOf(t, "ML-DSA-44")).toHaveTextContent("24,057 + 6 per 32-byte word of the message");
    expect(rowOf(t, "ML-DSA-65")).toHaveTextContent("37,380 + 6 per 32-byte word of the message");
    expect(rowOf(t, "ML-DSA-87")).toHaveTextContent("56,743 + 6 per 32-byte word of the message");
    expect(rowOf(t, "ML-DSA-87")).toHaveTextContent("Live since 2026-12-12T09:00:00Z.");
  });

  it("names the three ML-DSA levels in its lead and calls the cryptography post-quantum", async () => {
    await open();
    const lead = (await screen.findByText(/^The node serves the standard Ethereum precompiles of the Osaka fork/)).closest("p")!;
    expect(lead).toHaveTextContent("on top of them, ML-DSA-44, ML-DSA-65 and ML-DSA-87, the post-quantum signature checks. 6 of the 21 are post-quantum.");
  });

  it("names the six signature checks in its lead where the server returns the SLH-DSA rows, and gives each its standard, gas and start", async () => {
    await open("/contracts?view=precompiles", () => reply({ items: withSlh() }));
    const t = await table();
    const lead = (await screen.findByText(/^The node serves the standard Ethereum precompiles of the Osaka fork/)).closest("p")!;
    expect(lead).toHaveTextContent("on top of them, ML-DSA-44, ML-DSA-65, ML-DSA-87, SLH-DSA-SHA2-128s, SLH-DSA-SHA2-192s and SLH-DSA-SHA2-256s, the post-quantum signature checks. 9 of the 24 are post-quantum.");
    expect(screen.getByText("24 precompiles served by the node")).toBeInTheDocument();
    for (const [name, address, gas] of [["SLH-DSA-SHA2-128s", "0x15", "1,000"], ["SLH-DSA-SHA2-192s", "0x16", "2,000"], ["SLH-DSA-SHA2-256s", "0x17", "3,000"]] as const) {
      const row = rowOf(t, name);
      expect(row).toHaveTextContent(address);
      expect(row).toHaveTextContent(`Checks an ${name} signature (FIPS 205) over a message`);
      expect(row).toHaveTextContent(`${gas} + 6 per 32-byte word of the message`);
      expect(row).toHaveTextContent("Live since 1970-01-01T00:01:40Z. This price since 1970-01-01T00:01:40Z.");
      expect(row).toHaveTextContent("SLH-DSA is a post-quantum signature scheme, built to resist a large quantum computer.");
      expect(row).not.toHaveTextContent(/ML-DSA|FIPS 204/);
      expect(within(row).getByText("Yes").closest("[data-quantum-safe]")).toHaveAttribute("data-quantum-safe", "yes");
    }
    expect(rowOf(t, "ML-DSA-87")).toHaveTextContent("(FIPS 204)");
    expect(rowOf(t, "ML-DSA-87")).not.toHaveTextContent(/SLH|FIPS 205/);
  });

  it("names no SLH-DSA and no FIPS 205 anywhere on the page where the server returns the ML-DSA rows only, and no signature checks in its lead where it returns none", async () => {
    await open();
    await table();
    expect(document.body.textContent).not.toMatch(/SLH|FIPS 205/);
    cleanup();
    await open("/contracts?view=precompiles", () => reply({ items: precompilesFor([]).map((p) => ({ ...p, docsUrl: PRECOMPILE_DOCS })) }));
    await table();
    const lead = (await screen.findByText(/^The node serves the standard Ethereum precompiles of the Osaka fork/)).closest("p")!;
    expect(lead).toHaveTextContent(/^The node serves the standard Ethereum precompiles of the Osaka fork\. 3 of the 18 are post-quantum\./);
    expect(document.body.textContent).not.toMatch(/SLH|ML-DSA/);
  });

  it("links the docs page", async () => {
    await open();
    expect(await screen.findByRole("link", { name: /How it works/ })).toHaveAttribute("href", "https://docs.rome.builders/canton-zk-evm/quantum-safety");
  });

  it("lights the row a link points at, and scrolls to it", async () => {
    const scroll = vi.fn();
    Element.prototype.scrollIntoView = scroll;
    await open(`/precompiles#${ML65}`);
    const t = await table();
    await waitFor(() => expect(scroll).toHaveBeenCalled());
    expect(rowOf(t, "ML-DSA-65")).toHaveAttribute("aria-current", "true");
    expect(rowOf(t, "ML-DSA-44")).not.toHaveAttribute("aria-current");
  });

  it("says it cannot read the list when the answer fails", async () => {
    await open("/contracts?view=precompiles", () => reply({ error: "The explorer cannot read the node right now." }, 502));
    expect(await screen.findByText(/cannot read the node right now/)).toBeInTheDocument();
  });
});

describe("a precompile's address elsewhere on the explorer", () => {
  it("leads from a transaction's To to its row", async () => {
    const t = tx({ to: ML65, toToken: null, transfer: null, input: "0x" });
    fakeApi(route({ tx: () => reply(t), txSignature: () => reply(quantumSignature({ quantumSafe: false, bundle: null })) }));
    renderApp(`/tx/${t.hash}`);
    const dt = (await screen.findAllByText("To", { selector: "dt" }))[0]!;
    expect(within(dt.nextElementSibling as HTMLElement).getByRole("link", { name: ML65 })).toHaveAttribute("href", `/contracts?view=precompiles#${ML65}`);
  });

  it("leads from the internal calls of a transaction, and from its call tree, to its row", async () => {
    const t = tx();
    const detail = { derived: true, callCount: 1, index: 0, revertReason: null, maxFeePerGas: null, maxPriorityFeePerGas: null };
    const call = { traceAddress: [0], callType: "staticcall", from: addr(0xcb), to: ML65, value: "0", gas: 1000, gasUsed: 100, selector: null, inputSize: 0, error: null };
    const frame = (traceAddress: number[], to: string) => ({ traceAddress, type: "call", callType: "call", from: addr(0x5b), to, created: null, value: "0", input: "0x", inputSize: 0, gasUsed: 1, error: null });
    fakeApi(route({
      tx: () => reply(t), txDetail: () => reply(detail), txSignature: () => reply(plainOnly()),
      txInternal: () => reply({ derived: true, items: [call], next: null }),
      txTrace: () => reply({ truncated: false, frames: [frame([], addr(0xcb)), frame([0], ML65)] }),
    }));
    const into = (id: string) => screen.findAllByRole("link").then((ls) => ls.filter((l) => l.getAttribute("href") === `/contracts?view=precompiles#${ML65}` && l.closest(id)));
    renderApp(`/tx/${t.hash}?tab=internal`);
    await waitFor(async () => expect(await into('[role="tabpanel"]')).toHaveLength(1));
    cleanup();
    renderApp(`/tx/${t.hash}?tab=tree`);
    await waitFor(async () => expect(await into(".tree")).toHaveLength(1));
  });

  it("marks the address page of a precompile, with a link to its row", async () => {
    fakeApi(route({ addresses: (a, sub) => (sub === "" ? reply(addressDetail({ address: ML65 })) : reply({ items: [], next: null, derived: true })), labels: labelsOf([]) }));
    renderApp(`/address/${ML65}`);
    expect(await screen.findByRole("link", { name: "Precompile" })).toHaveAttribute("href", `/contracts?view=precompiles#${ML65}`);
  });
});

const plainOnly = () => quantumSignature({ quantumSafe: false, bundle: null });
