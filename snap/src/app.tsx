// The Snap's logic: what each button and form of the home page does. Every effect (the network, the state, the windows, the clock) comes in through Deps, so the tests run it with fakes.
import type { JSXElement } from "@metamask/snaps-sdk/jsx";
import type { Address } from "viem";
import { directAddress, directKey } from "../../shared/pq/frame.ts";
import type { SendChain } from "../../shared/pq/chain.ts";
import { formatAmount } from "./amount.ts";
import { CHAIN_ID_HEX, LEVELS_OFFERED, TOKENS } from "./config.ts";
import { frameSend, type Request } from "./frame-send.ts";
import { execute, MoveCard, MoveConfirm, planMove, settled } from "./move.tsx";
import { plainReadError } from "./plain.ts";
import { network, type Rpc } from "./rpc.ts";
import { phraseToSeed, seedFromHex, seedToHex, seedToPhrase } from "./seed.ts";
import { holdings, sendOptions, sendRequest, SendScreen, str, type SendForm } from "./send.tsx";
import { levelOf, type LastSend, type SnapState, type Store } from "./state.ts";
import { SWAP_DEFAULTS, swapRequest, SwapScreen } from "./swap.tsx";
import type { ReceiptLike } from "./submit.ts";
import { tokenBalance } from "./tokens.ts";
import { AccountHome, CheckWords, ImportWords, KeyChoice, RemoveKey, ShowWords, Words, type AccountView, type Notice } from "./ui.tsx";

export type View = "key" | "show" | "check" | "import" | "account" | "send" | "swap";
export interface Ctx { view: View }
export interface Screen { ui: JSXElement; ctx: Ctx }

export interface Deps {
  store: Store;
  rpc: Rpc;
  chain: SendChain;
  /** A plain MetaMask confirmation: true when the person approves, false when they reject. It shows no interface of ours. */
  confirm(content: JSXElement): Promise<boolean>;
  alert(content: JSXElement): Promise<void>;
  notify(message: string): Promise<void>;
  randomBytes(n: number): Uint8Array;
  now(): number;
  sleep(ms: number): Promise<void>;
}

export interface UserInput { type: string; name?: string; value?: Record<string, unknown> }

const WORDS = 24;
const normalize = (w: unknown): string => (typeof w === "string" ? w.normalize("NFKD").trim().toLowerCase() : "");

/** Three different places among the 24 words, in order, from random bytes. */
export function pickPositions(bytes: Uint8Array): number[] {
  const picked: number[] = [];
  for (const b of bytes) { const p = (b % WORDS) + 1; if (!picked.includes(p)) picked.push(p); if (picked.length === 3) break; }
  for (let p = 1; picked.length < 3; p++) if (!picked.includes(p)) picked.push(p);
  return picked.sort((a, b) => a - b);
}

export class App {
  private readonly d: Deps;
  constructor(deps: Deps) { this.d = deps; }

  // ---- entry points

  /** The home page was opened again: a new key whose words were never checked is dropped, as its words are no longer on screen. */
  async home(): Promise<Screen> {
    const s = await this.d.store.load();
    if (s.pending) { delete s.pending; await this.d.store.save(s); }
    return this.accountOrKey(undefined, true);
  }

  async input(event: UserInput): Promise<Screen | null> {
    try { return await this.dispatch(event); }
    catch (e) { return this.accountOrKey({ severity: "danger", title: "Something went wrong", text: plainReadError(e) }, true); }
  }

  // ---- dispatch

  private async dispatch(ev: UserInput): Promise<Screen | null> {
    const v = ev.value ?? {};
    if (ev.type === "FormSubmitEvent") {
      switch (ev.name) {
        case "check-form": return this.submitCheck(v);
        case "import-form": return this.submitImport(v);
        case "send-form": return this.submitSend(v);
        case "swap-form": return this.submitSwap(v);
        default: return null;
      }
    }
    if (ev.type !== "ButtonClickEvent") return null;
    const level = LEVELS_OFFERED.find((l) => `level-${l}` === ev.name);
    if (level) return this.chooseLevel(level);
    switch (ev.name) {
      case "new-key": return this.startCreate();
      case "have-words": return { ui: <ImportWords />, ctx: { view: "import" } };
      case "import-back": case "cancel-create": return this.cancelCreate();
      case "words-written": return this.showCheck();
      case "show-words-again": return this.showWords();
      case "refresh": return this.accountOrKey();
      case "switch-network": return this.switchNetwork();
      case "open-send": return this.sendScreen();
      case "open-swap": return this.swapScreen();
      case "send-back": return this.accountOrKey();
      case "reveal-words": return this.revealWords();
      case "remove-key": return this.removeKey();
      case "move-start": return this.move();
      default: return null; // a submit button also fires a click: the form's own event does the work
    }
  }

