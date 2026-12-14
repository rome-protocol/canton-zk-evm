// @vitest-environment jsdom
import { cleanup, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { QuantumOverview } from "../api.ts";
import { REST_FIELDS } from "../../server/rest/fields.ts";
import { NAV } from "../components/Shell.tsx";
import { addr, addressDetail, fakeApi, hash, renderApp, reply, route, status, type Reply } from "../test-utils.tsx";
import { PRECOMPILE_DOCS, precompilesFor } from "../../server/precompiles.ts";
import { mlDsaAt, slhDsaAt } from "../../server/quantum.ts";
import { SLH, T, V1 } from "../../test/ml-dsa.ts";
import { percent, proofFacts } from "./QuantumParts.tsx";

export const ENTRY_POINT = "0x3727f1a34a72c573f3420713197e5df5e2cf19d2", FACTORY = "0xb7773d6f5bef02e3bf84c5e406f6561368c0558d", VALIDATOR = "0x650732b07cdb78ecb0fc10c9040a0dd594a6f15b";

/** The answer of /api/quantum as Ostia TestNet's deployment gives it at the release time T: two accounts of the factory and one frame account, three operations (two of them succeeded), the ML-DSA precompiles in force at T. */
export const quantumOverview = (over: Partial<QuantumOverview> = {}): QuantumOverview => ({
  through: 21, entryPoint: ENTRY_POINT, factory: FACTORY, validator: VALIDATOR, bundlerUrl: "https://ostia.testnet.romeprotocol.xyz/bundler", docsUrl: "https://docs.rome.builders/canton-zk-evm/quantum-safety",
  makeUrl: "https://swap.ostia.testnet.romeprotocol.xyz/quantum-safe",
  precompiles: mlDsaAt(V1, T), precompilesLiveSince: "2026-12-07T13:42:00Z",
  accounts: { count: 2, total: 3, items: [
    { account: addr(0xa2), owner: addr(0xb1), block: 20, timestamp: 1796650000, txHash: hash(0xf2) },
    { account: addr(0xa1), owner: addr(0xb2), block: 10, timestamp: null, txHash: null },
  ], standard: 6, standardThrough: 21, quantumShare: 3 / 9 },
  frames: { accounts: { count: 1, items: [{ account: addr(0xc1), scheme: "ML-DSA-87", block: 22, txHash: hash(0xf4) }] }, transactions: { count: 4 } },
  operations: { count: 3, succeeded: 2, last24h: 2, items: [
    { userOpHash: hash(0x07), sender: addr(0xa2), success: true, block: 21, timestamp: 1796650008, txHash: hash(0xf3) },
    { userOpHash: hash(0x06), sender: addr(0xa1), success: false, block: 15, timestamp: 1796649000, txHash: hash(0xf1) },
    { userOpHash: hash(0x05), sender: addr(0xa1), success: true, block: 11, timestamp: 1796648000, txHash: hash(0xf0) },
  ] },
  transactions: { withQuantum: 3, total: 1200, share: 0.0025 },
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
    expect(Object.keys(mlDsaAt(V1, T - 1)[0]!.later[0]!).sort()).toEqual([...REST_FIELDS.quantumPrecompileLater].sort());
    expect(Object.keys(q.accounts).sort()).toEqual([...REST_FIELDS.quantumAccounts].sort());
    expect(Object.keys(q.accounts.items[0]!).sort()).toEqual([...REST_FIELDS.quantumAccount].sort());
    expect(Object.keys(q.frames).sort()).toEqual([...REST_FIELDS.quantumFrames].sort());
    expect(Object.keys(q.frames.accounts).sort()).toEqual([...REST_FIELDS.quantumFrameAccounts].sort());
    expect(Object.keys(q.frames.accounts.items[0]!).sort()).toEqual([...REST_FIELDS.quantumFrameAccount].sort());
    expect(Object.keys(q.frames.transactions).sort()).toEqual([...REST_FIELDS.quantumFrameTransactions].sort());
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
    const link = await screen.findByRole("link", { name: "Quantum" });
    expect(link).toHaveAttribute("href", "/quantum-safe");
  });

  it("has no link where the server has no such page", async () => {
    await open({ on: false }, "/stats");
    await screen.findByRole("heading", { name: "Stats" });
    expect(screen.queryByRole("link", { name: "Quantum" })).toBeNull();
  });

  it("lights its entry on the page, and names the tab for it", async () => {
    await open();
    await screen.findByRole("heading", { name: "Quantum accounts" });
    expect(await screen.findByRole("link", { name: "Quantum" })).toHaveAttribute("aria-current", "page");
    await waitFor(() => expect(document.title).toBe("Quantum · Ostia DevNet"));
  });
});

