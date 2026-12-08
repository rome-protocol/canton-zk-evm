// The Snap's logic: what each button and form of the home page does. Every effect (the network, the state, the windows, the clock) comes in through Deps, so the tests run it with fakes.
import type { JSXElement } from "@metamask/snaps-sdk/jsx";
import { getAddress, isAddress, type Address, type Hex } from "viem";
import { privateKeyToAddress } from "viem/accounts";
import { seedFromHex, seedToHex, seedToPhrase, phraseToSeed, signHash, keyFromSeed, accountAddress } from "./account.ts";
import { formatAmount, parseAmount } from "./amount.ts";
import type { SendChain } from "../../shared/pq/chain.ts";
import { buildOperation, callGasLimit, requiredPrefund } from "../../shared/pq/operation.ts";
import { prepareOperation, troMe } from "../../shared/pq/send.ts";
import { CHAIN_ID, CHAIN_ID_HEX, ENTRY_POINT, TOKENS, WAIT, type Token } from "./config.ts";
import { planFunding, type Funding } from "./funding.ts";
import type { Rpc } from "./rpc.ts";
import type { LastSend, SnapState, Store } from "./state.ts";
import { encodeDepositTo, encodeHandleOps, operationResult, plainReadError, plainSendError, Plain, signTransaction, type ReceiptLike } from "./submit.ts";
import { encodeTransfer, readToken, tokenBalance } from "./tokens.ts";
import { AccountHome, Busy, CheckWords, ConfirmSend, Done, ImportWords, KeyChoice, RemoveKey, SendScreen, ShowWords, Words, type AccountView, type ConfirmView, type Notice, type SendForm, type SendOption } from "./ui.tsx";
import { packUserOp, userOpHash, type Execution, type UserOp } from "./userop.ts";

export type View = "key" | "show" | "check" | "import" | "account" | "send" | "confirm" | "busy" | "done";
export interface Ctx { view: View }
export interface Screen { ui: JSXElement; ctx: Ctx }

/**
 * The send's own dialog: an interface of its own that MetaMask shows as a dialog. Opening any dialog unmounts the home page and MetaMask deletes the home interface,
 * so nothing after a dialog may touch the interface the request came from. This dialog's interface is alive until it is closed.
 */
export interface DialogDeps {
  create(screen: Screen): Promise<string>;
  /** Resolves when the dialog is closed (by the person, or by close). */
  show(id: string): Promise<void>;
  update(id: string, screen: Screen): Promise<void>;
  close(id: string): Promise<void>;
}

export interface Deps {
  store: Store;
  rpc: Rpc;
  chain: SendChain;
  /** A plain MetaMask confirmation: true when the person approves, false when they reject. It shows no interface of ours. */
  confirm(content: JSXElement): Promise<boolean>;
  alert(content: JSXElement): Promise<void>;
  dialog: DialogDeps;
  notify(message: string): Promise<void>;
  randomBytes(n: number): Uint8Array;
  newGasKey(): Hex;
  now(): number;
  sleep(ms: number): Promise<void>;
}

export interface UserInput { type: string; name?: string; value?: Record<string, unknown> }

const WORDS = 24;
const short = (a: string): string => `${a.slice(0, 8)}...${a.slice(-6)}`;
const normalize = (w: unknown): string => (typeof w === "string" ? w.normalize("NFKD").trim().toLowerCase() : "");
const str = (v: unknown): string => (typeof v === "string" ? v : "");
const DIALOG_EVENTS = new Set(["approve-send", "reject-send", "close-dialog"]);
/** The refusal of the node to take the send itself (eth_sendRawTransaction), as against any read before or after it. */
class SendRefused extends Error { readonly reason: unknown; constructor(reason: unknown) { super("send refused"); this.reason = reason; } }
type Report = (screen: Screen) => Promise<void>;
interface OpenDialog { plan: Plan; state: "open" | "running" | "finished" }