  // ---- screens

  private keyScreen(notice?: Notice): Screen { return { ui: <KeyChoice notice={notice} />, ctx: { view: "key" } }; }

  /** The account of the chosen level, worked out from the key alone. */
  private account(s: SnapState): { level: ReturnType<typeof levelOf>; address: Address } {
    const level = levelOf(s);
    const key = directKey(seedFromHex(s.seed!), level);
    key.signingKey.fill(0); // only the public key is used here
    return { level, address: directAddress(level, key.publicKey) };
  }

  private async accountOrKey(notice?: Notice, keepWhenFails = false): Promise<Screen> {
    const s = await this.d.store.load();
    if (!s.seed) return this.keyScreen(notice);
    try { return await this.accountScreen(s, notice); }
    catch (e) {
      if (!keepWhenFails) throw e;
      const { level, address } = this.account(s);
      return { ui: <AccountHome v={{ network: "unreadable", level, account: address, notice: notice ?? { severity: "danger", title: "Something went wrong", text: plainReadError(e) } }} />, ctx: { view: "account" } };
    }
  }

  private async accountScreen(s: SnapState, notice?: Notice): Promise<Screen> {
    const { level, address: account } = this.account(s);
    const net = await network(this.d.rpc);
    if (net.status !== "ok") return { ui: <AccountHome v={{ network: net.status, chainText: net.chainText, level, account, notice }} />, ctx: { view: "account" } };
    await this.settleLast(s);
    const [balance, deployed, held, plan] = await Promise.all([
      this.d.chain.balance(account), this.d.chain.hasCode(account), Promise.all(TOKENS.map((t) => tokenBalance(this.d.rpc, t.address, account))), planMove(this.d, s),
    ]);
    const view: AccountView = {
      network: "ok", level, account, deployed, funded: balance > 0n,
      balances: [{ symbol: "tROME", text: formatAmount(balance, 18) }, ...TOKENS.map((t, i) => ({ symbol: t.symbol, text: formatAmount(held[i]!, t.decimals) }))],
      last: s.last ? { status: s.last.status, summary: s.last.summary, ...(s.last.txHash ? { txHash: s.last.txHash } : {}), ...(s.last.reason ? { reason: s.last.reason } : {}) } : undefined,
      cards: plan ? <MoveCard p={plan} /> : undefined,
      notice,
    };
    return { ui: <AccountHome v={view} />, ctx: { view: "account" } };
  }

  /** A send still pending at the last look: is its transaction in a block now, and what does its receipt say? */
  private async settleLast(s: SnapState): Promise<void> {
    const last = s.last;
    if (!last || last.status !== "pending" || !last.txHash) return;
    const r = await this.d.rpc.request<ReceiptLike | null>("eth_getTransactionReceipt", [last.txHash]).catch(() => null);
    if (!r) return;
    const res = settled(r, last.opHash);
    s.last = { ...last, status: res.ok ? "ok" : "failed", ...(res.ok ? {} : { reason: res.reason }) };
    await this.d.store.save(s);
  }

  private async chooseLevel(level: (typeof LEVELS_OFFERED)[number]): Promise<Screen> {
    const s = await this.d.store.load();
    s.level = level;
    await this.d.store.save(s);
    return this.accountOrKey();
  }

  private async switchNetwork(): Promise<Screen> {
    try { await this.d.rpc.request("wallet_switchEthereumChain", [{ chainId: CHAIN_ID_HEX }]); }
    catch (e) {
      const code = (e as { code?: number }).code;
      if (code === 4001) return this.accountOrKey({ severity: "info", title: "Network not switched", text: "You declined the switch in MetaMask." });
      return this.accountOrKey({ severity: "warning", title: "Ostia TestNet is not in your MetaMask yet", text: "A Snap cannot add a network. Open \"Ostia is not in my MetaMask\" below, add the network by hand, then press Refresh." });
    }
    return this.accountOrKey();
  }

