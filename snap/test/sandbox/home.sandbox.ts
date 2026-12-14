// The npm build of the Snap in MetaMask's Snap sandbox, against a fake Ostia node answering through MetaMask's provider.
// Every step is what the person does in MetaMask: open the Snap's home page, press buttons, type in fields, approve or reject in MetaMask's confirmation. `npm run test:snap` builds the bundle first.
// The fake node reads each 0x06 transaction it is given with the explorer's reader (explorer/server/frame-tx.ts), checks its static rules, fee terms and nonce, and verifies the ML-DSA signature over the signature hash.
import { entropyToMnemonic } from "@scure/bip39";
import { wordlist } from "@scure/bip39/wordlists/english.js";
import { decodeFunctionData, formatUnits, type Hex } from "viem";
import { readFileSync } from "node:fs";
import { expect, test } from "vitest";
import { directAddress, directKey } from "../../../shared/pq/frame.ts";
import { ROUTER, TOKENS, WTROME } from "../../src/config.ts";
import { ROUTER_ABI } from "../../src/router.ts";
import { phraseToSeed } from "../../src/seed.ts";
import { vectorAddress, vectorSeed } from "../harness.ts";
import { allText, find } from "../helpers.ts";
import { content, press, sandbox } from "./support.ts";

const TROME = 10n ** 18n;
const RECIPIENT = "0x2222222222222222222222222222222222222222";
const CC = TOKENS.find((t) => t.symbol === "CC")!.address;
const { box, install } = sandbox(new URL("../..", import.meta.url).pathname, Number(process.env.SNAP_SERVE_PORT ?? 18546));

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

/** The 0x06 transactions the fake node was given. */
const frames = () => box.fake.st.sent.filter((t) => t.kind === "frame");

test("the manifest asks for the open permissions only (the npm build)", () => {
  const manifest = JSON.parse(readFileSync(new URL("../../snap.manifest.json", import.meta.url), "utf8")) as { initialPermissions: Record<string, unknown> };
  expect(Object.keys(manifest.initialPermissions).sort()).toEqual(["endowment:ethereum-provider", "endowment:page-home", "snap_dialog", "snap_manageState", "snap_notify"]);
});

test("the home page opens on the choice of a key, and nothing is created until the 24 words are checked", async () => {
  const snap = await install();
  const ui = (await snap.onHomePage()).getInterface();
  expect(content(ui)).toMatch(/Create a new quantum key/);
  expect(content(ui)).toMatch(/I already have my 24 words/);
  expect(content(await press(ui, "new-key"))).toMatch(/Write down your 24 words/);
  expect(content((await snap.onHomePage()).getInterface())).toMatch(/Create a new quantum key/); // the unchecked key was not kept
});

test("creates a key with the 3-word check and shows its account at once, from the key alone", async () => {
  const snap = await install();
  const { ui, words } = await createKey(snap);
  const seed = phraseToSeed(words.join(" "))!;
  const expected = directAddress("mldsa65", directKey(seed, "mldsa65").publicKey);
  expect(content(ui)).toMatch(/Your key is kept/);
  expect(content(ui)).toContain(expected);
  expect(content(ui)).toMatch(/Fund the account first/);
  expect(content(ui)).not.toMatch(/gas address/i);
});

test("sends tROME from the account as a type 0x06 transaction: nonce 0 carries the deploy frame, nonce 1 none; the signature, the sender and the fee terms are checked by the fake node, and the fee is the one reviewed", async () => {
  const snap = await install();
  const { ui: home, words } = await createKey(snap);
  const account = directAddress("mldsa65", directKey(phraseToSeed(words.join(" "))!, "mldsa65").publicKey);
  box.fake.fund(account, TROME);
  let ui = await press(home, "refresh");
  expect(content(ui)).toMatch(/Ready to send/);
  ui = await press(ui, "open-send");
  expect(content(ui)).toMatch(/Send from your quantum account/);
  for (const amount of ["0.1", "0.2"]) {
    await ui.typeInField("to", RECIPIENT);
    await ui.typeInField("amount", amount);
    await ui.clickElement("send-submit"); // the confirmation is MetaMask's own: the mock answers it, and the home page is gone after it
    await new Promise((r) => setTimeout(r, 20));
    ui = await (async () => { const h = (await snap.onHomePage()).getInterface(); return press(h, "open-send"); })();
  }
  expect(box.dialogs).toHaveLength(2);
  expect(box.dialogs[0]).toContain(RECIPIENT);
  expect(box.dialogs[0]).toMatch(/Signature\nML-DSA-65 \(post-quantum\)/);
  const [first, second] = frames();
  expect(first!.frame!.frames.map((f) => f.mode)).toEqual([3, 0, 1, 2]);
  expect(second!.frame!.frames.map((f) => f.mode)).toEqual([3, 1, 2]);
  expect([first!.frame!.nonce, second!.frame!.nonce]).toEqual([0n, 1n]);
  expect(first!.frame!.sender).toBe(account.toLowerCase());
  expect(box.dialogs[0]).toContain(`Network fee up to\n${formatUnits(first!.frame!.maxFee, 18)} tROME`);
  expect(box.fake.st.sent.every((t) => t.kind === "frame")).toBe(true); // no other transaction: no gas key
  expect(content((await snap.onHomePage()).getInterface())).toMatch(/Your last send went through/);
}, 120000);

