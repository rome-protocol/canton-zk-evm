// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { act, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { FaucetPage } from "./FaucetPage.tsx";
import type { ChallengeResult, CoinResult, FaucetClient, FaucetInfo, RecentSend, Ticket, TicketResult, TxTimes } from "./faucet-client.ts";

afterEach(() => { cleanup(); delete (window as { ethereum?: unknown }).ethereum; });
beforeEach(() => { wallet(); });

const ONE = "1000000000000000000";
const FAUCET = "0xcd56aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaac6b3";
const ADDRESS = "0x5a04de5c5ebd085f5e3b3ec791ab5cdc8e2b56f0";
const HASH = "0x59c5" + "0".repeat(56) + "48f7";
const info = (over: Partial<FaucetInfo> = {}): FaucetInfo => ({ on: true, address: FAUCET, balance: "999997000000000000000000", amount: ONE, perAddressSeconds: 86400, perIpSeconds: 600, maxPerHour: 5000, queue: 0, captcha: null, ...over });
const queued: CoinResult = { kind: "queued", ticket: "t1", position: 3, to: ADDRESS, amount: ONE };
const view = (over: Partial<Ticket> = {}): TicketResult => ({ kind: "ticket", ticket: { ticket: "t1", status: "queued", position: 3, to: ADDRESS, amount: ONE, hash: null, state: null, block: null, reason: null, ...over } });
const FAST = 15;
const MESSAGE = "Claim test coin from the faucet\nAddress: " + ADDRESS + "\nKind: regular\nChain ID: 770101";
const SIGNATURE = "0x" + "5e".repeat(65);

/** The wallet in the visitor's browser (EIP-1193): it already shows the account to the site (as a wallet does after a reload) when `account` is given, and signs what it is asked to. */
function wallet(account: string | null = ADDRESS, over: { sign?: () => Promise<unknown> } = {}) {
  const request = vi.fn(async ({ method }: { method: string; params?: unknown[] }) => {
    if (method === "eth_accounts") return account ? [account] : [];
    if (method === "eth_requestAccounts") return [ADDRESS];
    if (method === "eth_chainId") return "0x" + (770101).toString(16);
    if (method === "personal_sign") return over.sign ? over.sign() : SIGNATURE;
    throw new Error(`the fake wallet was asked for ${method}`);
  });
  (window as { ethereum?: unknown }).ethereum = { request, on: vi.fn(), removeListener: vi.fn() };
  return request;
}

/** A client that answers from what the test gives it. `request` may be a promise the test settles later. */
function fake(over: { info?: FaucetInfo | Error; request?: CoinResult | Promise<CoinResult>; tickets?: TicketResult[] } = {}) {
  const steps = [...(over.tickets ?? [view()])];
  const client = {
    ticket: vi.fn(async (_id: string): Promise<TicketResult> => (steps.length > 1 ? steps.shift()! : steps[0]!)),
    info: vi.fn(async () => { const i = over.info ?? info(); if (i instanceof Error) throw i; return i; }),
    challenge: vi.fn(async (_address: string): Promise<ChallengeResult> => ({ kind: "message", message: MESSAGE })),
    claim: vi.fn(async (_message: string, _signature: string, _token?: string, _pass?: string) => over.request ?? queued),
  } satisfies FaucetClient;
  return client;
}

async function open(client: FaucetClient, coin: { symbol: string; decimals: number } = { symbol: "tROME", decimals: 18 }) {
  const user = userEvent.setup();
  render(<MemoryRouter><FaucetPage client={client} coin={coin} pollMs={FAST} /></MemoryRouter>);
  return user;
}
/** The visitor's wallet is connected, so the page shows the account and the button: pressing it signs and claims. */
const ask = async (user: ReturnType<typeof userEvent.setup>) => {
  await user.click(await screen.findByRole("button", { name: /Request/ }));
};
const loaded = () => screen.findByRole("heading", { name: "Regular wallet" });