/** Three different places among the 24 words, in order, from random bytes. */
export function pickPositions(bytes: Uint8Array): number[] {
  const picked: number[] = [];
  for (const b of bytes) { const p = (b % WORDS) + 1; if (!picked.includes(p)) picked.push(p); if (picked.length === 3) break; }
  for (let p = 1; picked.length < 3; p++) if (!picked.includes(p)) picked.push(p);
  return picked.sort((a, b) => a - b);
}

interface Plan {
  account: Address; to: Address; symbol: string; contract?: Address; amountText: string; calls: Execution[];
  op: UserOp; prefund: bigint; deposit: bigint; accountBalance: bigint; gasBalance: bigint; funding: Funding;
}

export class App {
  private readonly d: Deps;
  /** One send at a time: a second press while one runs does nothing (shared by every handler call of the Snap). */
  private static sending = false;
  /** The send dialogs that are open, by interface id. */
  private static readonly dialogs = new Map<string, OpenDialog>();
  constructor(deps: Deps) { this.d = deps; }

  // ---- entry points

  /** The home page was opened again: a new key whose words were never checked is dropped, as its words are no longer on screen. */
  async home(): Promise<Screen> {
    const s = await this.d.store.load();
    if (s.pending) { delete s.pending; await this.d.store.save(s); }
    return this.accountOrKey(undefined, true);
  }

  /** `id` is the interface the event came from. A screen is returned only for that interface when it is the home page, and never after a dialog was shown in this request. */
  async input(event: UserInput, id?: string): Promise<Screen | null> {
    const inDialog = id !== undefined && (App.dialogs.has(id) || DIALOG_EVENTS.has(event.name ?? ""));
    try {
      if (inDialog) { await this.dialogInput(id, event); return null; }
      return await this.dispatch(event);
    } catch (e) {
      if (inDialog) { await this.reporter(id)(this.fail("Something went wrong", plainReadError(e))); return null; }
      return this.accountOrKey({ severity: "danger", title: "Something went wrong", text: plainReadError(e) }, true);
    }
  }

  // ---- dispatch

  private async dispatch(ev: UserInput): Promise<Screen | null> {
    const v = ev.value ?? {};
    if (ev.type === "FormSubmitEvent") {
      switch (ev.name) {
        case "check-form": return this.submitCheck(v);
        case "import-form": return this.submitImport(v);
        case "send-form": return this.submitSend(v);
        default: return null;
      }
    }
    if (ev.type !== "ButtonClickEvent") return null;
    switch (ev.name) {
      case "new-key": return this.startCreate();
      case "have-words": return { ui: <ImportWords />, ctx: { view: "import" } };
      case "import-back": case "cancel-create": return this.cancelCreate();
      case "words-written": return this.showCheck();
      case "show-words-again": return this.showWords();
      case "refresh": return this.accountOrKey();
      case "switch-network": return this.switchNetwork();
      case "open-send": return this.sendScreen();
      case "send-back": return this.accountOrKey();
      case "reveal-words": return this.revealWords();
      case "remove-key": return this.removeKey();
      default: return null; // a submit button also fires a click: the form's own event does the work
    }
  }

  // ---- screens

  private keyScreen(notice?: Notice): Screen { return { ui: <KeyChoice notice={notice} />, ctx: { view: "key" } }; }

  private async accountOrKey(notice?: Notice, keepWhenFails = false): Promise<Screen> {
    const s = await this.d.store.load();
    if (!s.seed) return this.keyScreen(notice);
    try { return await this.accountScreen(s, notice); }
    catch (e) {
      if (!keepWhenFails) throw e;
      return { ui: <AccountHome v={{ network: "unreadable", gasAddress: await this.gasAddress(s), notice: notice ?? { severity: "danger", title: "Something went wrong", text: plainReadError(e) } }} />, ctx: { view: "account" } };
    }
  }

  private async gasAddress(s: SnapState): Promise<Address> {
    if (!s.gasKey) { s.gasKey = this.d.newGasKey(); await this.d.store.save(s); }
    return privateKeyToAddress(s.gasKey);
  }

