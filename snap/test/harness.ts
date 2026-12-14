// The Snap's logic (App) run with fakes: the fake node as MetaMask's provider, a state kept in memory, and MetaMask's windows played by the test.
import { hexToBytes, type Address, type Hex } from "viem";
import { privateKeyToAddress } from "viem/accounts";
import DIRECT from "../../accounts/test/vectors/direct-account.json" with { type: "json" };
import { directAddress, directKey, type Level } from "../../shared/pq/frame.ts";
import { App, type Deps, type Screen } from "../src/app.tsx";
import { makeChain } from "../src/chain.ts";
import { makeRpc, providerFetch } from "../src/rpc.ts";
import { seedFromHex } from "../src/seed.ts";
import { levelOf, type SnapState } from "../src/state.ts";
import { createFakeChain, type FakeChain } from "./fake-chain.ts";
import { allText, assertInterface } from "./helpers.ts";

export interface Harness {
  app: App; fake: FakeChain; state: SnapState; dialogs: string[]; alerts: string[]; notices: string[];
  /** What the person presses in a confirmation. */
  approve: boolean;
  /** Runs when a confirmation is shown, before the person answers. */
  beforeConfirm: (() => void) | null;
  /** A confirmation stays open until this resolves: the person has not answered yet. */
  confirmHold: Promise<void> | null;
  confirms: number;
  clock: { t: number };
  /** MetaMask deletes the home interface when a dialog opens over it. */
  homeDeleted: boolean;
  click(name: string): Promise<Screen | null>;
  submit(form: string, value: Record<string, unknown>): Promise<Screen | null>;
  /** The direct account of the stored key at its level. */
  account(level?: Level): Address;
}

/** The test-only seed the vector file carries for a level: anyone can derive it, so it never holds funds. */
export const vectorSeed = (level: Level): Uint8Array => hexToBytes(DIRECT.accounts.find((a) => a.level === level)!.seed as Hex);
export const vectorAddress = (level: Level): Address => DIRECT.accounts.find((a) => a.level === level)!.address as Address;

export function harness(): Harness {
  const fake = createFakeChain();
  const clock = { t: 1_000_000 };
  const h = { fake, state: {} as SnapState, dialogs: [] as string[], alerts: [] as string[], notices: [] as string[], approve: true, beforeConfirm: null as (() => void) | null, confirmHold: null as Promise<void> | null, confirms: 0, clock, homeDeleted: false } as Harness;
  const rpc = makeRpc({ request: ({ method, params }) => fake.request(method, params) });
  const deps: Deps = {
    store: { load: async () => structuredClone(h.state), save: async (s) => { h.state = structuredClone(s); } },
    rpc, chain: makeChain({ fetch: providerFetch(rpc) }),
    async confirm(content) { assertInterface(content); h.confirms++; h.homeDeleted = true; h.beforeConfirm?.(); h.dialogs.push(allText(content as never)); if (h.confirmHold) await h.confirmHold; return h.approve; },
    async alert(content) { assertInterface(content); h.homeDeleted = true; h.alerts.push(allText(content as never)); },
    async notify(m) { h.notices.push(m); },
    randomBytes: (n) => crypto.getRandomValues(new Uint8Array(n)),
    now: () => clock.t,
    sleep: async (ms) => { clock.t += ms; },
  };
  h.app = new App(deps);
  // every screen the Snap returns must be an interface MetaMask accepts, and none may be handed back for the home interface after a dialog opened over it
  const checked = async (p: Promise<Screen | null>) => {
    h.homeDeleted = false;
    const s = await p;
    if (s) { assertInterface(s.ui); if (h.homeDeleted) throw new Error("Interface with id 'home' not found"); }
    return s;
  };
  h.click = (name) => checked(h.app.input({ type: "ButtonClickEvent", name }));
  h.submit = (name, value) => checked(h.app.input({ type: "FormSubmitEvent", name, value }));
  h.account = (level) => directAddress(level ?? levelOf(h.state), directKey(seedFromHex(h.state.seed!), level ?? levelOf(h.state)).publicKey);
  return h;
}

export const text = (s: Screen | null) => allText(s!.ui as never);
export const wordsOf = (s: Screen | null) => [...text(s).matchAll(/(\d+)\. ([a-z]+)/g)].map((m) => m[2]!);

/** Puts the vector seed of a level in the state as the person's key. */
export function holdVectorKey(h: Harness, level: Level = "mldsa65", extra: Partial<SnapState> = {}): void {
  h.state = { seed: Array.from(vectorSeed(level), (b) => b.toString(16).padStart(2, "0")).join(""), ...extra };
}

export type { FakeChain };
export { privateKeyToAddress };