describe("the form", () => {
  it("says the regular wallet's amount in its section with no wallet connected, with no wallet in the browser, and with one connected", async () => {
    wallet(null);
    await open(fake());
    expect((await loaded()).closest("section")).toHaveTextContent("A regular wallet gets 1 tROME.");
    expect(screen.getByRole("button", { name: "Connect wallet" })).toBeInTheDocument();
    cleanup();
    delete (window as { ethereum?: unknown }).ethereum;
    await open(fake());
    expect((await loaded()).closest("section")).toHaveTextContent("A regular wallet gets 1 tROME.");
    cleanup();
    wallet();
    await open(fake());
    await screen.findByRole("button", { name: "Request 1 tROME" });
    expect((await loaded()).closest("section")).toHaveTextContent("A regular wallet gets 1 tROME.");
  });

  it("shows what the faucet gives and how often, with the limits in plain words", async () => {
    await open(fake());
    expect(await screen.findByRole("heading", { level: 1, name: "Faucet" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Get test tROME" })).toBeInTheDocument();
    expect(screen.getByText("tROME is this chain's test coin. It has no value.")).toBeInTheDocument();
    expect(document.querySelector(".lead")).toHaveTextContent("The faucet sends 1 tROME to an address you show is yours, once a day.");
    expect(screen.queryByLabelText("Your address")).not.toBeInTheDocument();
    expect(await screen.findByRole("button", { name: "Request 1 tROME" })).toBeEnabled();
    expect(screen.getByText("Blocks are made only while the chain's builder runs.")).toBeInTheDocument();
    const limits = screen.getByRole("heading", { name: "The limits, in plain words" }).closest("section")!;
    expect(limits).toHaveTextContent("Each request sends 1 tROME.");
    expect(limits).toHaveTextContent("One request per address every 24 hours.");
    expect(limits).toHaveTextContent("One request per network address every 10 minutes.");
    expect(limits).toHaveTextContent("Your wallet signs a message that names the address, once for each request. It shows the address is yours, costs nothing and sends no transaction.");
    expect(limits).toHaveTextContent("At most 5,000 requests an hour for everyone together.");
    expect(limits).toHaveTextContent("The coins count only when the block holding them is final on Canton");
  });

  it("adds one line about a Quantum Safe account when the faucet gives it another amount, and none when that is absent or off", async () => {
    const five = "5000000000000000000";
    const line = "A Quantum Safe account gets 5 tROME instead, once it is made (its first send makes it), and claims on the Swap's Quantum Safe page. The other limits are the same.";
    const limitsOf = () => screen.getByRole("heading", { name: "The limits, in plain words" }).closest("section")!;
    await open(fake({ info: info({ quantum: { on: true, amount: five } }) }));
    await screen.findByRole("heading", { level: 1, name: "Faucet" });
    expect(limitsOf()).toHaveTextContent(line);
    expect(limitsOf()).toHaveTextContent("Each request sends 1 tROME.");
    cleanup();
    await open(fake({ info: info({ quantum: { on: false, amount: five } }) }));
    await screen.findByRole("heading", { level: 1, name: "Faucet" });
    expect(limitsOf()).not.toHaveTextContent("Quantum Safe");
    cleanup();
    await open(fake());
    await screen.findByRole("heading", { level: 1, name: "Faucet" });
    expect(limitsOf()).not.toHaveTextContent("Quantum Safe");
  });

  it("says once, with no day, when the faucet gives each address its coins once", async () => {
    await open(fake({ info: info({ oncePerAddress: true, swapUrl: "https://swap.example/" }) }));
    await screen.findByRole("heading", { level: 1, name: "Faucet" });
    expect(document.querySelector(".lead")).toHaveTextContent("The faucet sends 1 tROME to an address you show is yours, once.");
    expect(document.querySelector(".lead")).not.toHaveTextContent("once a day");
    const limits = screen.getByRole("heading", { name: "The limits, in plain words" }).closest("section")!;
    expect(limits).toHaveTextContent("One request per address, ever.");
    expect(limits).not.toHaveTextContent("every 24 hours");
  });

  it("names the chain under the title when it is given", async () => {
    render(<MemoryRouter><FaucetPage client={fake()} coin={{ symbol: "tROME", decimals: 18 }} chain={{ name: "Ostia DevNet", id: 770101 }} pollMs={FAST} /></MemoryRouter>);
    expect(await screen.findByText("Ostia DevNet · chain 770101")).toBeInTheDocument();
  });

  it("says the faucet's facts as the server serves them, and says where a number is not served", async () => {
    await open(fake({ info: info({ balanceBlock: 21, queue: 0, beingProven: 1, sentToday: 1005, finalToday: 1004 }) }));
    const card = (await screen.findByRole("heading", { name: "The faucet" })).closest("section")!;
    const link = within(card).getByRole("link", { name: "0xcd56…c6b3" });
    expect(link).toHaveAttribute("href", `/address/${FAUCET}`);
    expect(card).toHaveTextContent("Balance999,997 tROME · as of block 21");
    expect(card).toHaveTextContent("Queue now0 waiting · 1 being proven");
    expect(card).toHaveTextContent("Sent today1,005 · all final but 1");
  });

  it("does not make up a number the server does not serve", async () => {
    await open(fake({ info: info({ sentToday: null, finalToday: null, beingProven: null, balanceBlock: null }) }));
    const card = (await screen.findByRole("heading", { name: "The faucet" })).closest("section")!;
    expect(card).toHaveTextContent("as of the newest block, which may not be final");
    expect(card).toHaveTextContent("being proven: not counted");
    expect(card).toHaveTextContent("Sent todaynot counted");
  });

  it("says all final when every payout of the day is final", async () => {
    await open(fake({ info: info({ sentToday: 12, finalToday: 12 }) }));
    expect((await screen.findByRole("heading", { name: "The faucet" })).closest("section")).toHaveTextContent("12 · all final");
  });

  it("says what a plain transfer costs: the base fee and the tip, times 21,000 gas, and nothing when the base fee is not read", async () => {
    const client = { ...fake(), baseFee: vi.fn(async () => "50000000000") };
    render(<MemoryRouter><FaucetPage client={client} coin={{ symbol: "tROME", decimals: 18 }} tip="50000000000" pollMs={FAST} /></MemoryRouter>);
    // (50 gwei + 50 gwei) x 21,000 = 0.0021 tROME; the base fee alone would be 0.001.
    expect(await screen.findByText("At today's fees a plain transfer costs about 0.0021 tROME.")).toBeInTheDocument();
    cleanup();
    await open({ ...fake(), baseFee: vi.fn(async () => null) });
    await loaded();
    expect(document.body).not.toHaveTextContent("costs about");
    cleanup();
    // With no tip given (a server that does not say it), the fee is the base fee's.
    await open({ ...fake(), baseFee: vi.fn(async () => "50000000000") });
    expect(await screen.findByText("At today's fees a plain transfer costs about 0.001 tROME.")).toBeInTheDocument();
  });

  it("says what a transfer to a Quantum Safe account costs, with the gas the explorer estimated, and leaves the number out when it has none", async () => {
    const five = "5000000000000000000";
    const withTip = (i: FaucetInfo) => <MemoryRouter><FaucetPage client={{ ...fake({ info: i }), baseFee: vi.fn(async () => "50000000000") }} coin={{ symbol: "tROME", decimals: 18 }} tip="50000000000" pollMs={FAST} /></MemoryRouter>;
    render(withTip(info({ quantum: { on: true, amount: five, url: "https://swap.example/quantum-safe", transferGas: "30000" } })));
    // (50 gwei + 50 gwei) x 30,000 = 0.003 tROME, and the plain line is still 21,000 gas's.
    expect(await screen.findByText("At today's fees a transfer to a Quantum Safe account costs about 0.003 tROME.")).toBeInTheDocument();
    expect(screen.getByText("At today's fees a plain transfer costs about 0.0021 tROME.")).toBeInTheDocument();
    cleanup();
    render(withTip(info({ quantum: { on: true, amount: five, url: "https://swap.example/quantum-safe", transferGas: null } })));
    await screen.findByText("At today's fees a plain transfer costs about 0.0021 tROME.");
    expect(document.body).not.toHaveTextContent("a transfer to a Quantum Safe account costs");
  });

  it("says it is looking while the faucet's information is on its way", async () => {
    const client = fake();
    client.info.mockReturnValue(new Promise(() => {}));
    await open(client);
    expect(screen.getByText("Looking up the faucet…")).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Regular wallet" })).not.toBeInTheDocument();
  });

  it("follows the coin's name and amount from the server, not from fixed text", async () => {
    await open(fake({ info: info({ amount: "500000000000000000", perAddressSeconds: 3600 }) }), { symbol: "TST", decimals: 18 });
    expect(await screen.findByRole("button", { name: "Request 0.5 TST" })).toBeInTheDocument();
    expect(document.querySelector(".lead")).toHaveTextContent("sends 0.5 TST to an address you show is yours, once every 1 hour.");
    expect(screen.getByRole("heading", { name: "The limits, in plain words" }).closest("section")).toHaveTextContent("One request per address every 1 hour.");
  });

  it("explains itself when the faucet's information cannot be read", async () => {
    await open(fake({ info: new Error("The explorer cannot read the chain.") }));
    expect(await screen.findByRole("alert")).toHaveTextContent("The explorer cannot read the chain.");
    expect(screen.queryByRole("heading", { name: "Regular wallet" })).not.toBeInTheDocument();
  });
});

describe("the two ways to ask", () => {
  const five = "5000000000000000000";
  const quantum = { on: true, amount: five, url: "https://swap.example/quantum-safe", transferGas: "21202" };
  const section = (name: string) => screen.getByRole("heading", { name }).closest("section")!;

  it("are two sections with their own titles: a regular wallet with the faucet's amount, and a Quantum Safe account with its own amount and a link to the Swap's page", async () => {
    await open(fake({ info: info({ quantum }) }));
    await loaded();
    const headings = screen.getAllByRole("heading", { level: 3 }).map((h) => h.textContent);
    expect(headings).toEqual(["Regular wallet", "Quantum Safe account"]);
    expect(await within(section("Regular wallet")).findByRole("button", { name: "Request 1 tROME" })).toBeEnabled();
    expect(section("Regular wallet")).toHaveTextContent("Connect a wallet such as MetaMask. It signs a message that names your address, which shows the address is yours. Signing costs nothing and sends no transaction.");
    const q = section("Quantum Safe account");
    expect(q).toHaveTextContent("A Quantum Safe account gets 5 tROME.");
    expect(q).toHaveTextContent("Its claim is made on the Swap's Quantum Safe page, where the account's key is: the account signs the faucet's message there with its own post-quantum key.");
    expect(q).toHaveTextContent("The account must be made already. Its first send makes it, so fund that first send with coins from a regular wallet.");
    expect(within(q).getByRole("link", { name: "Open the Quantum Safe page" })).toHaveAttribute("href", "https://swap.example/quantum-safe");
    expect(within(q).queryByRole("button")).toBeNull();
  });

  it("has no Quantum Safe section when the faucet gives no quantum amount or it is off, and no typed address field in either case", async () => {
    for (const q of [undefined, { ...quantum, on: false }]) {
      await open(fake({ info: info(q ? { quantum: q } : {}) }));
      await loaded();
      expect(screen.queryByRole("heading", { name: "Quantum Safe account" })).toBeNull();
      expect(screen.queryByRole("textbox")).toBeNull();
      cleanup();
    }
  });

  it("leaves the link out when the explorer gives none, and still says where the claim is made", async () => {
    await open(fake({ info: info({ quantum: { ...quantum, url: null } }) }));
    await loaded();
    expect(section("Quantum Safe account")).toHaveTextContent("Its claim is made on the Swap's Quantum Safe page");
    expect(within(section("Quantum Safe account")).queryByRole("link")).toBeNull();
  });
});

describe("the wallet", () => {
  it("is asked to connect, with a button, when it is in the browser and shows no account yet, and the form is there once it is connected", async () => {
    const request = wallet(null);
    const user = await open(fake());
    await loaded();
    expect(screen.queryByRole("button", { name: /Request/ })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Connect wallet" }));
    expect(await screen.findByRole("button", { name: "Request 1 tROME" })).toBeEnabled();
    expect(screen.getByText("Connected:").closest("p")).toHaveTextContent("Connected: 0x5a04…56f0");
    expect(request).toHaveBeenCalledWith({ method: "eth_requestAccounts" });
  });

  it("says no wallet was found, with no button to connect, when the browser has none", async () => {
    delete (window as { ethereum?: unknown }).ethereum;
    await open(fake());
    await loaded();
    expect(document.body).toHaveTextContent("No wallet was found in this browser.");
    expect(screen.queryByRole("button", { name: "Connect wallet" })).toBeNull();
    expect(screen.queryByRole("button", { name: /Request/ })).toBeNull();
  });

  it("shows the wallet's own words when it refuses to connect", async () => {
    const request = wallet(null);
    request.mockImplementation(async ({ method }: { method: string }) => { if (method === "eth_requestAccounts") throw Object.assign(new Error("no"), { code: 4001 }); return []; });
    const user = await open(fake());
    await loaded();
    await user.click(screen.getByRole("button", { name: "Connect wallet" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("You declined it in your wallet.");
  });

  it("signs the message the faucet made for the connected account with personal_sign, as hex, and claims with that signature", async () => {
    const request = wallet();
    const client = fake();
    const user = await open(client);
    await ask(user);
    await screen.findByRole("status");
    const hex = "0x" + Buffer.from(MESSAGE, "utf8").toString("hex");
    expect(request).toHaveBeenCalledWith({ method: "personal_sign", params: [hex, ADDRESS] });
    expect(client.claim).toHaveBeenCalledExactlyOnceWith(MESSAGE, SIGNATURE, undefined);
  });
});

describe("a wallet that does not sign", () => {
  it("shows that it did not sign and sends no claim when the wallet answers personal_sign with something other than a signature", async () => {
    wallet(ADDRESS, { sign: async () => null });
    const client = fake();
    const user = await open(client);
    await ask(user);
    expect(await screen.findByRole("alert")).toHaveTextContent("The wallet did not sign.");
    expect(client.claim).not.toHaveBeenCalled();
  });
});

describe("when the faucet is off", () => {
  it("says so and offers no form", async () => {
    await open(fake({ info: info({ on: false, address: null, balance: null }) }));
    const alert = await screen.findByText("The faucet is off.");
    expect(alert.closest(".alert")).toHaveTextContent("It runs only when the explorer is given the faucet's key.");
    expect(screen.queryByRole("heading", { name: "Regular wallet" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Request/ })).not.toBeInTheDocument();
    expect(screen.queryByText(/holds/)).not.toBeInTheDocument();
  });
});

describe("a request that is taken", () => {
  it("sends the address typed, and says the request is taken and where it stands in line", async () => {
    const client = fake();
    const user = await open(client);
    await ask(user);
    expect(client.challenge).toHaveBeenCalledExactlyOnceWith(ADDRESS);
    expect(client.claim).toHaveBeenCalledExactlyOnceWith(MESSAGE, SIGNATURE, undefined);
    expect(await screen.findByRole("status")).toHaveTextContent("You are number 3 in line.");
  });

  it("follows the request, in plain words, from the line to final on Canton, with a link to the transaction", async () => {
    // The test moves the ticket by hand, so no state is gone before it is looked at.
    let now: TicketResult = view({ position: 1 });
    const client = fake();
    client.ticket.mockImplementation(async () => now);
    const user = await open(client);
    await ask(user);
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("No one is ahead of you."));
    now = view({ status: "sent", position: null, hash: HASH, state: "pending" });
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("is in the pool, waiting for the next block."));
    expect(screen.getByText("Pending")).toHaveClass("chip-waiting");
    expect(screen.queryByText("Waiting")).not.toBeInTheDocument();
    expect(within(screen.getByRole("status")).getByRole("link", { name: "0x59c5…48f7" })).toHaveAttribute("href", `/tx/${HASH}`);
    expect(screen.queryByText(/tROME is final on Canton/)).not.toBeInTheDocument();
    now = view({ status: "sent", position: null, hash: HASH, state: "proving" });
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("It is not final until Canton has committed it."));
    now = view({ status: "final", position: null, hash: HASH, state: null, block: 42 });
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("1 tROME is final on Canton in block 42."));
    expect(screen.getByRole("status")).toHaveTextContent("Proven in block 42");
  });

  it("never says final while the explorer says sent, however long it is asked", async () => {
    const client = fake({ tickets: [view({ status: "sent", position: null, hash: HASH, state: "proving" })] });
    const user = await open(client);
    await ask(user);
    await waitFor(() => expect(client.ticket.mock.calls.length).toBeGreaterThan(4));
    expect(screen.queryByText(/tROME is final on Canton/)).not.toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent("It is not final until Canton has committed it.");
  });

  it("says so, and never failed or final, when the explorer stopped following a transfer that the chain may still take", async () => {
    const user = await open(fake({ tickets: [view({ status: "sent", position: null, hash: HASH, state: "dropped" })] }));
    await ask(user);
    const note = await screen.findByText("Sent, not followed");
    expect(note.closest("[role=status]")).toHaveTextContent("The explorer stopped following it, and the chain may still take it.");
    expect(screen.queryByText(/tROME is final on Canton/)).not.toBeInTheDocument();
    expect(screen.queryByText(/were not sent/)).not.toBeInTheDocument();
  });

  it("stops asking once the request is final", async () => {
    const client = fake({ tickets: [view({ status: "final", position: null, hash: HASH, block: 7 })] });
    const user = await open(client);
    await ask(user);
    await screen.findByText(/tROME is final on Canton/);
    const calls = client.ticket.mock.calls.length;
    await new Promise((ok) => setTimeout(ok, FAST * 6));
    expect(client.ticket.mock.calls.length).toBe(calls);
    await waitFor(() => expect(client.info).toHaveBeenCalledTimes(2)); // the balance moved: read again
  });

  it("says a failed request was not sent, with the reason, and lets the address ask again", async () => {
    const user = await open(fake({ tickets: [view({ status: "failed", position: null, reason: "The transfer was replaced." })] }));
    await ask(user);
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("Not sent"));
    const steps = screen.getByRole("status");
    expect(steps).toHaveTextContent("The transfer was replaced. Nothing was taken from you, and you may ask again.");
    expect(screen.queryByText(/tROME is final on Canton/)).not.toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("button", { name: /Request/ })).toBeEnabled());
  });

  it("says so, and keeps asking, when the explorer cannot be reached while it follows a request", async () => {
    let now: TicketResult = { kind: "unreachable" };
    const client = fake();
    client.ticket.mockImplementation(async () => now);
    const user = await open(client);
    await ask(user);
    await screen.findByText(/The explorer cannot be reached just now\. This page keeps asking\./);
    now = view({ status: "final", position: null, hash: HASH, block: 9 });
    await screen.findByText(/tROME is final on Canton/);
    expect(screen.queryByText(/This page keeps asking/)).not.toBeInTheDocument();
  });

  it("says the explorer no longer knows a request it has no ticket for, and stops asking", async () => {
    const client = fake({ tickets: [{ kind: "unknown" }] });
    const user = await open(client);
    await ask(user);
    expect(await screen.findByText("The explorer no longer knows this request.")).toBeInTheDocument();
    expect(client.ticket).toHaveBeenCalledOnce();
  });

  it("does not offer the same address again until the wallet's account is changed", async () => {
    const user = await open(fake());
    await ask(user);
    await screen.findByRole("status");
    expect(screen.getByRole("button", { name: /Request/ })).toBeDisabled();
    const changed = (window as unknown as { ethereum: { on: ReturnType<typeof vi.fn> } }).ethereum.on.mock.calls.find(([event]) => event === "accountsChanged")![1] as (a: string[]) => void;
    act(() => changed(["0x" + "6b".repeat(20)]));
    expect(screen.getByRole("button", { name: /Request/ })).toBeEnabled();
  });

  it("copies the whole transaction hash", async () => {
    const user = await open(fake({ tickets: [view({ status: "sent", position: null, hash: HASH, state: "pending" })] }));
    const write = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue();
    await ask(user);
    await user.click(await screen.findByRole("button", { name: "Copy transaction hash" }));
    expect(write).toHaveBeenCalledWith(HASH);
  });

  it("sends from the keyboard too", async () => {
    const client = fake();
    const user = await open(client);
    (await screen.findByRole("button", { name: /Request/ })).focus();
    await user.keyboard("{Enter}");
    expect(client.claim).toHaveBeenCalledOnce();
  });
});