  /** "ok" when MetaMask is on Ostia, "wrong" on another network, "unreadable" when it does not answer. */
  private async network(): Promise<{ status: "ok" | "wrong" | "unreadable"; chainText?: string }> {
    try {
      const id = BigInt(await this.d.rpc.request<string>("eth_chainId"));
      return id === BigInt(CHAIN_ID) ? { status: "ok" } : { status: "wrong", chainText: `chain ${id}` };
    } catch { return { status: "unreadable" }; }
  }

  private async requireOstia(): Promise<void> {
    const n = await this.network();
    if (n.status !== "ok") throw new Plain("MetaMask is not on Ostia TestNet. Switch to it, then try again.");
  }

  private async accountScreen(s: SnapState, notice?: Notice): Promise<Screen> {
    const gasAddress = await this.gasAddress(s);
    const net = await this.network();
    if (net.status !== "ok") {
      return { ui: <AccountHome v={{ network: net.status, chainText: net.chainText, account: s.account, gasAddress, notice }} />, ctx: { view: "account" } };
    }
    const account = s.account ?? (await this.rememberAccount(s));
    await this.settleLast(s);
    const c = this.d.chain;
    const [balance, deposit, deployed, gasBalance, gasPrice, held] = await Promise.all([
      c.balance(account), c.deposit(account), c.hasCode(account), c.balance(gasAddress), c.gasPrice(),
      Promise.all(TOKENS.map((t) => tokenBalance(this.d.rpc, t.address, account))),
    ]);
    const sample = buildOperation({ account, publicKey: "0x", deployed, nonce: 0n, calls: [{ to: account, value: 0n, data: "0x" }], callGas: callGasLimit([null], [0n]), gasPrice });
    const f = planFunding({ prefund: requiredPrefund(sample), deposit, accountBalance: balance, value: 0n, gasBalance, maxFee: (gasPrice * 13n) / 10n });
    const view: AccountView = {
      network: "ok", account, gasAddress, deployed,
      balances: [{ symbol: "tROME", text: formatAmount(balance, 18) }, ...TOKENS.map((t, i) => ({ symbol: t.symbol, text: formatAmount(held[i]!, t.decimals) }))],
      feeDepositText: `${formatAmount(deposit, 18)} tROME`,
      gasBalanceText: `${formatAmount(gasBalance, 18)} tROME`,
      gasLine: f.gasMissing === 0n
        ? { enough: true, text: `The gas address holds enough for your next send (about ${troMe(f.gasNeeds)}, most of which comes back).` }
        : { enough: false, text: `Your next send needs about ${troMe(f.gasNeeds)} on the gas address, and it holds ${troMe(gasBalance)}. Send it at least ${troMe(f.gasMissing)} more. ${f.topUp > 0n ? "That includes the first fee deposit for the account, which stays yours. " : ""}Most of it comes back after the send.` },
      last: s.last ? { status: s.last.status, summary: s.last.summary, ...(s.last.txHash ? { txHash: s.last.txHash } : {}), ...(s.last.reason ? { reason: s.last.reason } : {}) } : undefined,
      notice,
    };
    return { ui: <AccountHome v={view} />, ctx: { view: "account" } };
  }

  /** The account's address from the chain, kept in the state. */
  private async rememberAccount(s: SnapState): Promise<Address> {
    const account = await accountAddress(this.d.chain, keyFromSeed(seedFromHex(s.seed!)));
    s.account = account;
    await this.d.store.save(s);
    return account;
  }

  /** A send still pending at the last look: is its transaction in a block now? */
  private async settleLast(s: SnapState): Promise<void> {
    const last = s.last;
    if (!last || last.status !== "pending" || !last.txHash || !last.opHash) return;
    const r = await this.d.rpc.request<ReceiptLike | null>("eth_getTransactionReceipt", [last.txHash]).catch(() => null);
    if (!r) return;
    const res = operationResult(r, last.opHash);
    s.last = { ...last, status: res.ok ? "ok" : "failed", ...(res.ok ? {} : { reason: res.reason }) };
    await this.d.store.save(s);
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
    return this.accountOrKey({ severity: "success", title: "Your key is kept", text: "It is stored inside this Snap. Next, fund the gas address below, then send." });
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
    return this.accountOrKey({ severity: "success", title: "Your key is kept", text: "It is stored inside this Snap, and gives the same account as the Swap's Quantum Safe page. Next, fund the gas address below, then send." });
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
    if (!(await this.d.confirm(<RemoveKey account={s.account} />))) return null;
    delete s.seed; delete s.account; delete s.pending; delete s.last;
    await this.d.store.save(s);
    await this.d.notify("Key removed from this Snap.").catch(() => undefined);
    return null;
  }