test("a swap is the approve and the swap in ONE transaction, the approve flagged atomic, with the router's quote less the slippage", async () => {
  const snap = await install();
  const { ui: home, words } = await createKey(snap);
  const account = directAddress("mldsa65", directKey(phraseToSeed(words.join(" "))!, "mldsa65").publicKey);
  box.fake.fund(account, TROME);
  box.fake.setToken(CC, account, 50n * 10n ** 10n);
  box.fake.st.pools.set(`${CC},${WTROME}`.toLowerCase(), 5n);
  const ui = await press(home, "open-swap");
  expect(content(ui)).toMatch(/Swap from your quantum account/);
  await ui.selectInDropdown("from", CC);
  await ui.selectInDropdown("to", "native");
  await ui.typeInField("amount", "2");
  await ui.clickElement("swap-submit");
  await new Promise((r) => setTimeout(r, 20));
  expect(frames()).toHaveLength(1);
  const calls = frames()[0]!.frame!.frames.filter((f) => f.mode === 2);
  expect(calls.map((f) => [f.target, f.flags])).toEqual([[CC.toLowerCase(), 4], [ROUTER, 0]]);
  expect(decodeFunctionData({ abi: ROUTER_ABI, data: `0x${Buffer.from(calls[1]!.data).toString("hex")}` as Hex }).functionName).toBe("swapExactTokensForETH");
  expect(box.dialogs[0]).toMatch(/Approval/);
  expect(box.dialogs[0]).toMatch(/Swap\nYou pay\n2 CC/);
}, 120000);

test("rejecting the confirmation sends nothing", async () => {
  box.answer = false;
  const snap = await install();
  const { ui: home, words } = await createKey(snap);
  const account = directAddress("mldsa65", directKey(phraseToSeed(words.join(" "))!, "mldsa65").publicKey);
  box.fake.fund(account, TROME);
  let ui = await press(home, "open-send");
  await ui.typeInField("to", RECIPIENT);
  await ui.typeInField("amount", "0.1");
  await ui.clickElement("send-submit");
  await new Promise((r) => setTimeout(r, 20));
  expect(box.dialogs).toHaveLength(1);
  expect(box.fake.st.sent).toHaveLength(0);
  expect(box.fake.st.calls.some((c) => c.method === "eth_sendRawTransaction")).toBe(false);
  ui = (await snap.onHomePage()).getInterface();
  expect(content(ui)).not.toMatch(/Your last send/);
}, 60000);

test("the key is kept in the Snap's state: opening the home page again shows the account, not the choice; the other level is the same words' account", async () => {
  const snap = await install();
  const { ui: first } = await createKey(snap);
  const account = find(first.content as never, (e) => e.type === "Copyable").map((e) => String(e.props.value))[0]!;
  const again = (await snap.onHomePage()).getInterface();
  expect(content(again)).toContain(account);
  expect(content(again)).not.toMatch(/Create a new quantum key/);
  expect(content(again)).not.toMatch(/Write down your 24 words/);
  expect(content(await press(again, "level-mldsa87"))).not.toContain(account);
});

test("restoring the same 24 words gives the same account", async () => {
  const phrase = entropyToMnemonic(vectorSeed("mldsa65"), wordlist);
  const snap = await install();
  let ui = (await snap.onHomePage()).getInterface();
  ui = await press(ui, "have-words");
  await ui.typeInField("phrase", phrase);
  ui = await press(ui, "import-submit");
  expect(content(ui)).toContain(vectorAddress("mldsa65"));
});

test("on another network it asks to switch, and switches", async () => {
  const snap = await install();
  const { ui: home } = await createKey(snap);
  box.fake.st.chainId = 1;
  let ui = await press(home, "refresh");
  expect(content(ui)).toMatch(/Switch to Ostia TestNet/);
  ui = await press(ui, "switch-network");
  expect(content(ui)).toMatch(/Your quantum account/);
  expect(content(ui)).not.toMatch(/Switch to Ostia TestNet/);
});

test("removing the key asks in a plain confirmation, shows nothing on the home page after it, and the next home page offers a new key", async () => {
  const snap = await install();
  const { ui: home } = await createKey(snap);
  const before = box.dialogs.length;
  await home.clickElement("remove-key"); // the Snap must not touch the interface the confirmation opened over
  expect(box.dialogs).toHaveLength(before + 1);
  expect(box.dialogs[before]).toMatch(/24 words bring it back/);
  expect(content((await snap.onHomePage()).getInterface())).toMatch(/Create a new quantum key/);
}, 60000);

test("the handler is in the same bundle, so the version filed with MetaMask later differs by its manifest only: it answers the version", async () => {
  const snap = await install();
  const response = (await snap.request({ origin: "https://swap.ostia.testnet.romeprotocol.xyz", method: "version" })) as unknown as { response: { result: { version: string } } };
  expect(response.response.result.version).toBe(JSON.parse(readFileSync(new URL("../../package.json", import.meta.url), "utf8")).version);
});