describe("a request on its way", () => {
  it("holds the button, with its own words, until the answer comes", async () => {
    let finish!: (r: CoinResult) => void;
    const client = fake({ request: new Promise<CoinResult>((ok) => { finish = ok; }) });
    const user = await open(client);
    await ask(user);
    const button = screen.getByRole("button", { name: "Sending…" });
    expect(button).toBeDisabled();
    await user.click(button);
    expect(client.claim).toHaveBeenCalledOnce();
    finish(queued);
    expect(await screen.findByRole("status")).toHaveTextContent("You are number 3 in line.");
  });
});

describe("the human check", () => {
  const captcha = { siteKey: "site-key-1", scriptUrl: "https://check.example/api.js", widgetClass: "human-check", action: "faucet" };

  it("is not on the page when the faucet does not ask for it", async () => {
    await open(fake());
    await loaded();
    expect(document.querySelector(".human-check")).toBeNull();
  });

  it("loads the faucet's script once, puts its widget in the form with the faucet's key, and sends the token it produced", async () => {
    const client = fake({ info: info({ captcha }) });
    const user = await open(client);
    await loaded();
    // The page runs the script in an effect, which can come a moment after the form is on the screen.
    await waitFor(() => expect(document.querySelectorAll(`script[src="${captcha.scriptUrl}"]`)).toHaveLength(1));
    const widget = document.querySelector(".human-check")!;
    expect(widget).toHaveAttribute("data-sitekey", "site-key-1");
    expect(widget).toHaveAttribute("data-action", "faucet");
    const field = Object.assign(document.createElement("input"), { name: "some-response", value: "token-9" });
    widget.appendChild(field);
    await ask(user);
    expect(client.claim).toHaveBeenCalledExactlyOnceWith(MESSAGE, SIGNATURE, "token-9");
  });

  it("draws the widget again when the page is left and come back to, and after a request has used the token", async () => {
    const client = fake({ info: info({ captcha }) });
    const first = render(<MemoryRouter><FaucetPage client={client} coin={{ symbol: "tROME", decimals: 18 }} pollMs={FAST} /></MemoryRouter>);
    await loaded();
    const scripts = () => Array.from(document.scripts).filter((s) => s.getAttribute("src") === captcha.scriptUrl);
    await waitFor(() => expect(scripts()).toHaveLength(1));
    const firstScript = scripts()[0];
    const firstWidget = document.querySelector(".human-check");
    // Leaving the page and coming back runs the script again, into the new form.
    first.unmount();
    const user = await open(client);
    await loaded();
    // The script is run again in an effect after the form is drawn, so the new script is waited for, not read at once.
    await waitFor(() => { expect(scripts()).toHaveLength(1); expect(scripts()[0]).not.toBe(firstScript); });
    // A request uses up the token: the widget is a new one, and the script runs again to draw it.
    const before = scripts()[0], widget = document.querySelector(".human-check");
    expect(widget).not.toBe(firstWidget);
    await ask(user);
    await screen.findByRole("status");
    expect(document.querySelector(".human-check")).not.toBe(widget);
    await waitFor(() => { expect(scripts()).toHaveLength(1); expect(scripts()[0]).not.toBe(before); });
  });

  it("shows the faucet's words when the check is not passed", async () => {
    const user = await open(fake({ info: info({ captcha }), request: { kind: "captcha", message: "Complete the human check first." } }));
    await ask(user);
    expect(await screen.findByRole("alert")).toHaveTextContent("Complete the human check first.");
  });
});

