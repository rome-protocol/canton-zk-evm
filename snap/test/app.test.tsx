import { entropyToMnemonic } from "@scure/bip39";
import { wordlist } from "@scure/bip39/wordlists/english.js";
import { getAddress, type Address, type Hex } from "viem";
import { privateKeyToAddress, generatePrivateKey } from "viem/accounts";
import { beforeEach, describe, expect, it } from "vitest";
import { accountAddress, keyFromSeed, seedFromHex, seedToPhrase } from "../src/account.ts";
import { App, pickPositions, type Deps, type Screen, type UserInput } from "../src/app.tsx";
import { CHAIN_ID, READ_TAG, TOKENS, WAIT } from "../src/config.ts";
import { makeRpc, providerFetch } from "../src/rpc.ts";
import type { SnapState } from "../src/state.ts";
import { makeChain } from "../src/chain.ts";
import { createFakeChain, type FakeChain } from "./fake-chain.ts";
import { allText, assertInterface, find, hasButton, named } from "./helpers.ts";

const TROME = 10n ** 18n;
const CC = TOKENS.find((t) => t.symbol === "CC")!;
const RECIPIENT = "0x2222222222222222222222222222222222222222";

interface Harness {
  app: App; fake: FakeChain; state: SnapState; screens: Screen[]; dialogs: string[]; alerts: string[]; notices: string[];
  approve: boolean; beforeConfirm: (() => void) | null; confirmHold: Promise<void> | null; clock: { t: number };
  /** MetaMask deletes the home interface when a dialog opens over it. */
  homeDeleted: boolean;
  /** What the person does in the send dialog once it is shown: press Approve (then Done), press Reject, or close it by hand. */
  person: "approve" | "reject" | "close";
  /** The latest screen of the send dialog, and the one the person was shown first. */
  lastDialog: Screen | null;
  /** Runs when the dialog shows a screen (the progress of a send). */
  onDialogUpdate: ((s: Screen, id: string) => Promise<void> | void) | null;
  /** The dialog cannot be opened at all (a MetaMask that has no such dialog). */
  noDialog: boolean;
  /** The dialog is closed by the person while the send runs. */
  closeDuringSend: boolean;
  confirms: number;
  click(name: string): Promise<Screen | null>;
  submit(form: string, value: Record<string, unknown>): Promise<Screen | null>;
  account(): Promise<Address>; gas(): Address;
}