  // ---- step 3: send

  private async options(account: Address): Promise<SendOption[]> {
    const [bal, ...held] = await Promise.all([this.d.chain.balance(account), ...TOKENS.map((t) => tokenBalance(this.d.rpc, t.address, account))]);
    return [
      { value: "native", label: `tROME (${formatAmount(bal, 18)})` },
      ...TOKENS.map((t, i) => ({ value: t.address, label: `${t.symbol} (${formatAmount(held[i]!, t.decimals)})` })),
      { value: "other", label: "Other ERC-20 token" },
    ];
  }

  private async sendScreen(form: SendForm = { asset: "native", custom: "", to: "", amount: "" }, errors?: Partial<Record<keyof SendForm, string>>, notice?: Notice): Promise<Screen> {
    const s = await this.d.store.load();
    if (!s.seed) return this.keyScreen();
    const net = await this.network();
    if (net.status !== "ok") return this.accountOrKey({ severity: "warning", title: "Switch to Ostia TestNet first", text: "A send needs MetaMask on Ostia TestNet." });
    const account = s.account ?? (await this.rememberAccount(s));
    return { ui: <SendScreen options={await this.options(account)} form={form} errors={errors} notice={notice} />, ctx: { view: "send" } };
  }

  private async submitSend(v: Record<string, unknown>): Promise<Screen | null> {
    if (App.sending) return this.sendScreen(undefined, undefined, { severity: "info", title: "A send is already running", text: "Wait for it to finish." });
    return this.reviewAndSend(v);
  }