describe("the page pass", () => {
  const captcha = { siteKey: "site-key-1", scriptUrl: "https://check.example/api.js", widgetClass: "human-check", action: "faucet" };
  const widgetData = () => document.querySelector(".human-check")?.getAttribute("data-cdata") ?? null;
  const token = (value: string) => { document.querySelector(".human-check")!.appendChild(Object.assign(document.createElement("input"), { name: "some-response", value })); };

  it("is given to the widget as its cData, and sent with the claim", async () => {
    const client = fake({ info: info({ captcha, pagePass: "visit-1" }) });
    const user = await open(client);
    await loaded();
    expect(widgetData()).toBe("visit-1");
    token("token-9");
    await ask(user);
    expect(client.claim).toHaveBeenCalledExactlyOnceWith(MESSAGE, SIGNATURE, "token-9", "visit-1");
  });

  it("is not on the widget, and not sent, when the faucet gives none", async () => {
    const client = fake({ info: info({ captcha }) });
    const user = await open(client);
    await loaded();
    expect(widgetData()).toBeNull();
    token("token-9");
    await ask(user);
    expect(client.claim).toHaveBeenCalledExactlyOnceWith(MESSAGE, SIGNATURE, "token-9");
  });

  it("is read again after a claim, whatever the answer, and the widget is drawn again with the new one", async () => {
    const client = fake({ info: info({ captcha, pagePass: "visit-1" }), request: { kind: "captcha", message: "Open the faucet page and try again." } });
    client.info.mockResolvedValueOnce(info({ captcha, pagePass: "visit-1" })).mockResolvedValueOnce(info({ captcha, pagePass: "visit-2" }));
    const user = await open(client);
    await loaded();
    expect(widgetData()).toBe("visit-1");
    token("token-1");
    await ask(user);
    expect(await screen.findByRole("alert")).toHaveTextContent("Open the faucet page and try again.");
    await waitFor(() => expect(widgetData()).toBe("visit-2"));
    token("token-2");
    await user.click(screen.getByRole("button", { name: /Request/ }));
    await waitFor(() => expect(client.claim).toHaveBeenLastCalledWith(MESSAGE, SIGNATURE, "token-2", "visit-2"));
  });

  it("is not changed by the page's own reading of the faucet when a request ends, because the widget keeps the one it was drawn with", async () => {
    const client = fake({ info: info({ captcha, pagePass: "visit-1" }), tickets: [view({ status: "final", position: null, hash: HASH, block: 7 })] });
    client.info.mockResolvedValueOnce(info({ captcha, pagePass: "visit-1" })).mockResolvedValueOnce(info({ captcha, pagePass: "visit-2" })).mockResolvedValue(info({ captcha, pagePass: "visit-3" }));
    const user = await open(client);
    await loaded();
    token("token-1");
    await ask(user);
    await waitFor(() => expect(client.info.mock.calls.length).toBeGreaterThanOrEqual(3));
    // The second reading is the new pass after the claim; the third (the request ended) must not replace it.
    await waitFor(() => expect(widgetData()).toBe("visit-2"));
  });
});