let dialogCounter = 0;
function harness(): Harness {
  const fake = createFakeChain();
  const clock = { t: 1_000_000 };
  const h = { fake, state: {} as SnapState, screens: [] as Screen[], dialogs: [] as string[], alerts: [] as string[], notices: [] as string[], approve: true, beforeConfirm: null as (() => void) | null, confirmHold: null as Promise<void> | null, clock,
    homeDeleted: false, person: "approve", lastDialog: null, onDialogUpdate: null, noDialog: false, closeDuringSend: false, confirms: 0 } as Harness;
  let n = 0;
  const rpc = makeRpc({ request: ({ method, params }) => fake.request(method, params) });
  const alive = new Map<string, () => void>();
  const deps: Deps = {
    store: { load: async () => structuredClone(h.state), save: async (s) => { h.state = structuredClone(s); } },
    rpc, chain: makeChain({ fetch: providerFetch(rpc) }),
    // MetaMask's plain confirmation, with its own buttons
    async confirm(content) { assertInterface(content); h.confirms++; h.homeDeleted = true; h.beforeConfirm?.(); h.dialogs.push(allText(content as never)); if (h.confirmHold) await h.confirmHold; return h.approve; },
    async alert(content) { assertInterface(content); h.homeDeleted = true; h.alerts.push(allText(content as never)); },
    dialog: {
      async create(screen) {
        if (h.noDialog) throw new Error("snap_createInterface is not available");
        assertInterface(screen.ui);
        const id = `dialog-${++dialogCounter}`;
        h.lastDialog = screen;
        alive.set(id, () => undefined);
        h.screens.push(screen);
        return id;
      },
      async show(id) {
        h.homeDeleted = true; // the home view unmounts and MetaMask deletes its interface
        h.beforeConfirm?.();
        h.dialogs.push(allText(h.lastDialog!.ui as never));
        const closed = new Promise<void>((r) => { alive.set(id, r); });
        if (h.confirmHold) await h.confirmHold;
        const who = h.person === "approve" && !h.approve ? "reject" : h.person;
        if (who === "approve") {
          const run = h.app.input({ type: "ButtonClickEvent", name: "approve-send" }, id);
          if (h.closeDuringSend) { alive.delete(id); } // the person closes the dialog by hand: its interface is gone
          await run;
          if (alive.has(id)) { const r = alive.get(id)!; alive.delete(id); r(); } // the person presses MetaMask's Close: the dialog resolves and its interface is deleted
          else return;
        } else if (who === "reject") await h.app.input({ type: "ButtonClickEvent", name: "reject-send" }, id);
        else { alive.delete(id); return; }
        await closed;
      },
      async update(id, screen) {
        if (!alive.has(id)) throw new Error(`Interface with id '${id}' not found`);
        assertInterface(screen.ui);
        h.screens.push(screen); h.lastDialog = screen;
        await h.onDialogUpdate?.(screen, id);
      },
      async close(id) { const r = alive.get(id); if (!r) throw new Error(`Interface with id '${id}' not found`); alive.delete(id); r(); },
    },
    async notify(m) { h.notices.push(m); },
    randomBytes: (len) => Uint8Array.from({ length: len }, () => (n = (n * 31 + 7) % 251)),
    newGasKey: () => generatePrivateKey(),
    now: () => clock.t,
    sleep: async (ms) => { clock.t += ms; },
  };
  h.app = new App(deps);
  // every screen the Snap returns must be an interface MetaMask accepts
  // and a screen handed back for the home interface after a dialog opened would be an update of an interface MetaMask deleted
  const checked = async (p: Promise<Screen | null>) => {
    h.homeDeleted = false;
    const s = await p;
    if (s) { assertInterface(s.ui); if (h.homeDeleted) throw new Error("Interface with id 'home' not found"); }
    return s;
  };
  h.click = (name) => checked(h.app.input({ type: "ButtonClickEvent", name }, "home"));
  h.submit = (name, value) => checked(h.app.input({ type: "FormSubmitEvent", name, value }, "home"));
  h.gas = () => privateKeyToAddress(h.state.gasKey!);
  h.account = async () => accountAddress(deps.chain, keyFromSeed(seedFromHex(h.state.seed!)));
  return h;
}

const text = (s: Screen | null) => allText(s!.ui as never);
const wordsOf = (s: Screen | null) => [...text(s).matchAll(/(\d+)\. ([a-z]+)/g)].map((m) => m[2]!);

/** Creates a key the way a person does: show the words, check them. Gives the 24 words. */
async function createKey(h: Harness): Promise<string[]> {
  const shown = await h.click("new-key");
  const words = wordsOf(shown);
  await h.click("words-written");
  const check = await h.click("show-words-again").then(() => h.click("words-written"));
  const positions = find(check!.ui as never, (e) => e.type === "Input").map((e) => Number(String(e.props.name).slice(5)));
  const value = Object.fromEntries(positions.map((p) => [`word-${p}`, words[p - 1]]));
  await h.submit("check-form", value);
  return words;
}

let h: Harness;
beforeEach(() => { h = harness(); });