  private async reviewAndSend(v: Record<string, unknown>): Promise<Screen | null> {
    const form: SendForm = { asset: str(v.asset) || "native", custom: str(v.custom).trim(), to: str(v.to).trim(), amount: str(v.amount).trim() };
    const s = await this.d.store.load();
    if (!s.seed) return this.keyScreen();
    await this.requireOstia();
    const account = s.account ?? (await this.rememberAccount(s));

    // 1. what is being sent
    const errors: Partial<Record<keyof SendForm, string>> = {};
    let coin: Token | null = null;
    if (form.asset === "other") {
      if (!isAddress(form.custom)) errors.custom = "Paste the token's address (0x and 40 characters).";
      else { coin = await readToken(this.d.rpc, getAddress(form.custom)); if (!coin) errors.custom = "That address is not an ERC-20 token on Ostia."; }
    } else if (form.asset !== "native") {
      coin = TOKENS.find((t) => t.address.toLowerCase() === form.asset.toLowerCase()) ?? null;
      if (!coin) errors.asset = "Choose what to send.";
    }
    if (!isAddress(form.to)) errors.to = "Paste the address to send to (0x and 40 characters).";
    else if (/^0x0{40}$/i.test(form.to)) errors.to = "That is the zero address: anything sent there is lost.";
    const decimals = coin ? coin.decimals : 18;
    const amount = parseAmount(form.amount, decimals);
    if (!amount.ok) errors.amount = amount.error;
    if (Object.keys(errors).length > 0 || !amount.ok) return this.sendScreen(form, errors);

    // 2. the operation, and who pays what
    const to = getAddress(form.to);
    const calls: Execution[] = coin ? [{ to: coin.address, value: 0n, data: encodeTransfer(to, amount.value) }] : [{ to, value: amount.value, data: "0x" }];
    const key = keyFromSeed(seedFromHex(s.seed));
    const gasAddress = await this.gasAddress(s);
    const [prep, gasBalance, erc20Held] = await Promise.all([
      prepareOperation({ chain: this.d.chain, bundler: undefined as never, account, key: () => key }, calls),
      this.d.chain.balance(gasAddress),
      coin ? tokenBalance(this.d.rpc, coin.address, account) : Promise.resolve(0n),
    ]);
    if (coin && erc20Held < amount.value) return this.sendScreen(form, { amount: `The account holds ${formatAmount(erc20Held, coin.decimals)} ${coin.symbol}. Send less, or add more to the account first.` });
    const gasPrice = await this.d.chain.gasPrice();
    const funding = planFunding({ prefund: prep.prefund, deposit: prep.deposit, accountBalance: prep.balance, value: prep.value, gasBalance, maxFee: (gasPrice * 13n) / 10n });
    if (funding.valueMissing > 0n) return this.sendScreen(form, { amount: `The account holds ${formatAmount(prep.balance, 18)} tROME. Send less, or add more tROME to the account first.` });
    if (funding.gasMissing > 0n) {
      return this.sendScreen(form, undefined, { severity: "warning", title: "Fund the gas address first", text: `This send needs about ${troMe(funding.gasNeeds)} on the gas address (${gasAddress}), and it holds ${troMe(gasBalance)}. Send it at least ${troMe(funding.gasMissing)} more, from the faucet or any wallet, then press Review and send again.` });
    }
    const plan: Plan = {
      account, to, symbol: coin ? coin.symbol : "tROME", contract: coin?.address, amountText: formatAmount(amount.value, decimals), calls,
      op: prep.op, prefund: prep.prefund, deposit: prep.deposit, accountBalance: prep.balance, gasBalance, funding,
    };

    // 3. the gate: nothing is signed or sent before the person approves
    const listed = coin && TOKENS.some((t) => t.address === coin!.address);
    const confirmView: ConfirmView = {
      from: account, to, amount: plan.amountText, symbol: plan.symbol, ...(coin && !listed ? { contract: coin.address } : {}),
      feeText: `${troMe(prep.prefund)}`,
      paidByText: funding.paidBy === "deposit" ? "The account's fee deposit" : funding.paidBy === "account" ? "The account's tROME" : "The gas address, into the account's fee deposit",
      ...(funding.topUp > 0n ? { topUpText: `The Snap first moves ${troMe(funding.topUp)} from the gas address into the account's fee deposit, a second small transaction.` } : {}),
    };
    return this.review(plan, confirmView);
  }

  // ---- the send's dialog

  /**
   * The confirmation is an interactive dialog of its own: Approve sends and shows the progress and the result in that same dialog, Reject closes it.
   * The dialog unmounts the home page, so this request shows nothing on the home interface afterwards (it gives null).
   * If MetaMask cannot open such a dialog, a plain confirmation is used instead and the send runs in this request, touching no interface; its result is saved, notified and shown on the next home page.
   */
  private async review(plan: Plan, c: ConfirmView): Promise<null> {
    const { d } = this;
    let id: string | undefined;
    try { id = await d.dialog.create({ ui: <ConfirmSend c={c} interactive />, ctx: { view: "confirm" } }); } catch { id = undefined; }
    if (id !== undefined) {
      const open: OpenDialog = { plan, state: "open" };
      App.dialogs.set(id, open);
      let shown = true;
      try { await d.dialog.show(id); } catch { shown = open.state !== "open"; }
      App.dialogs.delete(id);
      if (shown) return null;
    }
    if (await d.confirm(<ConfirmSend c={c} />)) await this.runSend(plan, async () => undefined);
    return null;
  }

  private async dialogInput(id: string, ev: UserInput): Promise<void> {
    const open = App.dialogs.get(id);
    const report = this.reporter(id);
    if (ev.name === "close-dialog" || ev.name === "reject-send") {
      if (open && open.state === "open") open.state = "finished";
      await this.closeDialog(id);
      return;
    }
    if (ev.name !== "approve-send") return;
    if (!open) { await report(this.fail("This confirmation has expired", "Nothing was signed or sent. Close this window, open the Snap and send again.")); return; }
    if (open.state !== "open") return; // a second press of Approve does nothing
    open.state = "running";
    try { await this.runSend(open.plan, report); } finally { open.state = "finished"; }
  }