describe("the words of the pages", () => {
  it("never call an account or a page quantum safe, on every page the header links and on the Precompiles view: not in the text, a label, a title, a placeholder or an alt", async () => {
    const info = { on: true, address: "0x" + "fa".repeat(20), balance: "1000000000000000000", amount: "1000000000000000000", perAddressSeconds: 86400, queue: 0, balanceBlock: 21, quantum: { on: true, amount: "5000000000000000000", url: "https://swap.example/quantum-safe", transferGas: "21202" } };
    const routes = [...NAV.filter(([, , built]) => built).map(([to]) => to), "/contracts?view=precompiles"];
    for (const path of routes) {
      fakeApi(route({
        status: () => reply(status({ quantumSafe: true, swapUrl: "https://swap.example", faucet: { on: true }, pins: STARK_PINS })),
        quantum: () => reply(quantumOverview()), faucet: () => reply(info),
        precompiles: () => reply({ items: precompilesFor(mlDsaAt(V1, T)).map((p) => ({ ...p, docsUrl: PRECOMPILE_DOCS })) }),
      }));
      renderApp(path);
      await screen.findByRole("link", { name: "Quantum" });
      if (path === "/") await screen.findByRole("region", { name: "Quantum accounts" });
      if (path === "/quantum-safe") await statusTable();
      if (path === "/faucet") await screen.findByRole("heading", { name: "Quantum account" });
      if (path.includes("precompiles")) await screen.findByRole("table", { name: "Precompiles" });
      const seen = [document.body.textContent ?? "", ...[...document.body.querySelectorAll("[aria-label],[title],[placeholder],[alt]")].flatMap((e) => ["aria-label", "title", "placeholder", "alt"].map((a) => e.getAttribute(a) ?? ""))];
      expect(seen.filter((t) => /quantum[\s-]?safe/i.test(t)), path).toEqual([]);
      cleanup();
    }
  }, 60000);
});