describe("the faucet turns a request away", () => {
  it("says an address has had its coin, and for how long to wait", async () => {
    const message = "This address was given coins in the last 24 hours. Try again later.";
    const user = await open(fake({ request: { kind: "limit", which: "address", waitSeconds: 23 * 3600 + 41 * 60, message } }));
    await ask(user);
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(`${message} Try again in 23 h 41 min.`);
    expect(screen.getByRole("button", { name: /Request/ })).toBeEnabled();
  });

  it("shows a once refusal with the Swap link and no try-again time, and lets the button back at once", async () => {
    const message = "This address already got its tROME from the faucet. Get more on the Swap.";
    const user = await open(fake({ request: { kind: "once", message, swapUrl: "https://swap.example/" } }));
    await ask(user);
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(message);
    expect(alert).not.toHaveTextContent(/try again/i);
    expect(within(alert).getByRole("link", { name: /Swap/ })).toHaveAttribute("href", "https://swap.example/");
    expect(screen.getByRole("button", { name: /Request/ })).toBeEnabled();
  });

  it("shows a once refusal without a link when no Swap address is given", async () => {
    const message = "This address already got its tROME from the faucet. Get more on the Swap.";
    const user = await open(fake({ request: { kind: "once", message, swapUrl: null } }));
    await ask(user);
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(message);
    expect(within(alert).queryByRole("link")).toBeNull();
  });

  it("says a blocked network has no faucet, in the answer's words and with no link", async () => {
    const message = "The faucet is not available from your network. Builders can get tROME with the \"Sign in with GitHub\" button on this page.";
    const user = await open(fake({ request: { kind: "blocked", message } }));
    await ask(user);
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(message);
    expect(alert).not.toHaveTextContent(/try again/i);
    expect(within(alert).queryByRole("link")).toBeNull();
    expect(screen.getByRole("button", { name: /Request/ })).toBeEnabled();
  });

  it("names DB-IP, with a link, only when a limit by network is on", async () => {
    await open(fake({ info: info({ networkLimits: true }) }));
    expect(await screen.findByRole("link", { name: /IP Geolocation by DB-IP/ })).toHaveAttribute("href", "https://db-ip.com");
    cleanup();
    await open(fake({ info: info({ networkLimits: false }) }));
    await loaded();
    expect(screen.queryByText(/DB-IP/)).toBeNull();
  });

  it("does not make up a wait the answer did not give", async () => {
    const user = await open(fake({ request: { kind: "limit", which: "ip", waitSeconds: null, message: "This connection asked for coins in the last 10 minutes." } }));
    await ask(user);
    expect(await screen.findByRole("alert")).toHaveTextContent("This connection asked for coins in the last 10 minutes. Try again later.");
  });

  it("says the line is full, turned away not lost, and lets the button back when the wait is over", async () => {
    const user = await open(fake({ request: { kind: "full", waitSeconds: 1, message: "The faucet's line is full, so this request was turned away, not lost." } }));
    await ask(user);
    expect(await screen.findByRole("alert")).toHaveTextContent("The faucet's line is full, so this request was turned away, not lost. Try again in 1 s.");
    expect(screen.getByRole("button", { name: /Request/ })).toBeDisabled();
    await waitFor(() => expect(screen.getByRole("button", { name: /Request/ })).toBeEnabled(), { timeout: 2500 });
  });
});

