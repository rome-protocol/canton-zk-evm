// What the sandbox tests share: a built Snap served from a folder, installed in MetaMask's Snap sandbox (@metamask/snaps-simulation, the engine of snaps-jest) with a fake Ostia node as its provider.
import { installSnap } from "@metamask/snaps-simulation";
import { afterAll, beforeAll, beforeEach } from "vitest";
import { createFakeChain, type FakeChain } from "../fake-chain.ts";
import { allText } from "../helpers.ts";
import { serveSnap } from "./serve.ts";

export type Installed = Awaited<ReturnType<typeof installSnap>>;

/** Serves `root` (the built Snap) for the tests of one file, and gives each test a new fake node. `answer` is what the person presses in a confirmation. */
export function sandbox(root: string, port: number) {
  const box = { fake: createFakeChain(), dialogs: [] as string[], answer: true, server: undefined as unknown as Awaited<ReturnType<typeof serveSnap>>, installed: [] as Installed[] };
  beforeAll(async () => { box.server = await serveSnap(root, port); });
  afterAll(async () => { for (const s of box.installed) await s.close(); await box.server.close(); });
  beforeEach(() => { box.fake = createFakeChain(); box.answer = true; box.dialogs.length = 0; });

  async function install(): Promise<Installed> {
    const snap = await installSnap(box.server.id as never);
    box.installed.push(snap);
    // The provider is MetaMask's: the simulation answers its eth_ calls from the fake node, and a plain confirmation from `answer`.
    snap.mockJsonRpc((request) => {
      if (request.method === "snap_dialog" && (request.params as { content?: unknown }).content !== undefined) { box.dialogs.push(allText((request.params as { content: never }).content)); return box.answer; }
      if (request.method.startsWith("eth_") || request.method === "wallet_switchEthereumChain") return box.fake.request(request.method, (request.params as unknown[]) ?? []) as never;
      return undefined;
    });
    return snap;
  }
  return { box, install };
}

export type Home = Awaited<ReturnType<Installed["onHomePage"]>>["getInterface"] extends () => infer R ? R : never;
export const content = (ui: { content: unknown }) => allText(ui.content as never);
/** Presses a button (or submits a form) and gives the interface the Snap shows when it has finished: it watches every update the handler makes. */
export async function press(ui: Home, name: string): Promise<Home> {
  let latest: Home | undefined;
  let stop = false;
  void (async () => { let cur = ui; while (!stop) { const n = (await cur.waitForUpdate()) as Home; latest = n; cur = n; } })();
  await ui.clickElement(name);
  await new Promise((r) => setTimeout(r, 20));
  stop = true;
  return latest ?? ui;
}