describe("step 1: the key", () => {
  it("opens on the choice of a new key or the person's own 24 words, with nothing stored", async () => {
    const s = await h.app.home();
    expect(hasButton(s.ui, "new-key")).toBe(true);
    expect(hasButton(s.ui, "have-words")).toBe(true);
    expect(text(s)).toMatch(/Step 1 of 3/);
    expect(text(s)).toMatch(/same 24 words as on the Swap/);
    expect(h.state).toEqual({});
  });

  it("shows 24 numbered words, keeps them only as pending, and asks for 3 of them", async () => {
    const shown = await h.click("new-key");
    expect(wordsOf(shown)).toHaveLength(24);
    expect(text(shown)).toMatch(/Write down your 24 words/);
    expect(h.state.seed).toBeUndefined();
    expect(h.state.pending?.positions).toHaveLength(3);
    const check = await h.click("words-written");
    const fields = find(check!.ui as never, (e) => e.type === "Input");
    expect(fields).toHaveLength(3);
    expect(fields.map((f) => f.props.name)).toEqual(h.state.pending!.positions.map((p) => `word-${p}`));
  });

  it("refuses a wrong word and keeps no key; accepts the right words and then keeps it, with the account on screen", async () => {
    const words = wordsOf(await h.click("new-key"));
    await h.click("words-written");
    const [a, b, c] = h.state.pending!.positions as [number, number, number];
    const bad = await h.submit("check-form", { [`word-${a}`]: words[a - 1], [`word-${b}`]: "wrong", [`word-${c}`]: "" });
    expect(text(bad)).toContain(`That is not word ${b}`);
    expect(text(bad)).toContain(`Type word ${c}`);
    expect(h.state.seed).toBeUndefined();
    const ok = await h.submit("check-form", { [`word-${a}`]: ` ${words[a - 1]!.toUpperCase()} `, [`word-${b}`]: words[b - 1], [`word-${c}`]: words[c - 1] });
    expect(h.state.seed).toBeDefined();
    expect(h.state.pending).toBeUndefined();
    expect(h.state.gasKey).toMatch(/^0x[0-9a-f]{64}$/);
    expect(seedToPhrase(seedFromHex(h.state.seed!)).split(" ")).toEqual(words);
    expect(text(ok)).toMatch(/Your key is kept/);
    expect(text(ok)).toContain(await h.account());
  });

  it("drops a new key whose words were never checked when the home page is opened again", async () => {
    await h.click("new-key");
    expect(h.state.pending).toBeDefined();
    const s = await h.app.home();
    expect(h.state.pending).toBeUndefined();
    expect(hasButton(s.ui, "new-key")).toBe(true);
  });

  it("forgets a new key that was cancelled", async () => {
    await h.click("new-key");
    const s = await h.click("cancel-create");
    expect(h.state.pending).toBeUndefined();
    expect(hasButton(s!.ui, "new-key")).toBe(true);
  });

  it("restores the same account from the same 24 words, on any Snap", async () => {
    const phrase = entropyToMnemonic(new Uint8Array(32).fill(5), wordlist);
    await h.click("have-words");
    const s = await h.submit("import-form", { phrase });
    expect(text(s)).toMatch(/same account as the Swap/);
    const direct = await accountAddress(makeChain({ fetch: providerFetch(makeRpc({ request: ({ method, params }) => h.fake.request(method, params) })) }), keyFromSeed(new Uint8Array(32).fill(5)));
    expect(text(s)).toContain(direct);
    const other = harness();
    await other.submit("import-form", { phrase });
    expect(text(await other.click("refresh"))).toContain(direct);
  });

  it("says plainly when the words are not a valid phrase, and keeps nothing", async () => {
    const bad = await h.submit("import-form", { phrase: "one two three" });
    expect(text(bad)).toMatch(/not 24 words of the list with a good checksum/);
    expect(h.state.seed).toBeUndefined();
    const swapped = entropyToMnemonic(new Uint8Array(32).fill(5), wordlist).split(" ").reverse().join(" ");
    expect(text(await h.submit("import-form", { phrase: swapped }))).toMatch(/good checksum/);
  });

  it("does not overwrite a key it holds with another one", async () => {
    await createKey(h);
    const before = h.state.seed;
    const s = await h.submit("import-form", { phrase: entropyToMnemonic(new Uint8Array(32).fill(9), wordlist) });
    expect(text(s)).toMatch(/already holds another key/);
    expect(h.state.seed).toBe(before);
  });

  it("picks three different places among the 24, in order", () => {
    expect(pickPositions(Uint8Array.from([5, 11, 5, 17, 3]))).toEqual([6, 12, 18]);
    expect(pickPositions(new Uint8Array(0))).toEqual([1, 2, 3]);
  });
});