describe("a request that fails", () => {
  it("claims nothing, and says so in the wallet's words, when the visitor declines to sign", async () => {
    wallet(ADDRESS, { sign: async () => { throw Object.assign(new Error("User rejected the request."), { code: 4001 }); } });
    const client = fake();
    const user = await open(client);
    await ask(user);
    expect(await screen.findByRole("alert")).toHaveTextContent("You declined it in your wallet.");
    expect(client.claim).not.toHaveBeenCalled();
  });

  it("claims nothing, and shows the faucet's words, when the faucet gives no message to sign", async () => {
    const client = fake();
    client.challenge.mockResolvedValueOnce({ kind: "problem", message: "The faucet is off." });
    const user = await open(client);
    await ask(user);
    expect(await screen.findByRole("alert")).toHaveTextContent("The faucet is off.");
    expect(client.claim).not.toHaveBeenCalled();
  });

  it("shows the server's own words for an empty faucet or an unreachable chain", async () => {
    const user = await open(fake({ request: { kind: "problem", message: "The faucet is empty." } }));
    await ask(user);
    expect(await screen.findByRole("alert")).toHaveTextContent("The faucet is empty.");
  });

  it("clears the last answer when a new request starts", async () => {
    const client = fake();
    client.claim.mockResolvedValueOnce({ kind: "problem", message: "The faucet is empty." });
    const user = await open(client);
    await ask(user);
    await screen.findByRole("alert");
    await user.click(screen.getByRole("button", { name: /Request/ }));
    expect(await screen.findByRole("status")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });
});

const send = (n: number, over: Partial<RecentSend> = {}): RecentSend => ({ hash: `0x${String(n).padStart(2, "0")}${"a".repeat(60)}${"b".repeat(2)}`, to: `0x${String(n).padStart(2, "0")}${"c".repeat(38)}`, block: 20 - n, timestamp: Math.floor(Date.now() / 1000) - 60 * n, ...over });
const withRecent = (rows: RecentSend[] | null) => ({ ...fake(), recent: vi.fn(async (_faucet: string, _limit: number) => rows) });

describe("recent sends", () => {
  it("lists the faucet's final payouts with the block and how long ago, and asks for the faucet's own address", async () => {
    const client = withRecent([send(1), send(2)]);
    await open(client);
    const card = (await screen.findByRole("heading", { name: "Recent sends" })).closest("section")!;
    await waitFor(() => expect(within(card).getAllByRole("row")).toHaveLength(3));
    expect(client.recent).toHaveBeenCalledWith(FAUCET, 6);
    const first = within(card).getAllByRole("row")[1]!;
    expect(first).toHaveTextContent("1 min ago");
    expect(within(first).getByRole("link", { name: "19" })).toHaveAttribute("href", "/block/19");
    expect(first).toHaveTextContent("Final");
    expect(card).toHaveTextContent("Final payouts only");
  });

  it("says so when there is no payout, and when the payouts cannot be read", async () => {
    await open(withRecent([]));
    expect(await screen.findByText("No final payout yet.")).toBeInTheDocument();
    cleanup();
    await open(withRecent(null));
    expect(await screen.findByText("The faucet's payouts cannot be read just now.")).toBeInTheDocument();
  });

  it("shows the request being followed, not final, above the final ones, and never as final", async () => {
    const client = { ...withRecent([send(1)]), ticket: vi.fn(async (): Promise<TicketResult> => view({ status: "sent", position: null, hash: HASH, state: "proving", block: 22 })) };
    const user = await open(client);
    await ask(user);
    const card = (await screen.findByRole("heading", { name: "Recent sends" })).closest("section")!;
    await waitFor(() => expect(within(card).getAllByRole("row")).toHaveLength(3));
    const mine = within(card).getAllByRole("row")[1]!;
    expect(mine).toHaveTextContent("0x59c5…48f7");
    expect(mine).toHaveTextContent("Being proven");
    expect(mine).not.toHaveTextContent("Final");
  });

  it("does not list the same transaction twice", async () => {
    const client = { ...withRecent([send(1, { hash: HASH })]), ticket: vi.fn(async (): Promise<TicketResult> => view({ status: "sent", position: null, hash: HASH, state: "pending" })) };
    const user = await open(client);
    await ask(user);
    const card = (await screen.findByRole("heading", { name: "Recent sends" })).closest("section")!;
    await waitFor(() => expect(within(card).getAllByRole("row")).toHaveLength(2));
  });

  it("says the faucet has nothing to list when it is off", async () => {
    await open({ ...fake({ info: info({ on: false, address: null, balance: null }) }), recent: vi.fn(async () => [send(1)]) });
    expect(await screen.findByText("The faucet is off, so it has sent nothing from this explorer.")).toBeInTheDocument();
  });
});

describe("your request", () => {
  it("shows the four steps, the ticket and the amount, and when this address may ask again", async () => {
    const user = await open(fake());
    await ask(user);
    const card = (await screen.findByRole("region", { name: "Your request" }));
    expect(card).toHaveTextContent("ticket t1 · 1 tROME to 0x5a04…56f0");
    expect(within(card).getAllByRole("listitem").map((li) => li.querySelector("b")?.textContent)).toEqual(["Queued", "Sent", "Being proven", "Final on Canton"]);
    expect(card).toHaveTextContent("This card updates by itself.");
    expect(screen.getByText(/Taken\. You can ask again for this address after \d+ \w+, \d\d:\d\d UTC\./)).toBeInTheDocument();
  });

  it("marks only the steps the explorer has confirmed", async () => {
    const client = fake({ tickets: [view({ status: "sent", position: null, hash: HASH, state: "proving", block: 22 })] });
    const user = await open(client);
    await ask(user);
    await waitFor(() => expect(screen.getByText("Being proven in block 22")).toBeInTheDocument());
    const items = within(screen.getByRole("status")).getAllByRole("listitem");
    expect(items.map((li) => li.className)).toEqual(["step step-done", "step step-done", "step step-active", "step step-todo"]);
  });

  it("cuts a very long reason from the server", async () => {
    const user = await open(fake({ tickets: [view({ status: "failed", position: null, reason: "x".repeat(5000) })] }));
    await ask(user);
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("Not sent"));
    expect(screen.getByRole("status").textContent!.length).toBeLessThan(1200);
  });
});