describe("the Quantum Safe page: the status", () => {
  it("has a row for each part, each with a plain yes or no", async () => {
    await open();
    const table = await statusTable();
    const yes = (name: RegExp | string) => expect(rowOf(table, name)).toHaveTextContent(/Yes/);
    const no = (name: RegExp | string) => { expect(rowOf(table, name)).toHaveTextContent(/No/); expect(rowOf(table, name)).not.toHaveTextContent(/Yes/); };
    yes("Block proofs"); yes(/ML-DSA-44 precompile/); yes(/ML-DSA-65 precompile/); yes(/ML-DSA-87 precompile/); yes("Quantum accounts"); yes("Public bundler");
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

  it("gives each precompile's address, the gas in force at the head, when it went live and when that price began, from the chain's own settings: 0x14 and 24,057 at T", async () => {
    await open();
    const table = await statusTable();
    expect(rowOf(table, /ML-DSA-44 precompile/)).toHaveTextContent("0x12");
    expect(rowOf(table, /ML-DSA-44 precompile/)).toHaveTextContent("24,057 gas + 6 per 32-byte word");
    expect(rowOf(table, /ML-DSA-44 precompile/)).toHaveTextContent("Live since 07 Dec 2026, 13:42:00 UTC. This price since 12 Dec 2026, 09:00:00 UTC.");
    expect(rowOf(table, /ML-DSA-65 precompile/)).toHaveTextContent("0x13");
    expect(rowOf(table, /ML-DSA-65 precompile/)).toHaveTextContent("37,380 gas + 6 per 32-byte word");
    expect(rowOf(table, /ML-DSA-87 precompile/)).toHaveTextContent("0x14");
    expect(rowOf(table, /ML-DSA-87 precompile/)).toHaveTextContent("56,743 gas + 6 per 32-byte word");
    expect(rowOf(table, /ML-DSA-87 precompile/)).toHaveTextContent("Live since 12 Dec 2026, 09:00:00 UTC. This price since 12 Dec 2026, 09:00:00 UTC.");
    expect(within(rowOf(table, /ML-DSA-87 precompile/)).getByRole("link", { name: "0x14" })).toHaveAttribute("href", "/contracts?view=precompiles#0x0000000000000000000000000000000000000014");
  });

  it("before T gives the 12-07 prices, with no 0x14, and names the prices that begin later", async () => {
    await open({ quantum: { precompiles: mlDsaAt(V1, T - 1) } });
    const table = await statusTable();
    expect(rowOf(table, /ML-DSA-65 precompile/)).toHaveTextContent("65,720 gas + 42 per 32-byte word");
    expect(rowOf(table, /ML-DSA-65 precompile/)).toHaveTextContent("This price since 07 Dec 2026, 13:42:00 UTC. From 12 Dec 2026, 09:00:00 UTC: 37,380 gas + 6 per 32-byte word of the message.");
    expect(within(table).queryByRole("rowheader", { name: /ML-DSA-87/ })).toBeNull();
  });


  it("links the EntryPoint, the factory and the validator to their pages, and the bundler to its address", async () => {
    await open();
    const row = rowOf(await statusTable(), "Quantum accounts");
    expect(row).toHaveTextContent("which only an ML-DSA-65 key can move or change, and the post-quantum frame accounts, whose frame transactions are approved by a post-quantum signature");
    expect(row).not.toHaveTextContent("ML-DSA-87");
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
  it("says in its lead and its About that a quantum account is of two kinds: the factory's, moved only by an ML-DSA-65 key, and a frame account, approved by a post-quantum signature", async () => {
    await open();
    const kinds = "an account the account factory made is moved only by an ML-DSA-65 key";
    const frames = "a frame account's frame transactions are approved by a post-quantum signature in a proof frame";
    const lead = (await screen.findByText(/^A quantum account signs with a post-quantum signature, one built to resist quantum computers/)).closest("p")!;
    expect(lead).toHaveTextContent(kinds + ", and " + frames);
    expect(lead).toHaveTextContent("this page shows what is post-quantum on Ostia and what the accounts have done.");
    const about = document.getElementById(screen.getByRole("button", { name: "About Quantum accounts" }).getAttribute("aria-describedby")!)!;
    expect(about).toHaveTextContent("A quantum account signs with a post-quantum signature scheme, one built to resist such a computer: " + kinds + " (FIPS 204), and " + frames);
    expect(about).toHaveTextContent("counts the quantum accounts and what they have done.");
  });

  it("has a button to the Swap and a link to the docs, both in a new tab", async () => {
    await open();
    const get = await screen.findByRole("link", { name: /Get a quantum account/ });
    expect(get).toHaveAttribute("href", "https://swap.ostia.testnet.romeprotocol.xyz/quantum-safe");
    expect(get).toHaveAttribute("target", "_blank");
    expect(get).toHaveAttribute("rel", "noopener noreferrer");
    expect(screen.getByRole("link", { name: /How it works/ })).toHaveAttribute("href", "https://docs.rome.builders/canton-zk-evm/quantum-safety");
  });

  it("makes no key and no account itself", async () => {
    const calls = await open();
    await screen.findByRole("heading", { name: "Quantum accounts" });
    expect(calls.every((c) => c.startsWith("/api/"))).toBe(true);
  });
});

describe("the Quantum Safe page: the activity", () => {
  it("counts the quantum accounts, the ML-DSA-signed operations (and the last 24 hours) and their share of all transactions, through the block counted to", async () => {
    await open();
    const counts = await screen.findByRole("group", { name: "Counts" });
    expect(within(counts).getByText("ML-DSA-signed operations").nextElementSibling).toHaveTextContent("3");
    expect(within(counts).getByText("ML-DSA-signed operations").parentElement).toHaveTextContent("2 succeeded");
    expect(within(counts).getByText("Operations, last 24 hours").nextElementSibling).toHaveTextContent("2");
    expect(within(counts).getByText("Share of all transactions").nextElementSibling).toHaveTextContent("0.25%");
    expect(within(counts).getByText("Share of all transactions").parentElement).toHaveTextContent("3 of 1,200 carry one");
    expect(screen.getByText("through block 21")).toBeInTheDocument();
  });

  it("counts the quantum-safe accounts (the factory's and the frame accounts) against the standard accounts, with the share of both together, says what a standard account is, and the block it is counted to", async () => {
    await open();
    const accounts = await screen.findByRole("group", { name: "Accounts" });
    expect(within(accounts).getByText("Quantum accounts").nextElementSibling).toHaveTextContent("3");
    expect(within(accounts).getByText("Quantum accounts").parentElement).toHaveTextContent("made by the account factory: 2 · post-quantum frame accounts: 1");
    expect(within(accounts).getByText("Standard accounts").nextElementSibling).toHaveTextContent("6");
    expect(within(accounts).getByText("Quantum account share").nextElementSibling).toHaveTextContent("33.3%");
    expect(within(accounts).getByText("Quantum account share").parentElement).toHaveTextContent("of quantum and standard accounts together");
    const def = document.querySelector(".pq-def")!;
    expect(def).toHaveTextContent("A standard account is an address that has sent at least one transaction: an ordinary account whose transactions an ECDSA key signs");
    expect(def).toHaveTextContent("Standard accounts are counted through block 21.");
    // the three labels are explained in a balloon that leads to the Swap's Quantum Safe page
    const help = screen.getByRole("button", { name: "About the account labels" });
    expect(help).toBeInTheDocument();
    expect(document.getElementById(help.getAttribute("aria-describedby")!)).toHaveTextContent("Quantum: an account that only an ML-DSA key can move");
    expect(document.getElementById(help.getAttribute("aria-describedby")!)!.querySelector("a")).toHaveAttribute("href", "https://swap.ostia.testnet.romeprotocol.xyz/quantum-safe");
  });

  it("gives no count of standard accounts and no share until the explorer has counted them, and never a partial number", async () => {
    await open({ quantum: { accounts: { count: 2, total: 2, items: [], standard: null, standardThrough: null, quantumShare: null } } });
    const accounts = await screen.findByRole("group", { name: "Accounts" });
    expect(within(accounts).getByText("Quantum accounts").nextElementSibling).toHaveTextContent("2");
    expect(within(accounts).getByText("Standard accounts").nextElementSibling).toHaveTextContent("—");
    expect(within(accounts).getByText("Standard accounts").parentElement).toHaveTextContent("has not counted them yet");
    expect(within(accounts).getByText("Quantum account share").nextElementSibling).toHaveTextContent("—");
    expect(document.querySelector(".pq-def")).not.toHaveTextContent("counted through block");
  });

  it("gives no share where the explorer cannot say the chain's total, and a share too small to see as less than 0.01%", async () => {
    await open({ quantum: { transactions: { withQuantum: 3, total: null, share: null } } });
    const counts = await screen.findByRole("group", { name: "Counts" });
    expect(within(counts).getByText("Share of all transactions").nextElementSibling).toHaveTextContent("—");
    expect(within(counts).getByText("Share of all transactions").parentElement).toHaveTextContent("cannot say the total");
    expect(percent(0.00001)).toBe("<0.01%");
    expect(percent(0)).toBe("0%");
    expect(percent(0.5)).toBe("50.0%");
  });

  it("links each ML-DSA precompile to its row on the Precompiles page and the whole list", async () => {
    await open();
    const table = await statusTable();
    expect(within(rowOf(table, /ML-DSA-65 precompile/)).getByRole("link", { name: "0x13" })).toHaveAttribute("href", "/contracts?view=precompiles#0x0000000000000000000000000000000000000013");
    expect(within(rowOf(table, /ML-DSA-65 precompile/)).getByText(/per 32-byte word of the message/)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "all precompiles" })).toHaveAttribute("href", "/contracts?view=precompiles");
  });

  it("lists the newest accounts and operations, each linking its transaction, block and account", async () => {
    await open();
    const accounts = await screen.findByRole("table", { name: "Newest quantum accounts" });
    const first = within(accounts).getAllByRole("row")[1]!;
    expect(within(first).getAllByRole("link").map((l) => l.getAttribute("href"))).toEqual([`/address/${addr(0xa2)}`, `/address/${addr(0xb1)}`, `/tx/${hash(0xf2)}`, "/block/20"]);
    // an account whose transaction the explorer has not stored says so and has no link to it
    const second = within(accounts).getAllByRole("row")[2]!;
    expect(within(second).getAllByRole("link").map((l) => l.getAttribute("href"))).toEqual([`/address/${addr(0xa1)}`, `/address/${addr(0xb2)}`, "/block/10"]);
    const ops = screen.getByRole("table", { name: "Newest quantum account operations" });
    const rows = within(ops).getAllByRole("row").slice(1);
    expect(rows).toHaveLength(3);
    expect(rows[0]).toHaveTextContent("Succeeded");
    expect(rows[1]).toHaveTextContent("Failed");
    expect(within(rows[0]!).getAllByRole("link").map((l) => l.getAttribute("href"))).toEqual([`/address/${addr(0xa2)}`, `/tx/${hash(0xf3)}`, "/block/21"]);
  });

  it("counts the post-quantum frame accounts and frame transactions, and lists the newest frame accounts with their scheme, first transaction and block", async () => {
    await open();
    const tiles = await screen.findByRole("group", { name: "Frame accounts" });
    expect(within(tiles).getByText("Post-quantum frame accounts").nextElementSibling).toHaveTextContent("1");
    expect(within(tiles).getByText("Post-quantum frame transactions").nextElementSibling).toHaveTextContent("4");
    const table = screen.getByRole("table", { name: "Newest post-quantum frame accounts" });
    const row = within(table).getAllByRole("row")[1]!;
    expect(row).toHaveTextContent("ML-DSA-87");
    expect(within(row).getAllByRole("link").map((l) => l.getAttribute("href"))).toEqual([`/address/${addr(0xc1)}`, `/tx/${hash(0xf4)}`, "/block/22"]);
  });

  it("says plainly that nothing has happened yet", async () => {
    await open({ quantum: { through: null, accounts: { count: 0, total: 0, items: [], standard: null, standardThrough: null, quantumShare: null }, frames: { accounts: { count: 0, items: [] }, transactions: { count: 0 } }, operations: { count: 0, succeeded: 0, last24h: 0, items: [] } } });
    expect(await screen.findByText("No quantum account has been made yet.")).toBeInTheDocument();
    expect(screen.getByText("No operation of a quantum account has run yet.")).toBeInTheDocument();
    expect(screen.getByText("No post-quantum frame account has sent a frame transaction yet.")).toBeInTheDocument();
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

  it("says in its info that the explorer knows a quantum account by the factory's index or, for a direct-signing account, by its code", async () => {
    await open();
    const info = document.getElementById((await screen.findByRole("button", { name: "About Check an address" })).getAttribute("aria-describedby")!)!;
    expect(info).toHaveTextContent("made the address, from the explorer's index");
    expect(info).toHaveTextContent("direct-signing account, which the explorer knows by its code");
  });

  it("says yes for an account the factory made, and links its page", async () => {
    await open({ address: (a) => reply(addressDetail({ address: a, kind: "contract", quantumSafe: true })) });
    const user = await ask(addr(0xa1));
    await user.click(screen.getByRole("button", { name: "Check" }));
    const answer = await screen.findByText(/the account factory made it/);
    expect(answer.closest("p")).toHaveTextContent("Yes");
    expect(within(answer.closest("p")!).getByRole("link")).toHaveAttribute("href", `/address/${addr(0xa1)}`);
  });

  it("says yes for a direct-signing account, with its level, whether or not the factory made anything", async () => {
    for (const level of ["ML-DSA-65", "ML-DSA-87"] as const) {
      await open({ address: (a) => reply(addressDetail({ address: a, kind: "account", quantumSafe: true, accountType: "quantum-safe", directSigning: level })) });
      const user = await ask(addr(0xd1));
      await user.click(screen.getByRole("button", { name: "Check" }));
      const answer = await screen.findByText(/is a quantum account: direct signing, ML-DSA-\d\d\./);
      expect(answer.closest("p")).toHaveTextContent(`is a quantum account: direct signing, ${level}.`);
      expect(answer.closest("p")).toHaveTextContent("Yes");
      expect(within(answer.closest("p")!).getByRole("link")).toHaveAttribute("href", `/address/${addr(0xd1)}`);
      cleanup();
    }
  });

  it("says no for an address the factory did not make", async () => {
    await open();
    const user = await ask(addr(0x5b).toUpperCase().replace("0X", "0x"));
    await user.click(screen.getByRole("button", { name: "Check" }));
    const answer = await screen.findByText(/was not made by the account factory/);
    expect(answer.closest("p")).toHaveTextContent("No");
  });

  it("says no for a contract or a standard account, by the address's own type", async () => {
    await open({ address: (a) => reply(addressDetail({ address: a, kind: "contract", quantumSafe: false, accountType: "contract" })) });
    const user = await ask(addr(0xc1));
    await user.click(screen.getByRole("button", { name: "Check" }));
    expect((await screen.findByText(/was not made by the account factory/)).closest("p")).toHaveTextContent("No");
  });

  it("says neither no nor that the factory did not make it for an address whose type is not known yet, and says what is known", async () => {
    await open({ address: (a) => reply(addressDetail({ address: a, kind: "contract", quantumSafe: false, accountType: null })) });
    const user = await ask(addr(0xa7));
    await user.click(screen.getByRole("button", { name: "Check" }));
    const answer = (await screen.findByText(/not counted yet/)).closest("p")!;
    expect(answer).toHaveTextContent("through block 21");
    expect(answer).not.toHaveTextContent("No");
    expect(answer).not.toHaveTextContent("was not made by the account factory");
    expect(answer.querySelector("[data-post-quantum]")).toBeNull();
  });

  it("reads the address again while its type is not known, and gives the answer once it is", async () => {
    let reads = 0;
    await open({ address: (a) => reply(addressDetail({ address: a, kind: "contract", quantumSafe: ++reads > 1, accountType: reads > 1 ? "quantum-safe" : null })) });
    const user = await ask(addr(0xa8));
    await user.click(screen.getByRole("button", { name: "Check" }));
    await screen.findByText(/not counted yet/);
    expect(await screen.findByText(/the account factory made it/, {}, { timeout: 8000 })).toBeInTheDocument();
    expect(screen.queryByText(/not counted yet/)).toBeNull();
  }, 12000);

  it("says an address the explorer has not seen is not one, and refuses a text that is no address", async () => {
    await open({ address: () => reply({ error: "Not found." }, 404) });
    const user = await ask("0x12");
    expect(screen.getByRole("button", { name: "Check" })).toBeDisabled();
    expect(screen.getByText("An address is 0x and 40 hex digits.")).toBeInTheDocument();
    await user.clear(screen.getByRole("textbox", { name: "Address to check" }));
    await user.type(screen.getByRole("textbox", { name: "Address to check" }), addr(0x77));
    await user.click(screen.getByRole("button", { name: "Check" }));
    expect(await screen.findByText(/has not seen/)).toHaveTextContent("so the account factory has not made it.");
  });
});

/** Everything a page shows a reader: its text, and its labels, titles, placeholders and alts. */
const shown = () => [document.body.textContent ?? "", ...[...document.body.querySelectorAll("[aria-label],[title],[placeholder],[alt]")].flatMap((e) => ["aria-label", "title", "placeholder", "alt"].map((a) => e.getAttribute(a) ?? ""))].join("\n");
const SLH_FRAME = { accounts: { count: 1, items: [{ account: addr(0xc1), scheme: "SLH-DSA-SHA2-128s" as const, block: 22, txHash: hash(0xf4) }] }, transactions: { count: 4 } };

describe("the Quantum accounts page with SLH-DSA", () => {
  it("lists a 0x7715 sender among the frame accounts with its scheme, in tiles and a table that say post-quantum frame accounts and never ML-DSA of it", async () => {
    await open({ quantum: { precompiles: [...mlDsaAt(V1, T), ...slhDsaAt(SLH, T)], frames: SLH_FRAME } });
    const tiles = await screen.findByRole("group", { name: "Frame accounts" });
    expect(tiles).toHaveTextContent("Post-quantum frame accounts1senders of a frame transaction with a post-quantum proof");
    expect(tiles).toHaveTextContent("Post-quantum frame transactions4that succeeded");
    expect(tiles).not.toHaveTextContent("ML-DSA");
    const table = screen.getByRole("table", { name: "Newest post-quantum frame accounts" });
    expect(within(table).getAllByRole("row")[1]).toHaveTextContent("SLH-DSA-SHA2-128s");
    expect(table).not.toHaveTextContent("ML-DSA");
    expect(screen.getByRole("group", { name: "Accounts" })).toHaveTextContent("made by the account factory: 2 · post-quantum frame accounts: 1");
    expect(document.querySelector(".pq-def")).toHaveTextContent("or a post-quantum frame account (the sender of a frame transaction that a post-quantum proof frame signed)");
    expect(document.querySelector(".pq-def")).not.toHaveTextContent("ML-DSA frame");
    expect(shown()).not.toMatch(/ML-DSA frame|ML-DSA proof/);
  });

  it("has a status row for each SLH-DSA precompile the server returns, with its address, gas and start, and a link to its row", async () => {
    await open({ quantum: { precompiles: [...mlDsaAt(V1, T), ...slhDsaAt(SLH, T)] } });
    const table = await statusTable();
    for (const [name, address, gas] of [["SLH-DSA-SHA2-128s", "0x15", "1,000"], ["SLH-DSA-SHA2-192s", "0x16", "2,000"], ["SLH-DSA-SHA2-256s", "0x17", "3,000"]] as const) {
      const row = rowOf(table, `${name} precompile ${address}`);
      expect(row).toHaveTextContent(`Checks an ${name} signature: ${gas} gas + 6 per 32-byte word of the message.`);
      expect(row).toHaveTextContent("Live since 01 Jan 1970, 00:01:40 UTC. This price since 01 Jan 1970, 00:01:40 UTC.");
      expect(row).toHaveTextContent("Yes");
      expect(within(row).getByRole("link", { name: address })).toHaveAttribute("href", `/contracts?view=precompiles#0x${"0".repeat(38)}${address.slice(2)}`);
    }
    expect(rowOf(table, /ML-DSA-87 precompile/)).toHaveTextContent("56,743 gas");
    expect(document.getElementById(screen.getByRole("button", { name: "About What is post-quantum on Ostia" }).getAttribute("aria-describedby")!)).toHaveTextContent("rests on post-quantum cryptography: hash-based proofs and post-quantum signature schemes.");
  });

  it("names no SLH-DSA, no 0x7715 and no FIPS 205 anywhere on the page when the server returns ML-DSA rows and ML-DSA frame accounts only", async () => {
    await open();
    await statusTable();
    await screen.findByRole("table", { name: "Newest post-quantum frame accounts" });
    expect(shown()).not.toMatch(/SLH|7715|FIPS 205/);
    expect(shown()).toContain("ML-DSA-87");
  });

  it("names the scheme of a frame account, a proof or a precompile only from what the server returns: an SLH-DSA frame account and no SLH-DSA row, and the reverse, put no scheme in a fixed sentence", async () => {
    await open({ quantum: { frames: SLH_FRAME } });
    await screen.findByRole("table", { name: "Newest post-quantum frame accounts" });
    expect(shown()).not.toMatch(/ML-DSA frame|ML-DSA proof|0x7713|0x7714/);
    cleanup();
    await open({ quantum: { precompiles: slhDsaAt(SLH, T), frames: { accounts: { count: 0, items: [] }, transactions: { count: 0 } } } });
    const table = await statusTable();
    expect(within(table).queryByRole("rowheader", { name: /ML-DSA-\d\d precompile/ })).toBeNull();
    expect(shown()).not.toMatch(/ML-DSA-(44|87)|0x7713|0x7714/);
  });
});

describe("the home page's summary", () => {
  it("gives the accounts, the ML-DSA-signed operations with the last 24 hours, and the share of all transactions, and links the page", async () => {
    await open({}, "/");
    const card = within(await screen.findByRole("region", { name: "Quantum accounts" }));
    expect(card.getByText("Quantum accounts", { selector: "dt" }).nextElementSibling).toHaveTextContent("3");
    expect(card.getByText("Standard accounts").nextElementSibling).toHaveTextContent("6");
    expect(card.getByText("Quantum account share").nextElementSibling).toHaveTextContent("33.3% · of both together");
    expect(card.getByText("ML-DSA-signed operations").nextElementSibling).toHaveTextContent("3 · 2 in 24 h");
    expect(card.getByText("Share of all transactions").nextElementSibling).toHaveTextContent("0.25%");
    expect(card.getByRole("link", { name: "Details" })).toHaveAttribute("href", "/quantum-safe");
  });

  it("is not on the page, and asks nothing, where the server has no Quantum Safe page", async () => {
    const calls = await open({ on: false }, "/");
    await screen.findByRole("region", { name: "Chain status" });
    expect(screen.queryByRole("region", { name: "Quantum accounts" })).toBeNull();
    expect(calls.some((c) => c.startsWith("/api/quantum"))).toBe(false);
  });

  it("is not on the page where the answer cannot be read", async () => {
    await open({ answer: () => reply({ error: "no" }, 404) }, "/");
    await screen.findByRole("region", { name: "Chain status" });
    expect(screen.queryByRole("region", { name: "Quantum accounts" })).toBeNull();
  });
});