describe("step 2: the account and its funding", () => {
  it("asks to switch to Ostia on another network, explains how to add it, and works after the switch", async () => {
    await createKey(h);
    h.fake.st.chainId = 1;
    const s = await h.click("refresh");
    expect(text(s)).toMatch(/Switch to Ostia TestNet/);
    expect(text(s)).toMatch(/cannot add a network/i);
    expect(text(s)).toContain(String(CHAIN_ID));
    expect(find(s!.ui as never, (e) => e.type === "Button" && e.props.name === "open-send")[0]!.props.disabled).toBe(true);
    const after = await h.click("switch-network");
    expect(h.fake.st.calls.some((c) => c.method === "wallet_switchEthereumChain" && JSON.stringify(c.params) === '[{"chainId":"0xbc035"}]')).toBe(true);
    expect(text(after)).toMatch(/Your quantum account/);
    expect(text(after)).not.toMatch(/Switch to Ostia TestNet/);
  });

  it("says the network is missing when MetaMask has never heard of Ostia", async () => {
    await createKey(h);
    h.fake.st.chainId = 1; h.fake.st.switchResult = 4902;
    const s = await h.click("switch-network");
    expect(text(s)).toMatch(/not in your MetaMask yet/);
    expect(text(s)).toMatch(/add the network by hand/);
  });

  it("shows the account, its balances, its fee deposit, the gas address and exactly what the gas address lacks", async () => {
    await createKey(h);
    const account = await h.account();
    h.fake.fund(account, 25n * TROME / 10n);
    h.fake.setToken(CC.address, account, 5n * 10n ** 10n);
    h.fake.st.deposits.set(account.toLowerCase(), 0n);
    const s = await h.click("refresh");
    const t = text(s);
    expect(t).toContain(account);
    expect(t).toContain(h.gas());
    expect(t).toMatch(/tROME\n2\.5/);
    expect(t).toMatch(/CC\n5/);
    expect(t).toMatch(/Fund the gas address first/);
    expect(t).toMatch(/at least 0\.\d+ tROME more/);
    expect(t).toMatch(/faucet/i);
    expect(t).toMatch(/Step 3 of 3/);
  });

  it("is ready when the gas address holds enough", async () => {
    await createKey(h);
    h.fake.fund(h.gas(), TROME);
    expect(text(await h.click("refresh"))).toMatch(/Ready to send/);
  });

  it("a Refresh right after the gas address was funded shows the funds, though the wallet's provider still answers \"latest\" from an older block", async () => {
    await createKey(h);
    const before = await h.click("refresh");
    expect(text(before)).toMatch(/Fund the gas address first/);
    h.fake.st.staleLatest = new Map(); // the provider's tracker has not seen the new block yet
    h.fake.fund(h.gas(), TROME);
    const after = text(await h.click("refresh"));
    expect(after).toMatch(/Gas address holds\n1 tROME/);
    expect(after).toMatch(/Ready to send/);
    expect(after).not.toMatch(/Fund the gas address first/);
  });

  it("every balance and contract read of the Snap asks for the block the Snap reads, never \"latest\"", async () => {
    await createKey(h);
    h.fake.st.calls.length = 0;
    await h.click("refresh");
    const reads = h.fake.st.calls.filter((c) => c.method === "eth_getBalance" || c.method === "eth_getCode" || c.method === "eth_call");
    expect(reads.length).toBeGreaterThan(5);
    for (const r of reads) expect(r.params[r.params.length - 1], `${r.method} ${JSON.stringify(r.params[0])}`).toBe(READ_TAG);
  });

  it("shows the 24 words again on request, in a window of their own, and changes nothing", async () => {
    const words = await createKey(h);
    const r = await h.click("reveal-words");
    expect(r).toBeNull();
    expect(h.alerts[0]).toContain(`1. ${words[0]}`);
    expect(h.alerts[0]).toContain(`24. ${words[23]}`);
  });

  it("removes the key only after the person approves, and keeps the gas key; the confirmation opens over the home page, so nothing is shown on it afterwards", async () => {
    await createKey(h);
    const gas = h.state.gasKey;
    h.approve = false;
    expect(await h.click("remove-key")).toBeNull();
    expect(h.state.seed).toBeDefined();
    expect(h.notices).toHaveLength(0);
    h.approve = true;
    expect(await h.click("remove-key")).toBeNull();
    expect(h.homeDeleted).toBe(true);
    expect(h.state.seed).toBeUndefined();
    expect(h.state.account).toBeUndefined();
    expect(h.state.gasKey).toBe(gas);
    expect(h.notices).toEqual(["Key removed from this Snap."]);
    expect(h.dialogs[0]).toMatch(/24 words bring it back/);
    // the next home page shows the choice of a key
    expect(hasButton((await h.app.home()).ui, "new-key")).toBe(true);
  });
});

