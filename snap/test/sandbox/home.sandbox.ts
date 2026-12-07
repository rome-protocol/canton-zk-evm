// The built Snap in MetaMask's Snap sandbox (@metamask/snaps-simulation, the engine of snaps-jest), against a fake Ostia node answering through MetaMask's provider.
// Every step is what the person does in MetaMask: open the Snap's home page, press buttons, type in fields, approve or reject the confirmation window. `npm run test:snap` builds the bundle first.
import { installSnap } from "@metamask/snaps-simulation";
import { entropyToMnemonic } from "@scure/bip39";
import { wordlist } from "@scure/bip39/wordlists/english.js";
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { readFileSync } from "node:fs";
import { accountAddress, keyFromSeed, phraseToSeed } from "../../src/account.ts";
import { makeRpc, providerFetch } from "../../src/rpc.ts";
import { makeChain } from "../../../shared/pq/chain.ts";
import { createFakeChain, type FakeChain } from "../fake-chain.ts";
import { allText, find } from "../helpers.ts";
import { serveSnap } from "./serve.ts";

const SNAP_PORT = Number(process.env.SNAP_SERVE_PORT ?? 18546);
const TROME = 10n ** 18n;
const RECIPIENT = "0x2222222222222222222222222222222222222222";

let server: Awaited<ReturnType<typeof serveSnap>>;
let fake: FakeChain;
const installed: Awaited<ReturnType<typeof installSnap>>[] = [];
beforeAll(async () => { server = await serveSnap(new URL("../..", import.meta.url).pathname, SNAP_PORT); });
afterAll(async () => { for (const s of installed) await s.close(); await server.close(); });
beforeEach(() => { fake = createFakeChain(); });

const dialogs: { content: string; answer: boolean }[] = [];
async function install(answer = true) {
  const snap = await installSnap(server.id as never);
  installed.push(snap);
  dialogs.length = 0;
  // The provider is MetaMask's: the simulation answers its eth_ calls from the fake node, and the confirmation window from `answer`.
  snap.mockJsonRpc((request) => {
    if (request.method === "snap_dialog") { dialogs.push({ content: allText((request.params as { content: never }).content), answer }); return answer; }
    if (request.method.startsWith("eth_") || request.method === "wallet_switchEthereumChain") return fake.request(request.method, (request.params as unknown[]) ?? []) as never;
    return undefined;
  });
  return snap;
}

type Ui = Awaited<ReturnType<Awaited<ReturnType<typeof install>>["onHomePage"]>>["getInterface"] extends () => infer R ? R : never;
const content = (ui: { content: unknown }) => allText(ui.content as never);
/** Presses a button (or submits a form) and gives the interface the Snap shows when it has finished: it watches every update the handler makes. */
async function press(ui: Ui, name: string): Promise<Ui> {
  let latest: Ui | undefined;
  let stop = false;
  void (async () => { let cur = ui; while (!stop) { const n = (await cur.waitForUpdate()) as Ui; latest = n; cur = n; } })();
  await ui.clickElement(name);
  await new Promise((r) => setTimeout(r, 20));
  stop = true;
  return latest ?? ui;
}

async function createKey(snap: Awaited<ReturnType<typeof install>>) {
  let ui = (await snap.onHomePage()).getInterface();
  ui = await press(ui, "new-key");
  const words = [...content(ui).matchAll(/(\d+)\. ([a-z]+)/g)].map((m) => m[2]!);
  expect(words).toHaveLength(24);
  ui = await press(ui, "words-written");
  const inputs = find(ui.content as never, (e) => e.type === "Input").map((e) => String(e.props.name));
  for (const name of inputs) await ui.typeInField(name, words[Number(name.slice(5)) - 1]!);
  ui = await press(ui, "check-submit");
  return { ui, words };
}

test("the manifest asks for the open permissions only", () => {
  const manifest = JSON.parse(readFileSync(new URL("../../snap.manifest.json", import.meta.url), "utf8")) as { initialPermissions: Record<string, unknown> };
  expect(Object.keys(manifest.initialPermissions).sort()).toEqual(["endowment:ethereum-provider", "endowment:page-home", "snap_dialog", "snap_manageState", "snap_notify"]);
});

test("the home page opens on the choice of a key, and nothing is created until the 24 words are checked", async () => {
  const snap = await install();
  const ui = (await snap.onHomePage()).getInterface();
  expect(content(ui)).toMatch(/Create a new quantum key/);
  expect(content(ui)).toMatch(/I already have my 24 words/);
  const shown = await press(ui, "new-key");
  expect(content(shown)).toMatch(/Write down your 24 words/);
  // Opening the home page again shows the choice again: the unchecked key was not kept.
  expect(content((await snap.onHomePage()).getInterface())).toMatch(/Create a new quantum key/);
});

