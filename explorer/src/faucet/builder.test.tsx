// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { BuilderGrant, builderStartPath, builderWords, formatDays, readBuilderResult } from "./builder.tsx";
import { FaucetPage } from "./FaucetPage.tsx";
import type { ChallengeResult, FaucetClient, FaucetInfo, Ticket, TicketResult } from "./faucet-client.ts";

const assign = vi.fn();
afterEach(() => { cleanup(); delete (window as { ethereum?: unknown }).ethereum; vi.unstubAllGlobals(); assign.mockReset(); });
beforeEach(() => { vi.stubGlobal("location", { assign, origin: "http://localhost" }); });

const ONE = "1000000000000000000", HUNDRED = (100n * 10n ** 18n).toString();
const FAUCET = "0xcd56aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaac6b3";
const ADDRESS = "0x5A04de5c5ebd085f5e3b3ec791ab5cdc8e2b56f0";
const TICKET = "ab".repeat(12);
const MESSAGE = "Claim test coin from the faucet\nAddress: " + ADDRESS.toLowerCase() + "\nKind: regular\nChain ID: 770101\nNonce: abc&def=1";
const SIGNATURE = "0x" + "5e".repeat(65);

/** The visitor's wallet (EIP-1193), showing the account to the site when `account` is given, and signing what it is asked to. */
function wallet(account: string | null = ADDRESS.toLowerCase(), sign: () => Promise<unknown> = async () => SIGNATURE) {
  const request = vi.fn(async ({ method }: { method: string; params?: unknown[] }) => {
    if (method === "eth_accounts") return account ? [account] : [];
    if (method === "eth_chainId") return "0x" + (770101).toString(16);
    if (method === "personal_sign") return sign();
    throw new Error(`the fake wallet was asked for ${method}`);
  });
  (window as { ethereum?: unknown }).ethereum = { request, on: vi.fn(), removeListener: vi.fn() };
  return request;
}
const coin = { symbol: "tROME", decimals: 18 };
const builder = { on: true, amount: HUNDRED, perAccountSeconds: 604800, minAccountAgeDays: 30, maxPerDay: 200 };
const info = (over: Partial<FaucetInfo> = {}): FaucetInfo => ({ on: true, address: FAUCET, balance: "999997000000000000000000", amount: ONE, perAddressSeconds: 86400, perIpSeconds: 600, maxPerHour: 5000, queue: 0, captcha: null, builder, ...over });
const view = (over: Partial<Ticket> = {}): TicketResult => ({ kind: "ticket", ticket: { ticket: TICKET, status: "queued", position: 1, to: ADDRESS.toLowerCase(), amount: HUNDRED, hash: null, state: null, block: null, reason: null, ...over } });

function client(i: FaucetInfo = info(), tickets: TicketResult[] = [view()]) {
  return {
    info: vi.fn(async () => i),
    challenge: vi.fn(async (_address: string): Promise<ChallengeResult> => ({ kind: "message", message: MESSAGE })),
    claim: vi.fn(async () => ({ kind: "problem", message: "no" }) as never),
    ticket: vi.fn(async (_id: string) => tickets[0]!),
  } satisfies FaucetClient;
}
function open(c: FaucetClient, at = "/faucet") {
  render(<MemoryRouter initialEntries={[at]}><FaucetPage client={c} coin={coin} pollMs={15} /></MemoryRouter>);
}