  /** Shows a screen in the dialog. A dialog the person has closed is gone, and that must never stop a send: the failure is dropped. */
  private reporter(id: string | undefined): Report {
    return async (screen) => { if (id !== undefined) await this.d.dialog.update(id, screen).catch(() => undefined); };
  }

  private async closeDialog(id: string): Promise<void> { await this.d.dialog.close(id).catch(() => undefined); }

  private fail(title: string, text: string, txHash?: Hex): Screen {
    return { ui: <Done d={{ ok: false, title, text, ...(txHash ? { txHash } : {}) }} />, ctx: { view: "done" } };
  }

  private async runSend(plan: Plan, report: Report): Promise<void> {
    if (App.sending) { await report(this.fail("A send is already running", "Nothing was signed or sent. Wait for it to finish, then send again.")); return; }
    App.sending = true;
    try { await this.execute(plan, report); } finally { App.sending = false; }
  }

  /** Signs and sends. However it ends, the outcome is saved and notified before it is shown, so a closed dialog loses nothing. */
  private async execute(plan: Plan, report: Report): Promise<void> {
    const { d } = this;
    const steps = [...(plan.funding.topUp > 0n ? ["Move the fee into the account's deposit"] : []), "Sign with ML-DSA-65", "Send and wait for the network"];
    const sentSummary = `Sent ${plan.amountText} ${plan.symbol} to ${short(plan.to)}.`;
    const heldSummary = `${plan.amountText} ${plan.symbol} to ${short(plan.to)} was not sent.`;
    let sentSoFar: LastSend | undefined;
    /** The outcome goes into the state as it is now (never over a state this send could not read), then is notified, then shown. */
    const remember = async (last: LastSend): Promise<void> => {
      sentSoFar = last;
      const cur = await d.store.load().catch(() => undefined);
      if (cur) { cur.last = last; await d.store.save(cur).catch(() => undefined); }
    };
    const conclude = async (screen: Screen, last: LastSend, message: string): Promise<void> => {
      await remember(last);
      await d.notify(message).catch(() => undefined);
      await report(screen);
    };
    const notSent = (title: string, text: string, txHash?: Hex) =>
      conclude(this.fail(title, text, txHash), { summary: heldSummary, status: "failed", reason: text, ...(txHash ? { txHash } : {}) }, "Your Ostia send did not go through.");
    let step = 0;
    let toppedUp = false;
    try {
      const s = await d.store.load();
      if (!s.seed || !s.gasKey) return await notSent("Not sent", "This Snap holds no key. Nothing was signed or sent.");
      const seed = seedFromHex(s.seed);
      const gasKey = s.gasKey;
      const gasAddress = privateKeyToAddress(gasKey);
      await report({ ui: <Busy steps={steps} current={step} />, ctx: { view: "busy" } });
      await this.requireOstia();
      const gasPrice = await d.chain.gasPrice();
      const maxFee = (gasPrice * 13n) / 10n;
      const send = (to: Address, data: Hex, value: bigint): Promise<Hex> => this.sendFromGasKey(gasKey, gasAddress, to, data, value, maxFee, gasPrice);

      if (plan.funding.topUp > 0n) {
        const hash = await send(ENTRY_POINT, encodeDepositTo(plan.account), plan.funding.topUp);
        const r = await this.waitFor(hash, WAIT.perTxMs);
        if (!r) return await notSent("The fee deposit is not confirmed yet", "The first transaction is not in a block yet. Nothing was signed with your key. Wait a minute, refresh, and send again.", hash);
        if (BigInt(r.status ?? "0x1") === 0n) return await notSent("The fee deposit failed", "The network did not accept the transaction that moves the fee into the account. Nothing was signed with your key.", hash);
        toppedUp = true;
        step++; await report({ ui: <Busy steps={steps} current={step} />, ctx: { view: "busy" } });
      }

      // The deposit is in: the operation's fee is covered. Sign it now (ML-DSA-65) and wrap it in handleOps.
      const hash = userOpHash(packUserOp({ ...plan.op, signature: "0x" }), ENTRY_POINT, CHAIN_ID);
      const signed: UserOp = { ...plan.op, signature: signHash(seed, hash) };
      step++; await report({ ui: <Busy steps={steps} current={step} />, ctx: { view: "busy" } });
      const data = encodeHandleOps(packUserOp(signed), gasAddress);
      const txHash = await send(ENTRY_POINT, data, 0n);
      const pending: LastSend = { txHash, opHash: hash, summary: sentSummary, status: "pending" };
      await remember(pending);
      const r = await this.waitFor(txHash, WAIT.perTxMs);
      if (!r) {
        return await conclude(
          { ui: <Done d={{ ok: false, pending: true, title: "Sent, waiting for the network", text: "The transaction is sent but not in a block yet. Close this window, then press Refresh on the Snap's home page in a minute to see it.", txHash, amount: `${plan.amountText} ${plan.symbol}`, to: plan.to }} />, ctx: { view: "done" } },
          pending, "Your Ostia send is waiting for the network.");
      }
      const res = operationResult(r, hash);
      const last: LastSend = { txHash, opHash: hash, summary: sentSummary, status: res.ok ? "ok" : "failed", ...(res.ok ? {} : { reason: res.reason }) };
      if (!res.ok) return await conclude(this.fail("The send failed", res.reason, txHash), last, "Your Ostia send failed.");
      return await conclude(
        { ui: <Done d={{ ok: true, title: "Sent", text: `${plan.amountText} ${plan.symbol} is on its way to ${short(plan.to)} and in a block.`, txHash, amount: `${plan.amountText} ${plan.symbol}`, to: plan.to, feeUsed: res.fee !== undefined ? `${formatAmount(res.fee, 18)} tROME` : undefined }} />, ctx: { view: "done" } },
        last, sentSummary);
    } catch (e) {
      const own = e instanceof SendRefused;
      const text = `${e instanceof Plain ? e.message : plainSendError(own ? e.reason : e, own)}${toppedUp ? " The fee already moved into your account's deposit stays yours." : ""}`;
      const pendingTx = sentSoFar?.status === "pending" && sentSoFar.txHash ? sentSoFar : undefined;
      if (pendingTx && pendingTx.txHash) return conclude(this.fail("Sent, but not confirmed", `${text} Press Refresh on the Snap's home page to see where it stands.`, pendingTx.txHash), pendingTx, "Your Ostia send needs a look.");
      return notSent("Not sent", text);
    }
  }