test("creates a key with the 3-word check, shows the account, and sends from it with an ML-DSA-65 signature the chain accepts", async () => {
  const snap = await install();
  const { ui: home, words } = await createKey(snap);
  const phraseSeed = phraseToSeed(words.join(" "))!;
  const expected = await accountAddress(makeChain({ fetch: providerFetch(makeRpc({ request: ({ method, params }) => fake.request(method, params) })) }), keyFromSeed(phraseSeed));
  expect(content(home)).toMatch(/Your key is kept/);
  expect(content(home)).toContain(expected);

  // fund the gas address (shown on the page) and the account
  const gas = find(home.content as never, (e) => e.type === "Copyable").map((e) => String(e.props.value)).find((a) => a.toLowerCase() !== expected.toLowerCase())!;
  fake.fund(gas, TROME);
  fake.fund(expected, TROME);
  let ui = await press(home, "refresh");
  expect(content(ui)).toMatch(/Ready to send/);
  ui = await press(ui, "open-send");
  expect(content(ui)).toMatch(/Send from your quantum account/);
  await ui.selectInDropdown("asset", "native");
  await ui.typeInField("to", RECIPIENT);
  await ui.typeInField("amount", "0.1");
  const final = await press(ui, "send-submit");
  expect(dialogs).toHaveLength(1);
  expect(dialogs[0]!.content).toContain("ML-DSA-65 (quantum-safe)");
  expect(dialogs[0]!.content).toContain(RECIPIENT);
  const [tx] = fake.sentOfKind("handleOps");
  expect(tx).toBeDefined(); // the fake verified the 3,309-byte signature against the key in the init code
  expect(fake.st.deployed.has(expected.toLowerCase())).toBe(true);
  expect(content(final)).toMatch(/Sent/);
}, 120000);

test("rejecting the confirmation sends nothing", async () => {
  const snap = await install(false);
  const { ui: home } = await createKey(snap);
  const [account, gas] = find(home.content as never, (e) => e.type === "Copyable").map((e) => String(e.props.value));
  fake.fund(account!, TROME);
  fake.fund(gas!, TROME);
  let ui = await press(home, "refresh");
  ui = await press(ui, "open-send");
  await ui.typeInField("to", RECIPIENT);
  await ui.typeInField("amount", "0.1");
  const after = await press(ui, "send-submit");
  expect(content(after)).toMatch(/Cancelled/);
  expect(dialogs).toHaveLength(1);
  expect(fake.st.sent).toHaveLength(0);
  expect(fake.st.calls.some((c) => c.method === "eth_sendRawTransaction")).toBe(false);
}, 120000);

test("the key is kept in the Snap's state: opening the home page again shows the account, not the choice", async () => {
  const snap = await install();
  const { ui: first } = await createKey(snap);
  const account = find(first.content as never, (e) => e.type === "Copyable").map((e) => String(e.props.value))[0]!;
  const again = (await snap.onHomePage()).getInterface();
  expect(content(again)).toContain(account);
  expect(content(again)).not.toMatch(/Create a new quantum key/);
  // nothing secret is on the page
  expect(content(again)).not.toMatch(/Write down your 24 words/);
});

test("restoring the same 24 words gives the same account", async () => {
  const phrase = entropyToMnemonic(new Uint8Array(32).fill(5), wordlist);
  const snap = await install();
  let ui = (await snap.onHomePage()).getInterface();
  ui = await press(ui, "have-words");
  await ui.typeInField("phrase", phrase);
  ui = await press(ui, "import-submit");
  const expected = await accountAddress(makeChain({ fetch: providerFetch(makeRpc({ request: ({ method, params }) => fake.request(method, params) })) }), keyFromSeed(new Uint8Array(32).fill(5)));
  expect(content(ui)).toContain(expected);
});

test("on another network it asks to switch, and switches", async () => {
  const snap = await install();
  const { ui: home } = await createKey(snap);
  fake.st.chainId = 1;
  let ui = await press(home, "refresh");
  expect(content(ui)).toMatch(/Switch to Ostia TestNet/);
  ui = await press(ui, "switch-network");
  expect(content(ui)).toMatch(/Your quantum account/);
  expect(content(ui)).not.toMatch(/Switch to Ostia TestNet/);
});