async function open(h: Harness, over: { gas?: bigint; account?: bigint; cc?: bigint } = {}) {
  await createKey(h);
  const account = await h.account();
  h.fake.fund(h.gas(), over.gas ?? TROME);
  h.fake.fund(account, over.account ?? 0n);
  if (over.cc) h.fake.setToken(CC.address, account, over.cc);
  return account;
}
/** Presses Review and send. Gives the screen the person is left with: the home page's (a form error) or the send dialog's latest. */
const send = async (h: Harness, f: Partial<{ asset: string; custom: string; to: string; amount: string }> = {}) => {
  h.lastDialog = null;
  const s = await h.submit("send-form", { asset: "native", custom: "", to: RECIPIENT, amount: "0.1", ...f });
  return s ?? h.lastDialog;
};

describe("step 3: send", () => {
  it("opens a send form with the balances in the choices", async () => {
    await open(h, { account: TROME, cc: 7n * 10n ** 10n });
    const s = await h.click("open-send");
    const t = text(s);
    expect(t).toMatch(/tROME \(1\)/);
    expect(t).toMatch(/CC \(7\)/);
    expect(t).toMatch(/Other ERC-20 token/);
    expect(t).toMatch(/Reject there sends nothing/);
  });

  it("sends nothing at all when the person rejects the confirmation, and signs nothing before it", async () => {
    await open(h, { account: TROME });
    h.approve = false;
    let sentBefore = -1;
    h.beforeConfirm = () => { sentBefore = h.fake.st.sent.length; };
    const r = await h.submit("send-form", { asset: "native", custom: "", to: RECIPIENT, amount: "0.1" });
    expect(r).toBeNull();
    expect(sentBefore).toBe(0);
    expect(h.fake.st.sent).toHaveLength(0);
    expect(h.fake.st.calls.some((c) => c.method === "eth_sendRawTransaction")).toBe(false);
    expect(h.fake.st.calls.some((c) => c.method === "eth_estimateGas" && JSON.stringify(c.params).includes("765e827f"))).toBe(false);
    expect(h.state.last).toBeUndefined();
    expect(h.notices).toHaveLength(0);
    expect(h.screens.map((x) => x.ctx.view)).toEqual(["confirm"]); // the dialog was shown and closed; no progress, no result
    expect(h.dialogs[0]).toMatch(/Reject sends nothing/);
    // and the lock is let go: the next send goes through
    h.approve = true;
    expect(text(await send(h))).toMatch(/Sent/);
  });

  it("opens the confirmation as an interactive dialog with Approve and Reject, and shows the progress and the result in that dialog", async () => {
    await open(h, { account: TROME });
    await send(h);
    const [confirm, ...rest] = h.screens;
    expect(hasButton(confirm!.ui, "approve-send")).toBe(true);
    expect(hasButton(confirm!.ui, "reject-send")).toBe(true);
    expect(rest.map((x) => x.ctx.view)).toEqual(["busy", "busy", "done"]);
    expect(find(rest[rest.length - 1]!.ui as never, (e) => e.type === "Button")).toHaveLength(0); // MetaMask's own Close is the only button
    expect(text(rest[rest.length - 1]!)).toMatch(/Sent/);
  });

  it("MetaMask deletes the home interface when the dialog opens: Approve still sends exactly once, and the request shows nothing on the dead interface", async () => {
    await open(h, { account: TROME });
    const r = await h.submit("send-form", { asset: "native", custom: "", to: RECIPIENT, amount: "0.1" });
    expect(h.homeDeleted).toBe(true);
    expect(r).toBeNull();
    expect(h.fake.sentOfKind("handleOps")).toHaveLength(1);
    expect(h.fake.st.sent).toHaveLength(1);
    expect(h.state.last).toMatchObject({ status: "ok" });
    expect(h.notices[0]).toMatch(/^Sent 0\.1 tROME/);
    // the next home page shows what happened
    expect(text(await h.app.home())).toMatch(/Your last send went through/);
  });

  it("a second press of Approve, and a second send while one runs, do nothing", async () => {
    await open(h, { account: TROME });
    const extra: string[] = [];
    let once = true;
    h.onDialogUpdate = async (_s, id) => {
      if (!once) return;
      once = false;
      await h.app.input({ type: "ButtonClickEvent", name: "approve-send" }, id);
      const again = await h.app.input({ type: "FormSubmitEvent", name: "send-form", value: { asset: "native", custom: "", to: RECIPIENT, amount: "0.1" } }, "home");
      extra.push(text(again));
    };
    expect(text(await send(h))).toMatch(/Sent/);
    expect(extra[0]).toMatch(/A send is already running/);
    expect(h.fake.sentOfKind("handleOps")).toHaveLength(1);
  });

  it("a dialog the person closes while the send runs loses nothing: no update of it can crash the send, and the outcome is saved and notified", async () => {
    await open(h, { account: TROME });
    h.closeDuringSend = true;
    const r = await h.submit("send-form", { asset: "native", custom: "", to: RECIPIENT, amount: "0.1" });
    expect(r).toBeNull();
    expect(h.fake.sentOfKind("handleOps")).toHaveLength(1);
    expect(h.state.last).toMatchObject({ status: "ok" });
    expect(h.notices[0]).toMatch(/^Sent 0\.1 tROME/);
  });

  it("a send that is not sent is saved and notified too, with no transaction to show", async () => {
    await open(h, { account: TROME });
    h.closeDuringSend = true;
    h.beforeConfirm = () => { h.fake.st.chainId = 56; };
    await h.submit("send-form", { asset: "native", custom: "", to: RECIPIENT, amount: "0.1" });
    expect(h.fake.st.sent).toHaveLength(0);
    expect(h.state.last).toMatchObject({ status: "failed" });
    expect(h.state.last?.txHash).toBeUndefined();
    expect(h.notices).toHaveLength(1);
    h.fake.st.chainId = CHAIN_ID;
    const home = await h.app.home();
    expect(text(home)).toMatch(/Your last send failed/);
    expect(text(home)).toMatch(/not on Ostia TestNet/);
  });

  it("when MetaMask cannot open the interactive dialog, a plain confirmation is used and the send runs in the same request, touching no interface", async () => {
    await open(h, { account: TROME });
    h.noDialog = true;
    const r = await h.submit("send-form", { asset: "native", custom: "", to: RECIPIENT, amount: "0.1" });
    expect(r).toBeNull();
    expect(h.confirms).toBe(1);
    expect(h.screens).toHaveLength(0);
    expect(h.fake.sentOfKind("handleOps")).toHaveLength(1);
    expect(h.state.last).toMatchObject({ status: "ok" });
    expect(h.notices[0]).toMatch(/^Sent 0\.1 tROME/);
    expect(text(await h.app.home())).toMatch(/Your last send went through/);
    // and a Reject there sends nothing
    h.approve = false;
    expect(await h.submit("send-form", { asset: "native", custom: "", to: RECIPIENT, amount: "0.1" })).toBeNull();
    expect(h.fake.sentOfKind("handleOps")).toHaveLength(1);
  });

  it("does not send on an Approve for a dialog this run does not know (the Snap was restarted while it stayed open)", async () => {
    await open(h, { account: TROME });
    await expect(h.app.input({ type: "ButtonClickEvent", name: "approve-send" }, "dialog-from-before")).resolves.toBeNull();
    expect(h.fake.st.sent).toHaveLength(0);
  });

  it("shows what a wallet shows before signing: from, to, amount, the fee, the network and the signature", async () => {
    const account = await open(h, { account: TROME });
    h.approve = false;
    await send(h, { amount: "0.25" });
    const d = h.dialogs[0]!;
    expect(d).toContain(account);
    expect(d).toContain(RECIPIENT);
    expect(d).toContain("0.25 tROME");
    expect(d).toMatch(/Network fee up to\n0\.\d+ tROME/);
    expect(d).toMatch(/Ostia TestNet/);
    expect(d).toMatch(/Signature\nML-DSA-65\n/);
    expect(d).toMatch(/quantum-safe ML-DSA-65 key/);
    expect(d).toMatch(/Reject sends nothing/);
    expect(d).toMatch(/signed by the Snap's ordinary gas key/);
  });

  it("sends tROME the account holds: the account pays its own fee, one transaction, the op signed with ML-DSA-65", async () => {
    const account = await open(h, { account: TROME });
    const s = await send(h, { amount: "0.1" });
    expect(h.fake.sentOfKind("depositTo")).toHaveLength(0);
    const [tx] = h.fake.sentOfKind("handleOps");
    expect(h.fake.st.sent).toHaveLength(1);
    expect(tx!.from).toBe(h.gas());
    expect(tx!.to.toLowerCase()).toBe("0x3727f1a34a72c573f3420713197e5df5e2cf19d2");
    expect(h.fake.st.deployed.has(account.toLowerCase())).toBe(true);
    expect(text(s)).toMatch(/Sent/);
    expect(text(s)).toContain(RECIPIENT);
    expect(text(s)).toMatch(/Network fee used\n0\.0955 tROME/);
    expect(text(s)).toMatch(/explorer/);
    expect(h.state.last).toMatchObject({ status: "ok", txHash: tx!.hash });
    expect(h.notices[0]).toMatch(/^Sent 0\.1 tROME/);
    expect(h.screens.map((x) => x.ctx.view)).toContain("busy");
  });

  it("moves the fee into the account's deposit from the gas address first, when the account holds no tROME", async () => {
    await open(h, { account: 0n, cc: 20n * 10n ** 10n });
    const s = await send(h, { asset: CC.address, amount: "1.5" });
    expect(h.dialogs[0]).toMatch(/first moves 0\.\d+ tROME from the gas address into the account's fee deposit/);
    expect(h.fake.st.sent.map((t) => t.kind)).toEqual(["depositTo", "handleOps"]);
    expect(h.fake.sentOfKind("depositTo")[0]!.value).toBeGreaterThan(0n);
    expect(text(s)).toMatch(/1\.5 CC/);
    expect(h.state.last?.status).toBe("ok");
    const { decodeHandleOps } = await import("../src/submit.ts");
    const op = decodeHandleOps(h.fake.sentOfKind("handleOps")[0]!.data).ops[0]!;
    expect(op.callData).toContain("a9059cbb");
    expect(op.callData).toContain(RECIPIENT.slice(2));
  });

  it("does not send an ERC-20 the account does not hold, or more than it holds", async () => {
    await open(h, { cc: 10n ** 10n });
    const s = await send(h, { asset: CC.address, amount: "2" });
    expect(text(s)).toMatch(/The account holds 1 CC/);
    expect(h.fake.st.sent).toHaveLength(0);
    expect(h.dialogs).toHaveLength(0);
  });

  it("sends another ERC-20 by its address, and shows its contract in the confirmation", async () => {
    await open(h, { cc: 5n * 10n ** 10n });
    h.approve = false;
    await send(h, { asset: "other", custom: CC.address, amount: "1" });
    expect(h.dialogs[0]).toContain(getAddress(CC.address));
    expect(h.dialogs[0]).toMatch(/Token contract/);
    h.dialogs.length = 0;
    expect(text(await send(h, { asset: "other", custom: "0x000000000000000000000000000000000000dEaD", amount: "1" }))).toMatch(/not an ERC-20 token/);
    expect(text(await send(h, { asset: "other", custom: "nope" }))).toMatch(/Paste the token's address/);
  });

  it("tells the person what is wrong with the address and the amount, in the fields", async () => {
    await open(h, { account: TROME });
    expect(text(await send(h, { to: "0x123" }))).toMatch(/Paste the address to send to/);
    expect(text(await send(h, { to: "0x0000000000000000000000000000000000000000" }))).toMatch(/zero address/);
    expect(text(await send(h, { amount: "" }))).toMatch(/Enter an amount/);
    expect(text(await send(h, { amount: "abc" }))).toMatch(/must be a number/);
    expect(text(await send(h, { amount: "5" }))).toMatch(/The account holds 1 tROME/);
    expect(text(await send(h, { to: "0x2222222222222222222222222222222222222222".replace(/22/, "2A").slice(0, 42) }))).toMatch(/./);
    expect(h.fake.st.sent).toHaveLength(0);
    // what the person typed stays in the form
    const kept = await send(h, { to: "0x123", amount: "0.5" });
    expect(find(kept!.ui as never, (e) => e.type === "Input" && e.props.name === "amount")[0]!.props.value).toBe("0.5");
  });

  it("does not open the confirmation when the gas address lacks tROME, and says how much and where", async () => {
    await open(h, { gas: 10n ** 16n, account: 0n, cc: 10n ** 10n });
    const s = await send(h, { asset: CC.address, amount: "1" });
    expect(text(s)).toMatch(/Fund the gas address first/);
    expect(text(s)).toContain(h.gas());
    expect(text(s)).toMatch(/at least 0\.\d+ tROME more/);
    expect(h.dialogs).toHaveLength(0);
    expect(h.fake.st.sent).toHaveLength(0);
  });

  it("will not send from another network", async () => {
    await open(h, { account: TROME });
    h.fake.st.chainId = 56;
    const s = await send(h, {});
    expect(text(s)).toMatch(/Switch to Ostia TestNet/);
    expect(h.dialogs).toHaveLength(0);
  });

  it("says the public RPC's send limit in plain words", async () => {
    await open(h, { account: TROME });
    h.fake.st.sendError = { message: "rate limit exceeded", code: -32005 };
    const s = await send(h, {});
    expect(text(s)).toMatch(/60 an hour and 20 at once/);
    expect(find(s!.ui as never, (e) => e.type === "Button")).toHaveLength(0);
  });

  it("does not call a limit met while reading the send limit: a failed read says the network could not be read", async () => {
    await open(h, { account: TROME });
    h.fake.st.estimateError = "429 Too Many Requests: rate limit exceeded";
    const s = await send(h);
    expect(h.fake.st.sent).toHaveLength(0);
    expect(text(s)).toMatch(/The network could not be read/);
    expect(text(s)).toMatch(/Refresh/);
    expect(text(s)).not.toMatch(/60 an hour/);
  });

  it("refuses to send blind when the network says the operation would fail, and keeps the deposit it moved", async () => {
    await open(h, { account: 0n, cc: 10n ** 10n });
    h.fake.st.estimateError = "execution reverted: FailedOp(0, \"AA21 didn't pay prefund\")";
    const s = await send(h, { asset: CC.address, amount: "1" });
    expect(h.fake.sentOfKind("handleOps")).toHaveLength(0);
    expect(text(s)).toMatch(/Not sent/);
    expect(text(s)).toMatch(/tROME in the account/);
  });

  it("names a call that ran and reverted, and keeps the fee honest", async () => {
    await open(h, { account: TROME });
    h.fake.st.opSuccess = false;
    const s = await send(h, {});
    expect(text(s)).toMatch(/The call failed on the chain/);
    expect(h.state.last?.status).toBe("failed");
    expect(h.notices[0]).toMatch(/failed/);
  });

  it("when the network is slow, says it is sent, and the next look settles it", async () => {
    await open(h, { account: TROME });
    h.fake.st.mineAfterPolls = 10_000;
    const before = h.clock.t;
    const s = await send(h, {});
    expect(h.clock.t - before).toBeGreaterThanOrEqual(WAIT.perTxMs);
    expect(text(s)).toMatch(/Sent, waiting for the network/);
    expect(h.state.last?.status).toBe("pending");
    expect(text(await h.click("refresh"))).toMatch(/Your last send is on its way/);
    h.fake.st.mineAfterPolls = 0;
    const later = await h.click("refresh");
    expect(text(later)).toMatch(/Your last send went through/);
    expect(h.state.last?.status).toBe("ok");
  });
});

describe("when things change under the person's hands", () => {
  it("sends nothing when MetaMask is switched to another network while the confirmation is open", async () => {
    await open(h, { account: TROME });
    h.beforeConfirm = () => { h.fake.st.chainId = 56; };
    const s = await send(h, {});
    expect(h.fake.st.sent).toHaveLength(0);
    expect(text(s)).toMatch(/Not sent/);
    expect(text(s)).toMatch(/not on Ostia TestNet/);
  });

  it("opens the home page with a plain message when the network cannot be read", async () => {
    await createKey(h);
    h.fake.st.failReads = true;
    const s = await h.app.home();
    expect(text(s)).toMatch(/Something went wrong/);
    expect(text(s)).toContain(h.gas());
    expect(hasButton(s.ui, "refresh")).toBe(true);
  });

  it("holds only interfaces MetaMask accepts: the check refuses a bad one", () => {
    const row = (label: unknown) => ({ type: "Box", props: { children: [{ type: "Row", props: { label, children: { type: "Text", props: { children: "x" }, key: null } }, key: null }] }, key: null });
    expect(() => assertInterface(row("fine"))).not.toThrow();
    expect(() => assertInterface(row(5))).toThrow();
  });
});

describe("a screen never carries a secret", () => {
  it("shows no seed, no gas key and no 24 words on the account home page", async () => {
    const words = await createKey(h);
    const s = await h.click("refresh");
    const t = text(s);
    expect(t).not.toContain(h.state.seed!);
    expect(t).not.toContain(h.state.gasKey!);
    expect(t).not.toContain(words[0] + " " + words[1]);
    expect(JSON.stringify(s!.ctx)).not.toContain(h.state.seed!);
  });
});

void ({} as UserInput); void ({} as Hex); void named;
