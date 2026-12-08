import type { OnHomePageHandler, OnUserInputHandler } from "@metamask/snaps-sdk";
import { DialogType } from "@metamask/snaps-sdk";
import type { JSXElement } from "@metamask/snaps-sdk/jsx";
import { generatePrivateKey } from "viem/accounts";
import { makeChain } from "../../shared/pq/chain.ts";
import { App, type Deps, type Screen, type UserInput } from "./app.tsx";
import { makeRpc, providerFetch, type Eip1193 } from "./rpc.ts";
import type { SnapState } from "./state.ts";

// The Snap's home page in MetaMask is the whole product: create or restore a key, see the account and what to fund, and send. See app.tsx for what every button does.
const rpc = makeRpc(ethereum as unknown as Eip1193);
const chain = makeChain({ fetch: providerFetch(rpc) });

const store = {
  async load(): Promise<SnapState> {
    return ((await snap.request({ method: "snap_manageState", params: { operation: "get" } })) as unknown as SnapState | null) ?? {};
  },
  async save(state: SnapState): Promise<void> {
    // The state is plain JSON; a field left undefined would not be valid JSON.
    await snap.request({ method: "snap_manageState", params: { operation: "update", newState: JSON.parse(JSON.stringify(state)) } });
  },
};

const ui = (screen: Screen) => ({ ui: screen.ui, context: { ...screen.ctx } });

const makeApp = (): App => new App({
  store, rpc, chain,
  async confirm(content: JSXElement) { return (await snap.request({ method: "snap_dialog", params: { type: DialogType.Confirmation, content } })) === true; },
  async alert(content: JSXElement) { await snap.request({ method: "snap_dialog", params: { type: DialogType.Alert, content } }); },
  dialog: {
    create: async (screen) => (await snap.request({ method: "snap_createInterface", params: ui(screen) })) as string,
    // The dialog of an interface of the Snap's own: it stays until it is resolved (close) or the person closes it.
    show: async (id) => { await snap.request({ method: "snap_dialog", params: { id } }); },
    update: async (id, screen) => { await snap.request({ method: "snap_updateInterface", params: { id, ...ui(screen) } }); },
    close: async (id) => { await snap.request({ method: "snap_resolveInterface", params: { id, value: null } }); },
  },
  async notify(message: string) { await snap.request({ method: "snap_notify", params: { type: "inApp", message: message.slice(0, 48) } }); },
  randomBytes: (n) => crypto.getRandomValues(new Uint8Array(n)),
  newGasKey: () => generatePrivateKey(),
  now: () => Date.now(),
  sleep: (ms) => new Promise<void>((r) => setTimeout(r, ms)),
});

/**
 * Shows a screen on the interface a request came from. MetaMask deletes the home interface when a dialog opens over it (the home view unmounts),
 * so an update of an interface that is gone is dropped: it must never crash the Snap.
 */
const show = async (id: string, screen: Screen): Promise<void> => {
  try { await snap.request({ method: "snap_updateInterface", params: { id, ...ui(screen) } }); } catch { /* the interface is gone */ }
};

export const onHomePage: OnHomePageHandler = async () => {
  const screen = await makeApp().home();
  const id = await snap.request({ method: "snap_createInterface", params: ui(screen) });
  return { id };
};

export const onUserInput: OnUserInputHandler = async ({ id, event }) => {
  const screen = await makeApp().input(event as unknown as UserInput, id);
  if (screen) await show(id, screen);
};
