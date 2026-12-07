// @vitest-environment jsdom
import { screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { QuantumOverview } from "../api.ts";
import { REST_FIELDS } from "../../server/rest/fields.ts";
import { addr, addressDetail, fakeApi, hash, renderApp, reply, route, status, type Reply } from "../test-utils.tsx";
import { proofFacts } from "./QuantumParts.tsx";

export const ENTRY_POINT = "0x3727f1a34a72c573f3420713197e5df5e2cf19d2", FACTORY = "0xb7773d6f5bef02e3bf84c5e406f6561368c0558d", VALIDATOR = "0x650732b07cdb78ecb0fc10c9040a0dd594a6f15b";

/** The answer of /api/quantum as Ostia TestNet's deployment gives it: two accounts, three operations (two of them succeeded). */
export const quantumOverview = (over: Partial<QuantumOverview> = {}): QuantumOverview => ({
  through: 21, entryPoint: ENTRY_POINT, factory: FACTORY, validator: VALIDATOR, bundlerUrl: "https://ostia.testnet.romeprotocol.xyz/bundler", docsUrl: "https://docs.rome.builders/canton-zk-evm/quantum-safety",
  makeUrl: "https://swap.ostia.testnet.romeprotocol.xyz",
  precompiles: [
    { address: "0x0000000000000000000000000000000000000012", name: "ML-DSA-44", baseGas: 39168, perWordGas: 42 },
    { address: "0x0000000000000000000000000000000000000013", name: "ML-DSA-65", baseGas: 65720, perWordGas: 42 },
  ],
  precompilesLiveSince: "2026-12-07T13:42:00Z",
  accounts: { count: 2, items: [
    { account: addr(0xa2), owner: addr(0xb1), block: 20, timestamp: 1796650000, txHash: hash(0xf2) },
    { account: addr(0xa1), owner: addr(0xb2), block: 10, timestamp: null, txHash: null },
  ] },
  operations: { count: 3, succeeded: 2, items: [
    { userOpHash: hash(0x07), sender: addr(0xa2), success: true, block: 21, timestamp: 1796650008, txHash: hash(0xf3) },
    { userOpHash: hash(0x06), sender: addr(0xa1), success: false, block: 15, timestamp: 1796649000, txHash: hash(0xf1) },
    { userOpHash: hash(0x05), sender: addr(0xa1), success: true, block: 11, timestamp: 1796648000, txHash: hash(0xf0) },
  ] },
  ...over,
});

const STARK_PINS = { programVK: "0x" + "ab".repeat(32), rootC: "0x" + "cd".repeat(32), file: "session.txt", keys: [
  { fromBlock: 0, programVK: "0x" + "ab".repeat(32), rootC: "0x" + "cd".repeat(32), zisk: "1.4.0", kind: "plonk" as const },
  { fromBlock: 138534, programVK: "0x" + "ab".repeat(32), rootC: "0x" + "cd".repeat(32), zisk: "1.4.0", kind: "stark" as const },
] };
type Seen = { quantum?: Partial<QuantumOverview>; answer?: () => Reply; pins?: typeof STARK_PINS | { programVK: string; rootC: string; file: string }; on?: boolean; address?: (a: string) => Reply };
async function open(seen: Seen = {}, path = "/quantum-safe") {
  const calls = fakeApi(route({
    status: () => reply(status({ pins: seen.pins ?? STARK_PINS, quantumSafe: seen.on ?? true })),
    quantum: seen.answer ?? (() => reply(quantumOverview(seen.quantum))),
    addresses: (a, sub) => (sub === "" ? (seen.address ? seen.address(a) : reply(addressDetail({ address: a }))) : reply({ items: [], next: null, derived: true })),
  }));
  renderApp(path);
  return calls;
}
const rowOf = (table: HTMLElement, name: RegExp | string) => within(table).getAllByRole("row").find((r) => within(r).queryByRole("rowheader", { name }))!;
const statusTable = async () => within(await screen.findByRole("region", { name: "Status" })).getByRole("table", { name: "Post-quantum status" });

describe("the recorded answer", () => {
  it("holds the fields the server's answer names, so that the page is tested on what it will get", () => {
    const q = quantumOverview();
    expect(Object.keys(q).sort()).toEqual([...REST_FIELDS.quantum].sort());
    expect(Object.keys(q.precompiles[0]!).sort()).toEqual([...REST_FIELDS.quantumPrecompile].sort());
    expect(Object.keys(q.accounts).sort()).toEqual([...REST_FIELDS.quantumAccounts].sort());
    expect(Object.keys(q.accounts.items[0]!).sort()).toEqual([...REST_FIELDS.quantumAccount].sort());
    expect(Object.keys(q.operations).sort()).toEqual([...REST_FIELDS.quantumOperations].sort());
    expect(Object.keys(q.operations.items[0]!).sort()).toEqual([...REST_FIELDS.quantumOperation].sort());
  });
});

describe("what the block proofs are, from the pins", () => {
  it("reads STARK from the newest key range, and where the run of STARK ranges begins", () => {
    expect(proofFacts(STARK_PINS)).toEqual({ stark: true, since: 138534 });
    expect(proofFacts({ ...STARK_PINS, keys: [{ ...STARK_PINS.keys[1]!, fromBlock: 0 }] })).toEqual({ stark: true, since: 0 });
    expect(proofFacts({ ...STARK_PINS, keys: [...STARK_PINS.keys, { ...STARK_PINS.keys[1]!, fromBlock: 200000 }] })).toEqual({ stark: true, since: 138534 });
  });
  it("reads PLONK for a chain with no kind or a PLONK range last, and nothing before the status is read", () => {
    expect(proofFacts({ programVK: "0x1", rootC: "0x2", file: "f" })).toEqual({ stark: false, since: null });
    expect(proofFacts({ ...STARK_PINS, keys: [STARK_PINS.keys[0]!] })).toEqual({ stark: false, since: null });
    expect(proofFacts(undefined)).toBeNull();
  });
});

describe("the header", () => {
  it("links the page where the server has it, and not where it does not", async () => {
    await open({}, "/stats");
    const link = await screen.findByRole("link", { name: "Quantum Safe" });
    expect(link).toHaveAttribute("href", "/quantum-safe");
  });

  it("has no link where the server has no such page", async () => {
    await open({ on: false }, "/stats");
    await screen.findByRole("heading", { name: "Stats" });
    expect(screen.queryByRole("link", { name: "Quantum Safe" })).toBeNull();
  });

  it("lights its entry on the page, and names the tab for it", async () => {
    await open();
    await screen.findByRole("heading", { name: "Quantum Safe" });
    expect(await screen.findByRole("link", { name: "Quantum Safe" })).toHaveAttribute("aria-current", "page");
    await waitFor(() => expect(document.title).toBe("Quantum Safe · Ostia DevNet"));
  });
});

describe("the Quantum Safe page: the status", () => {
  it("has a row for each part, each with a plain yes or no", async () => {
    await open();
    const table = await statusTable();
    const yes = (name: RegExp | string) => expect(rowOf(table, name)).toHaveTextContent(/Yes/);
    const no = (name: RegExp | string) => { expect(rowOf(table, name)).toHaveTextContent(/No/); expect(rowOf(table, name)).not.toHaveTextContent(/Yes/); };
    yes("Block proofs"); yes(/ML-DSA-44 precompile/); yes(/ML-DSA-65 precompile/); yes("Quantum Safe accounts"); yes("Public bundler");
    no("Ordinary wallet accounts"); no(/BN254 precompiles/);
  });

  it("says the blocks are proven with STARKs, and from which block PLONK is refused", async () => {
    await open();
    const row = rowOf(await statusTable(), "Block proofs");
    expect(row).toHaveTextContent("hash-based proof");
    expect(row).toHaveTextContent("checked on Canton");
    expect(row).toHaveTextContent("Every block from block 138,534 on is proven with a STARK");
    expect(row).toHaveTextContent("PLONK proofs are refused from that block.");
  });

  it("says PLONK has never been accepted for a chain whose STARK range begins at block 0", async () => {
    await open({ pins: { ...STARK_PINS, keys: [{ ...STARK_PINS.keys[1]!, fromBlock: 0 }] } });
    const row = rowOf(await statusTable(), "Block proofs");
    expect(row).toHaveTextContent("Every block is proven with a STARK");
    expect(row).toHaveTextContent("PLONK proofs have never been accepted.");
  });

  it("says no, in plain words, for a chain that still proves with PLONK", async () => {
    await open({ pins: { programVK: "0x" + "ab".repeat(32), rootC: "0x" + "cd".repeat(32), file: "session.txt" } });
    const row = rowOf(await statusTable(), "Block proofs");
    expect(row).toHaveTextContent("PLONK");
    expect(row).toHaveTextContent("No");
    expect(row).not.toHaveTextContent("Yes");
  });

  it("gives each precompile's address, gas and the day it went live", async () => {
    await open();
    const table = await statusTable();
    expect(rowOf(table, /ML-DSA-44 precompile/)).toHaveTextContent("0x12");
    expect(rowOf(table, /ML-DSA-44 precompile/)).toHaveTextContent("39,168 gas + 42 per 32-byte word");
    expect(rowOf(table, /ML-DSA-44 precompile/)).toHaveTextContent("Live since 07 Dec 2026, 13:42:00 UTC");
    expect(rowOf(table, /ML-DSA-65 precompile/)).toHaveTextContent("0x13");
    expect(rowOf(table, /ML-DSA-65 precompile/)).toHaveTextContent("65,720 gas + 42 per 32-byte word");
  });

  it("links the EntryPoint, the factory and the validator to their pages, and the bundler to its address", async () => {
    await open();
    const row = rowOf(await statusTable(), "Quantum Safe accounts");
    const links = within(row).getAllByRole("link").map((l) => l.getAttribute("href"));
    expect(links).toEqual([`/address/${ENTRY_POINT}`, `/address/${FACTORY}`, `/address/${VALIDATOR}`]);
    const bundler = within(rowOf(await statusTable(), "Public bundler")).getByRole("link");
    expect(bundler).toHaveAttribute("href", "https://ostia.testnet.romeprotocol.xyz/bundler");
    expect(bundler).toHaveAttribute("rel", "noopener noreferrer");
  });

  it("says the BN254 precompiles still answer and will be disabled in a future upgrade", async () => {
    await open();
    const row = rowOf(await statusTable(), /BN254 precompiles/);
    expect(row).toHaveTextContent("still answer");
    expect(row).toHaveTextContent("will be disabled in a future upgrade");
  });
});

describe("the Quantum Safe page: getting an account", () => {
  it("has a button to the Swap and a link to the docs, both in a new tab", async () => {
    await open();
    const get = await screen.findByRole("link", { name: /Get a quantum account/ });
    expect(get).toHaveAttribute("href", "https://swap.ostia.testnet.romeprotocol.xyz");
    expect(get).toHaveAttribute("target", "_blank");
    expect(get).toHaveAttribute("rel", "noopener noreferrer");
    expect(screen.getByRole("link", { name: /How it works/ })).toHaveAttribute("href", "https://docs.rome.builders/canton-zk-evm/quantum-safety");
  });

  it("makes no key and no account itself", async () => {
    const calls = await open();
    await screen.findByRole("heading", { name: "Quantum Safe" });
    expect(calls.every((c) => c.startsWith("/api/"))).toBe(true);
  });
});

describe("the Quantum Safe page: the activity", () => {
  it("counts the accounts made, the operations run and the ones that succeeded, through the block counted to", async () => {
    await open();
    const counts = await screen.findByRole("group", { name: "Counts" });
    expect(within(counts).getByText("Accounts made").nextElementSibling).toHaveTextContent("2");
    expect(within(counts).getByText("Operations run").nextElementSibling).toHaveTextContent("3");
    expect(within(counts).getByText("Operations that succeeded").nextElementSibling).toHaveTextContent("2");
    expect(screen.getByText("through block 21")).toBeInTheDocument();
  });

  it("lists the newest accounts and operations, each linking its transaction, block and account", async () => {
    await open();
    const accounts = await screen.findByRole("table", { name: "Newest Quantum Safe accounts" });
    const first = within(accounts).getAllByRole("row")[1]!;
    expect(within(first).getAllByRole("link").map((l) => l.getAttribute("href"))).toEqual([`/address/${addr(0xa2)}`, `/address/${addr(0xb1)}`, `/tx/${hash(0xf2)}`, "/block/20"]);
    // an account whose transaction the explorer has not stored says so and has no link to it
    const second = within(accounts).getAllByRole("row")[2]!;
    expect(within(second).getAllByRole("link").map((l) => l.getAttribute("href"))).toEqual([`/address/${addr(0xa1)}`, `/address/${addr(0xb2)}`, "/block/10"]);
    const ops = screen.getByRole("table", { name: "Newest Quantum Safe operations" });
    const rows = within(ops).getAllByRole("row").slice(1);
    expect(rows).toHaveLength(3);
    expect(rows[0]).toHaveTextContent("Succeeded");
    expect(rows[1]).toHaveTextContent("Failed");
    expect(within(rows[0]!).getAllByRole("link").map((l) => l.getAttribute("href"))).toEqual([`/address/${addr(0xa2)}`, `/tx/${hash(0xf3)}`, "/block/21"]);
  });

  it("says plainly that nothing has happened yet", async () => {
    await open({ quantum: { through: null, accounts: { count: 0, items: [] }, operations: { count: 0, succeeded: 0, items: [] } } });
    expect(await screen.findByText("No Quantum Safe account has been made yet.")).toBeInTheDocument();
    expect(screen.getByText("No operation of a Quantum Safe account has run yet.")).toBeInTheDocument();
    expect(screen.queryByText(/through block/)).toBeNull();
  });

  it("says the read failed, and has no table of counts", async () => {
    await open({ answer: () => reply({ error: "The explorer cannot read the chain right now." }, 502) });
    expect(await screen.findByText(/cannot read the chain right now/)).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: "Counts" })).toBeNull();
  });
});