  // ---- step 1: the key

  private async startCreate(): Promise<Screen> {
    const s = await this.d.store.load();
    const seed = this.d.randomBytes(32);
    s.pending = { seed: seedToHex(seed), positions: pickPositions(this.d.randomBytes(32)) };
    await this.d.store.save(s);
    return this.showWords(s);
  }

  private async showWords(loaded?: SnapState): Promise<Screen> {
    const s = loaded ?? (await this.d.store.load());
    if (!s.pending) return this.keyScreen();
    return { ui: <ShowWords words={seedToPhrase(seedFromHex(s.pending.seed)).split(" ")} />, ctx: { view: "show" } };
  }

  private async showCheck(): Promise<Screen> {
    const s = await this.d.store.load();
    if (!s.pending) return this.keyScreen();
    return { ui: <CheckWords positions={s.pending.positions} />, ctx: { view: "check" } };
  }

  private async cancelCreate(): Promise<Screen> {
    const s = await this.d.store.load();
    if (s.pending) { delete s.pending; await this.d.store.save(s); }
    return this.accountOrKey();
  }

  private async submitCheck(v: Record<string, unknown>): Promise<Screen> {
    const s = await this.d.store.load();
    if (!s.pending) return this.keyScreen();
    const words = seedToPhrase(seedFromHex(s.pending.seed)).split(" ");
    const errors: Record<string, string> = {};
    const values: Record<string, string> = {};
    for (const p of s.pending.positions) {
      const given = normalize(v[`word-${p}`]);
      values[`word-${p}`] = given;
      if (given === "") errors[`word-${p}`] = `Type word ${p}.`;
      else if (given !== words[p - 1]) errors[`word-${p}`] = `That is not word ${p}. Check your paper, or show the words again.`;
    }
    if (Object.keys(errors).length > 0) return { ui: <CheckWords positions={s.pending.positions} errors={errors} values={values} />, ctx: { view: "check" } };
    s.seed = s.pending.seed;
    delete s.pending;
    delete s.account;
    delete s.last;
    await this.d.store.save(s);
    return this.accountOrKey({ severity: "success", title: "Your key is kept", text: "It is stored inside this Snap. Next, fund the account below, then send." });
  }

  private async submitImport(v: Record<string, unknown>): Promise<Screen> {
    const seed = phraseToSeed(str(v.phrase));
    if (!seed) return { ui: <ImportWords error="That is not 24 words of the list with a good checksum. Check the spelling and the order." />, ctx: { view: "import" } };
    const s = await this.d.store.load();
    if (s.seed && s.seed !== seedToHex(seed)) return { ui: <ImportWords error="This Snap already holds another key. Remove it first (More, Remove my key), then use your words again." />, ctx: { view: "import" } };
    s.seed = seedToHex(seed);
    delete s.pending;
    delete s.account;
    await this.d.store.save(s);
    return this.accountOrKey({ severity: "success", title: "Your key is kept", text: "It is stored inside this Snap, and gives the same account as the Swap's Quantum accounts page. Next, fund the account below, then send." });
  }

  private async revealWords(): Promise<Screen | null> {
    const s = await this.d.store.load();
    if (!s.seed) return this.keyScreen();
    await this.d.alert(<Words words={seedToPhrase(seedFromHex(s.seed)).split(" ")} />);
    return null;
  }

  /** The confirmation unmounts the home page, so nothing is shown on it afterwards: the outcome is a notification, and the next home page shows the key choice. */
  private async removeKey(): Promise<null> {
    const s = await this.d.store.load();
    if (!(await this.d.confirm(<RemoveKey account={s.seed ? this.account(s).address : undefined} gas={s.gasKey !== undefined} />))) return null;
    delete s.seed; delete s.level; delete s.account; delete s.pending; delete s.last;
    await this.d.store.save(s);
    await this.d.notify("Key removed from this Snap.").catch(() => undefined);
    return null;
  }

  // ---- step 3: send and swap