  /** An ordinary transaction from the gas key: the node's estimate with a margin, refused (not sent blind) when the estimate fails or the gas address cannot pay it. */
  private async sendFromGasKey(key: Hex, from: Address, to: Address, data: Hex, value: bigint, maxFee: bigint, gasPrice: bigint): Promise<Hex> {
    const { rpc } = this.d;
    const est = BigInt(await rpc.request<string>("eth_estimateGas", [{ from, to, data, value: `0x${value.toString(16)}` }]));
    const gas = (est * 13n) / 10n;
    const balance = BigInt(await rpc.request<string>("eth_getBalance", [from, "latest"]));
    if (balance < gas * maxFee + value) throw new Error("insufficient funds for gas * price + value");
    const nonce = Number(BigInt(await rpc.request<string>("eth_getTransactionCount", [from, "pending"])));
    const raw = await signTransaction(key, { nonce, to, data, value, gas, maxFeePerGas: maxFee, maxPriorityFeePerGas: gasPrice });
    try { return await rpc.request<Hex>("eth_sendRawTransaction", [raw]); }
    catch (e) { throw new SendRefused(e); }
  }

  /** The receipt, polled until the end of the time. A read that fails now is looked at again: the transaction is sent, and the outcome is not lost to a bad poll. */
  private async waitFor(hash: Hex, ms: number): Promise<ReceiptLike | null> {
    const end = this.d.now() + ms;
    for (;;) {
      const r = await this.d.rpc.request<ReceiptLike | null>("eth_getTransactionReceipt", [hash]).catch(() => null);
      if (r) return r;
      if (this.d.now() >= end) return null;
      await this.d.sleep(WAIT.pollMs);
    }
  }
}