describe("the Quantum Safe page: the lookup", () => {
  const ask = async (text: string) => {
    const user = userEvent.setup();
    await user.type(await screen.findByRole("textbox", { name: "Address to check" }), text);
    return user;
  };

  it("says yes for an account the factory made, and links its page", async () => {
    await open({ address: (a) => reply(addressDetail({ address: a, kind: "contract", quantumSafe: true })) });
    const user = await ask(addr(0xa1));
    await user.click(screen.getByRole("button", { name: "Check" }));
    const answer = await screen.findByText(/the factory made it/);
    expect(answer.closest("p")).toHaveTextContent("Yes");
    expect(within(answer.closest("p")!).getByRole("link")).toHaveAttribute("href", `/address/${addr(0xa1)}`);
  });

  it("says no for an address the factory did not make", async () => {
    await open();
    const user = await ask(addr(0x5b).toUpperCase().replace("0X", "0x"));
    await user.click(screen.getByRole("button", { name: "Check" }));
    const answer = await screen.findByText(/the factory did not make it/);
    expect(answer.closest("p")).toHaveTextContent("No");
  });

  it("says an address the explorer has not seen is not one, and refuses a text that is no address", async () => {
    await open({ address: () => reply({ error: "Not found." }, 404) });
    const user = await ask("0x12");
    expect(screen.getByRole("button", { name: "Check" })).toBeDisabled();
    expect(screen.getByText("An address is 0x and 40 hex digits.")).toBeInTheDocument();
    await user.clear(screen.getByRole("textbox", { name: "Address to check" }));
    await user.type(screen.getByRole("textbox", { name: "Address to check" }), addr(0x77));
    await user.click(screen.getByRole("button", { name: "Check" }));
    expect(await screen.findByText(/has not seen/)).toBeInTheDocument();
  });
});