  /** The form's screen, or the account's when MetaMask is not on Ostia. */
  private async formScreen(view: "send" | "swap", form: (account: Address) => Promise<JSXElement>): Promise<Screen> {
    const s = await this.d.store.load();
    if (!s.seed) return this.keyScreen();
    if ((await network(this.d.rpc)).status !== "ok") return this.accountOrKey({ severity: "warning", title: "Switch to Ostia TestNet first", text: `A ${view} needs MetaMask on Ostia TestNet.` });
    return { ui: await form(this.account(s).address), ctx: { view } };
  }

  private sendScreen(form: SendForm = { asset: "native", custom: "", to: "", amount: "" }, errors?: Parameters<typeof SendScreen>[0]["errors"], notice?: Notice): Promise<Screen> {
    return this.formScreen("send", async (account) => <SendScreen options={await sendOptions(this.d, account)} form={form} errors={errors} notice={notice} />);
  }

  private swapScreen(form = SWAP_DEFAULTS, errors?: Parameters<typeof SwapScreen>[0]["errors"], notice?: Notice): Promise<Screen> {
    return this.formScreen("swap", async (account) => <SwapScreen options={await holdings(this.d, account)} form={form} errors={errors} notice={notice} />);
  }

  private async submitSend(v: Record<string, unknown>): Promise<Screen | null> {
    const s = await this.d.store.load();
    if (!s.seed) return this.keyScreen();
    const r = await sendRequest(this.d, this.account(s).address, v);
    if ("errors" in r) return this.sendScreen(r.form, r.errors);
    return this.run(s, [r.call], r.summary, (notice) => this.sendScreen(r.form, undefined, notice));
  }

  private async submitSwap(v: Record<string, unknown>): Promise<Screen | null> {
    const s = await this.d.store.load();
    if (!s.seed) return this.keyScreen();
    const r = await swapRequest(this.d, this.account(s).address, v);
    if ("errors" in r) return this.swapScreen(r.form, r.errors);
    return this.run(s, r.calls, r.summary, (notice) => this.swapScreen(r.form, undefined, notice));
  }

  /**
   * Sends the calls through frame-send.ts, which shows them and asks. Until it has asked, a failure is shown on the form (`back`). Once the confirmation has opened, MetaMask has deleted the home page,
   * so nothing is shown on it: the outcome is saved and notified, and the next home page shows it (Refresh settles a pending one from its receipt).
   */
  private async run(s: SnapState, calls: Request[], summary: string, back: (notice: Notice) => Promise<Screen>): Promise<Screen | null> {
    let asked = false;
    try {
      const hash = await frameSend({ rpc: this.d.rpc, confirm: (c) => { asked = true; return this.d.confirm(c); } }, { seed: seedFromHex(s.seed!), level: levelOf(s), calls });
      if (hash !== null) await this.conclude({ txHash: hash, summary: `Sent ${summary}.`, status: "pending" }, `Sent ${summary}.`);
    } catch (e) {
      const text = plainReadError(e);
      if (!asked) return back({ severity: "danger", title: "Not sent", text });
      await this.conclude({ summary: `${summary} was not sent.`, status: "failed", reason: text }, "Your Ostia send did not go through.");
    }
    return null;
  }

  /** The outcome goes into the state as it is now (never over a state this send could not read), then is notified. */
  private async remember(last: LastSend): Promise<void> {
    const cur = await this.d.store.load().catch(() => undefined);
    if (cur) { cur.last = last; await this.d.store.save(cur).catch(() => undefined); }
  }

  private async conclude(last: LastSend, message: string): Promise<void> {
    await this.remember(last);
    await this.d.notify(message).catch(() => undefined);
  }

  // ---- the move of a 0.2.x key

  private async move(): Promise<Screen | null> {
    const s = await this.d.store.load();
    const plan = await planMove(this.d, s);
    if (!plan) return this.accountOrKey({ severity: "info", title: "Nothing to move", text: "The old account and the gas address hold nothing the Snap can move." });
    if (!(await this.d.confirm(<MoveConfirm p={plan} />))) return null;
    try {
      const last = await execute(this.d, s, plan, (l) => this.remember(l));
      await this.conclude(last, last.status === "ok" ? last.summary : last.status === "pending" ? "Your Ostia move is waiting for the network." : "Your Ostia move failed.");
    } catch (e) { await this.conclude({ summary: "The move was not made.", status: "failed", reason: plainReadError(e) }, "Your Ostia move did not go through."); }
    return null;
  }
}
