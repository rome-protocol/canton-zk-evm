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

const makeApp = (update: Deps["update"]): App => new App({
  store, rpc, chain, update,
  async confirm(content: JSXElement) { return (await snap.request({ method: "snap_dialog", params: { type: DialogType.Confirmation, content } })) === true; },
  async alert(content: JSXElement) { await snap.request({ method: "snap_dialog", params: { type: DialogType.Alert, content } }); },
  async notify(message: string) { await snap.request({ method: "snap_notify", params: { type: "inApp", message: message.slice(0, 48) } }); },
  randomBytes: (n) => crypto.getRandomValues(new Uint8Array(n)),
  newGasKey: () => generatePrivateKey(),
  now: () => Date.now(),
  sleep: (ms) => new Promise<void>((r) => setTimeout(r, ms)),
});

const show = (id: string, screen: Screen) => snap.request({ method: "snap_updateInterface", params: { id, ui: screen.ui, context: { ...screen.ctx } } });

export const onHomePage: OnHomePageHandler = async () => {
  const screen = await makeApp(async () => undefined).home();
  const id = await snap.request({ method: "snap_createInterface", params: { ui: screen.ui, context: { ...screen.ctx } } });
  return { id };
};

export const onUserInput: OnUserInputHandler = async ({ id, event }) => {
  const app = makeApp((screen) => show(id, screen).then(() => undefined));
  const screen = await app.input(event as unknown as UserInput);
  if (screen) await show(id, screen);
};