describe("the offer", () => {
  it("is 'Building on Ostia? Get 100 tROME.' and a Sign in with GitHub button with GitHub's mark, on for a connected wallet", () => {
    render(<BuilderGrant info={info()} client={client()} account={ADDRESS.toLowerCase()} coin={coin} />);
    expect(document.querySelector(".builder-grant")).toHaveTextContent("Building on Ostia? Get 100 tROME.");
    const button = screen.getByRole("button", { name: "Sign in with GitHub" });
    expect(button).toBeEnabled();
    expect(button).toHaveClass("gh-btn");
    const mark = button.querySelector("svg.gh-mark");
    expect(mark).not.toBeNull();
    expect(mark).toHaveAttribute("aria-hidden", "true");
    expect(mark!.querySelector("path")!.getAttribute("d")).toMatch(/^M8 0c4\.42 0 8 3\.58 8 8/);
    expect(button.querySelector("img")).toBeNull();
    expect(screen.queryByRole("link")).toBeNull();
    expect(screen.queryByText("Connect your wallet first.")).toBeNull();
  });

  it("is nothing when it is off, absent, or the info is not read yet", () => {
    for (const i of [info({ builder: { ...builder, on: false } }), info({ builder: undefined }), info({ builder: { ...builder, amount: null } }), null]) {
      const { container } = render(<BuilderGrant info={i} client={client()} account={ADDRESS} coin={coin} />);
      expect(container).toBeEmptyDOMElement();
    }
  });

  it("waits for a wallet: the button is off until one is connected, and it says so", () => {
    const { unmount } = render(<BuilderGrant info={info()} client={client()} account={null} coin={coin} />);
    const off = screen.getByRole("button", { name: "Sign in with GitHub" });
    expect(off).toBeDisabled();
    expect(off.querySelector("svg.gh-mark")).not.toBeNull();
    expect(off).toHaveAccessibleDescription("Connect your wallet first.");
    expect(document.querySelector(".builder-grant")).toHaveTextContent("Connect your wallet first.");
    unmount();
  });

  it("asks the wallet to sign the faucet's message for the account when pressed, and sends the browser to the start path with the message and the signature", async () => {
    const user = userEvent.setup();
    const request = wallet();
    const c = client();
    render(<BuilderGrant info={info()} client={c} account={ADDRESS.toLowerCase()} coin={coin} />);
    await user.click(screen.getByRole("button", { name: "Sign in with GitHub" }));
    await waitFor(() => expect(assign).toHaveBeenCalledOnce());
    expect(c.challenge).toHaveBeenCalledExactlyOnceWith(ADDRESS.toLowerCase());
    expect(request).toHaveBeenCalledWith({ method: "personal_sign", params: ["0x" + Buffer.from(MESSAGE, "utf8").toString("hex"), ADDRESS.toLowerCase()] });
    expect(assign).toHaveBeenCalledWith(builderStartPath(MESSAGE, SIGNATURE));
    // The message holds characters that end a query's value; they are encoded, and the path reads back as the same two values.
    const back = new URL(builderStartPath(MESSAGE, SIGNATURE), "https://x");
    expect(back.pathname).toBe("/api/faucet/github/start");
    expect(back.searchParams.get("message")).toBe(MESSAGE);
    expect(back.searchParams.get("signature")).toBe(SIGNATURE);
  });

  it("goes nowhere, and says why, when the visitor declines to sign, when the faucet gives no message, and when there is no wallet", async () => {
    const user = userEvent.setup();
    wallet(ADDRESS.toLowerCase(), async () => { throw Object.assign(new Error("no"), { code: 4001 }); });
    render(<BuilderGrant info={info()} client={client()} account={ADDRESS.toLowerCase()} coin={coin} />);
    await user.click(screen.getByRole("button", { name: "Sign in with GitHub" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("You declined it in your wallet.");
    expect(screen.getByRole("button", { name: "Sign in with GitHub" })).toBeEnabled();
    cleanup();
    const c = client();
    c.challenge.mockResolvedValueOnce({ kind: "problem", message: "The faucet is off." });
    render(<BuilderGrant info={info()} client={c} account={ADDRESS.toLowerCase()} coin={coin} />);
    await user.click(screen.getByRole("button", { name: "Sign in with GitHub" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("The faucet is off.");
    cleanup();
    delete (window as { ethereum?: unknown }).ethereum;
    render(<BuilderGrant info={info()} client={client()} account={ADDRESS.toLowerCase()} coin={coin} />);
    await user.click(screen.getByRole("button", { name: "Sign in with GitHub" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("No wallet was found in this browser.");
    expect(assign).not.toHaveBeenCalled();
  });

  it("is on the Faucet page under the regular wallet's form, off until a wallet is connected, and gone when the grant is off", async () => {
    const user = userEvent.setup();
    wallet(null);
    open(client());
    expect(await screen.findByText(/Building on Ostia\?/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Sign in with GitHub" })).toBeDisabled();
    expect(screen.getByText("Connect your wallet first.")).toBeInTheDocument();
    cleanup();
    wallet();
    open(client());
    await waitFor(() => expect(screen.getByRole("button", { name: "Sign in with GitHub" })).toBeEnabled());
    await user.click(screen.getByRole("button", { name: "Sign in with GitHub" }));
    await waitFor(() => expect(assign).toHaveBeenCalledWith(builderStartPath(MESSAGE, SIGNATURE)));
    cleanup();
    open(client(info({ builder: { ...builder, on: false } })));
    await screen.findByRole("heading", { name: "Regular wallet" });
    expect(screen.queryByText(/Building on Ostia\?/)).toBeNull();
  });

  it("names the Sign in with GitHub button when the network is blocked, and that button starts a signed sign-in for the connected wallet", async () => {
    const user = userEvent.setup();
    wallet();
    const c = client();
    const words = 'The faucet is not available from your network. Builders can get tROME with the "Sign in with GitHub" button on this page.';
    c.claim.mockResolvedValueOnce({ kind: "blocked", message: words } as never);
    open(c);
    await waitFor(() => expect(screen.getByRole("button", { name: /Request/ })).toBeEnabled());
    await user.click(screen.getByRole("button", { name: /Request/ }));
    expect(await screen.findByRole("alert")).toHaveTextContent(words);
    expect(screen.queryByRole("link", { name: /Builders can get/ })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Sign in with GitHub" }));
    await waitFor(() => expect(assign).toHaveBeenCalledWith(builderStartPath(MESSAGE, SIGNATURE)));
  });

  it("says the grant's rule among the limits, only when it is on", async () => {
    open(client());
    const limits = (await screen.findByRole("heading", { name: "The limits, in plain words" })).closest("section")!;
    expect(limits).toHaveTextContent("With your wallet connected and a GitHub sign-in, an account at least 30 days old gets 100 tROME once every 7 days, for each account and for each address, and at most 200 a day for everyone together.");
    expect(limits).toHaveTextContent("kept as a hash, never by name");
    cleanup();
    open(client(info({ builder: undefined })));
    const plain = (await screen.findByRole("heading", { name: "The limits, in plain words" })).closest("section")!;
    expect(plain).not.toHaveTextContent("GitHub");
  });
});

describe("the page after GitHub sends the person back", () => {
  it("follows a queued grant like a request: the card says the builder amount and the address, and the browser's address is cleaned of the result", async () => {
    const replace = vi.spyOn(window.history, "replaceState");
    open(client(), `/faucet?builder=queued&ticket=${TICKET}`);
    expect(await screen.findByText("Signed in. Your builder grant of 100 tROME is queued.")).toBeInTheDocument();
    const card = (await screen.findByRole("region", { name: "Your request" }));
    await waitFor(() => expect(card).toHaveTextContent("100 tROME to 0x5a04…56f0"));
    expect(card).toHaveTextContent(`ticket ${TICKET}`);
    expect(replace).toHaveBeenCalledWith(null, "", "/faucet");
  });

  it.each([
    ["young&days=30", "That GitHub account is less than 30 days old, so it does not get a builder grant. The regular wallet claim above needs no GitHub account."],
    ["signature", "The sign-in needs your wallet's signature first, so nothing was sent. Connect your wallet on this page, then press Sign in with GitHub."],
    ["account&wait=86400", "This GitHub account was given a builder grant in the last 7 days. Try again in 24 h."],
    ["account&wait=604100", "This GitHub account was given a builder grant in the last 7 days. Try again in 7 days."],
    ["address&wait=3600", "This address was given a builder grant in the last 7 days. Try again in 1 h."],
    ["day", "Today's builder grants are all given out. Try again tomorrow."],
    ["ip&wait=600", "This connection asked for coins a moment ago. Try again in 10 min."],
    ["hour&wait=30", "The faucet has given out all it gives in an hour. Try again in 30 s."],
    ["queue", "The faucet's line is full, so this was turned away, not lost: nothing was taken from you. Try again later."],
    ["empty", "The faucet is empty right now, so nothing was sent."],
    ["state", "That sign-in ran out or was already used, so nothing was sent. Start it again."],
    ["denied", "You did not allow the sign-in on GitHub, so nothing was sent."],
    ["github", "GitHub could not be read just now, so nothing was sent. Try again in a moment."],
    ["busy&wait=5", "Many people are signing in at this moment. Try again in 5 s."],
    ["bad", "That is not an address. An address is 0x and 40 hex digits."],
    ["off", "The builder grant is off on this explorer."],
    ["origin", "That sign-in was started from another site, so nothing was sent. To get a builder grant, start it from this page."],
    ["problem", "The sign-in did not finish, and nothing was taken from you. Try again in a moment."],
  ])("says %s in plain words", async (query, words) => {
    open(client(), `/faucet?builder=${query}`);
    const alert = await screen.findByText(new RegExp(words.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")));
    expect(alert.closest(".alert")).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Your request" })).toBeNull();
  });

  it("shows nothing for a result it does not know, or a ticket that is not one", async () => {
    open(client(), `/faucet?builder=<script>&ticket=zz`);
    await screen.findByRole("heading", { name: "Regular wallet" });
    expect(document.querySelector(".alert")).toBeNull();
    cleanup();
    open(client(), "/faucet?builder=queued&ticket=nonsense");
    await screen.findByText("Signed in. Your builder grant of 100 tROME is queued.");
    expect(screen.queryByRole("region", { name: "Your request" })).toBeNull();
  });

  it("puts the words in the page as text, never as markup", async () => {
    open(client(), "/faucet?builder=young&days=9999");
    const text = await screen.findByText(/less than 9999 days old/);
    expect(within(text.closest(".alert") as HTMLElement).queryByRole("link")).toBeNull();
  });
});

describe("reading the result", () => {
  it("takes only the codes it knows, a 24-digit ticket, and whole numbers", () => {
    expect(readBuilderResult("?builder=queued&ticket=" + TICKET)).toEqual({ code: "queued", ticket: TICKET, wait: null, days: null });
    expect(readBuilderResult("?builder=account&wait=90&days=3")).toEqual({ code: "account", ticket: null, wait: 90, days: 3 });
    expect(readBuilderResult("?builder=account&wait=-1&days=x")).toEqual({ code: "account", ticket: null, wait: null, days: null });
    expect(readBuilderResult("?builder=nope")).toBeNull();
    expect(readBuilderResult("")).toBeNull();
  });

  it("words a period in days when it is whole days", () => {
    expect(formatDays(604800)).toBe("7 days");
    expect(formatDays(86400)).toBe("1 day");
    expect(formatDays(7200)).toBe("2 hours");
  });

  it("words the waits without the builder's settings too (the page has not read them yet)", () => {
    expect(builderWords({ code: "account", ticket: null, wait: null, days: null }, null, coin).text).toBe("This GitHub account was given a builder grant in the last few days. Try again later.");
  });
});