describe("the times of a request", () => {
  const times = (over: Partial<TxTimes> = {}): TxTimes => ({ nonce: 1004, acceptedAt: "2026-10-23T17:57:31.428Z", proofStartedAt: "2026-10-23T17:57:31.832Z", finalAt: null, ...over });
  const withTimes = (t: Ticket["status"], state: string | null, tx: TxTimes | null, usual: { lowMs: number; highMs: number } | null = { lowMs: 7000, highMs: 7700 }, over: Partial<Ticket> = {}, commitMs: number | null = 600) => {
    const client = fake({ tickets: [view({ status: t, position: null, hash: HASH, state, block: 22, ...over })] });
    return Object.assign(client, { txTimes: vi.fn(async (_h: string) => tx), usualProof: vi.fn(async () => usual), usualCommitMs: vi.fn(async () => commitMs) });
  };
  const step = (name: string) => within(screen.getByRole("status")).getAllByRole("listitem").find((li) => li.querySelector("b")?.textContent?.startsWith(name))!;

  it("puts the pool time and the nonce on Sent, and the proof's start on Being proven", async () => {
    const user = await open(withTimes("sent", "proving", times()));
    await ask(user);
    await waitFor(() => expect(step("Sent")).toHaveTextContent("17:57:31.428"));
    expect(step("Sent")).toHaveTextContent("nonce 1004");
    expect(step("Being proven")).toHaveTextContent("17:57:31.832");
    expect(step("Final on Canton")).not.toHaveTextContent("17:57:31");
  });

  it("says how long a proof usually takes, with a bar drawn from when the proof began, while it is being proven", async () => {
    const started = new Date(Date.now() - 4200).toISOString();
    const user = await open(withTimes("sent", "proving", times({ proofStartedAt: started })));
    await ask(user);
    await waitFor(() => expect(step("Being proven")).toHaveTextContent("A proof usually takes 7.0–7.7 s"));
    expect(step("Being proven")).toHaveTextContent(/\d\.\d s so far/);
    const bar = within(step("Being proven")).getByRole("progressbar");
    expect(Number(bar.getAttribute("aria-valuenow"))).toBeGreaterThan(40);
    expect(Number(bar.getAttribute("aria-valuenow"))).toBeLessThanOrEqual(100);
    expect(step("Final on Canton")).toHaveTextContent(/about \d\d:\d\d:\d\d/);
  });

  it("puts on Final on Canton the proof's start, plus the usual proof, plus the usual Canton commit, and says the commit clause", async () => {
    const user = await open(withTimes("sent", "proving", times({ proofStartedAt: "2026-10-23T17:57:31.000Z" }), { lowMs: 7000, highMs: 8000 }, {}, 5400));
    await ask(user);
    await waitFor(() => expect(step("Being proven")).toHaveTextContent("Then Canton commits in about 5.4 s."));
    // 17:57:31 + 7.5 s + 5.4 s = 17:57:43.9, drawn to the second
    expect(step("Final on Canton")).toHaveTextContent("about 17:57:43");
  });

  it("shows no 'about' time and no commit clause when the usual Canton commit is not known, and none when the usual proof is not known", async () => {
    let user = await open(withTimes("sent", "proving", times(), { lowMs: 7000, highMs: 7700 }, {}, null));
    await ask(user);
    await waitFor(() => expect(step("Being proven")).toHaveTextContent("A proof usually takes 7.0–7.7 s"));
    expect(step("Being proven")).not.toHaveTextContent("Canton commits in about");
    expect(screen.queryByText(/about \d\d:/)).not.toBeInTheDocument();
    cleanup();
    user = await open(withTimes("sent", "proving", times(), null, {}, 600));
    await ask(user);
    await waitFor(() => expect(step("Being proven")).toHaveTextContent("Then Canton commits in about 0.6 s."));
    expect(screen.queryByText(/about \d\d:/)).not.toBeInTheDocument();
  });

  it("shows no usual time, no bar and no 'about' when too few blocks have a proof time", async () => {
    const user = await open(withTimes("sent", "proving", times(), null));
    await ask(user);
    await waitFor(() => expect(step("Sent")).toHaveTextContent("nonce 1004"));
    expect(screen.queryByText(/usually takes/)).not.toBeInTheDocument();
    expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
    expect(screen.queryByText(/about \d\d:/)).not.toBeInTheDocument();
  });

  it("shows no time and no nonce where the transaction route does not serve them", async () => {
    const user = await open(withTimes("sent", "pending", times({ nonce: null, acceptedAt: null, proofStartedAt: null })));
    await ask(user);
    await waitFor(() => expect(step("Sent")).toHaveTextContent("is in the pool"));
    expect(step("Sent")).not.toHaveTextContent("nonce");
    for (const name of ["Queued", "Sent", "Being proven", "Final on Canton"]) expect(step(name)).not.toHaveTextContent(/\d\d:\d\d:\d\d/);
    expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
  });

  it("keeps the steps as they are when the transaction cannot be read at all", async () => {
    const user = await open(withTimes("sent", "proving", null));
    await ask(user);
    await waitFor(() => expect(screen.getByText("Being proven in block 22")).toBeInTheDocument());
    expect(screen.queryByText(/nonce/)).not.toBeInTheDocument();
  });

  it("puts the final time on Final on Canton as a fact, not 'about', and no bar", async () => {
    const user = await open(withTimes("final", null, times({ finalAt: "2026-10-23T17:57:39.101Z" })));
    await ask(user);
    await waitFor(() => expect(step("Final on Canton")).toHaveTextContent("17:57:39.101"));
    expect(step("Final on Canton")).not.toHaveTextContent("about");
    expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
  });

  it("does not ask for times before the transfer has a hash", async () => {
    const client = withTimes("queued", null, times(), undefined, { hash: null });
    const user = await open(client);
    await ask(user);
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("Queued"));
    expect(client.txTimes).not.toHaveBeenCalled();
  });
});
