// The Flask build of the Snap (npm run build:flask): its manifest against the npm package's, and the Swap page's three methods in MetaMask's Snap sandbox, called from the Swap page's origin.
// The sandbox calls the Snap's handler directly: MetaMask's own checks of the permission and of allowedOrigins are decided by the manifest (tested here and in test/package.test.ts), not by a call.
import { encodeFunctionData } from "viem";
import { entropyToMnemonic } from "@scure/bip39";
import { wordlist } from "@scure/bip39/wordlists/english.js";
import { existsSync, readFileSync } from "node:fs";
import { expect, test } from "vitest";
import { ROUTER, TOKENS, WTROME } from "../../src/config.ts";
import { ROUTER_ABI } from "../../src/router.ts";
import { encodeApprove } from "../../src/tokens.ts";
import { vectorAddress, vectorSeed } from "../harness.ts";
import { press, sandbox } from "./support.ts";

const ORIGIN = "https://swap.ostia.testnet.romeprotocol.xyz";
const TROME = 10n ** 18n;
const CC = TOKENS.find((t) => t.symbol === "CC")!.address;
const root = new URL("../..", import.meta.url).pathname;
const { box, install } = sandbox(`${root}.flask`, Number(process.env.SNAP_FLASK_PORT ?? 18547));
const read = (path: string) => readFileSync(`${root}${path}`, "utf8");
type Manifest = { initialPermissions: Record<string, unknown>; source: { shasum: string } } & Record<string, unknown>;
type Reply = { response: { result?: unknown; error?: { code: number; message: string; data?: { cause?: { code: number; message: string } } } } };

test("M-flask: the Flask manifest is the npm manifest with endowment:rpc for the Swap page's origin added, and the shasum that follows", () => {
  expect(existsSync(`${root}.flask/snap.manifest.json`)).toBe(true);
  const npm = JSON.parse(read("snap.manifest.json")) as Manifest, flask = JSON.parse(read(".flask/snap.manifest.json")) as Manifest;
  expect(flask.initialPermissions["endowment:rpc"]).toEqual({ allowedOrigins: [ORIGIN] }); // no dapps, no snaps: any website or Snap would pass otherwise
  const strip = (m: Manifest) => { const c = structuredClone(m); delete c.initialPermissions["endowment:rpc"]; c.source.shasum = ""; return c; };
  expect(strip(flask)).toEqual(strip(npm));
  expect(flask.source.shasum).not.toBe(npm.source.shasum);
  expect(Object.keys(flask.initialPermissions).sort()).toEqual(["endowment:ethereum-provider", "endowment:page-home", "endowment:rpc", "snap_dialog", "snap_manageState", "snap_notify"]);
});

test("M-flask: the Flask build is the same bundle, package.json and icon, and its folder is not committed", () => {
  expect(read(".flask/dist/bundle.js")).toBe(read("dist/bundle.js"));
  expect(read(".flask/package.json")).toBe(read("package.json"));
  expect(read(".flask/images/icon.svg")).toBe(read("images/icon.svg"));
  expect(read(".gitignore")).toMatch(/^\.flask$/m);
});

/** Installs the Snap and gives it the vector seed's key through its home page, as a person restores one. */
async function withKey() {
  const snap = await install();
  let ui = (await snap.onHomePage()).getInterface();
  ui = await press(ui, "have-words");
  await ui.typeInField("phrase", entropyToMnemonic(vectorSeed("mldsa65"), wordlist));
  await press(ui, "import-submit");
  return snap;
}
const request = (snap: Awaited<ReturnType<typeof install>>, method: string, params?: unknown) => snap.request({ origin: ORIGIN, method, ...(params === undefined ? {} : { params: params as never }) }) as Promise<Reply>;
const approve = { to: CC, value: "0x0", data: encodeApprove(ROUTER, 10n ** 10n) };
const swap = () => ({ to: ROUTER, value: "0x0", data: encodeFunctionData({ abi: ROUTER_ABI, functionName: "swapExactTokensForETH", args: [10n ** 10n, 1n, [CC, WTROME], vectorAddress("mldsa65"), 1_700_001_200n] }) });

test("S-flask: account gives the address and the level of the key; version gives the package's version", async () => {
  const snap = await withKey();
  expect((await request(snap, "account")).response.result).toEqual({ address: vectorAddress("mldsa65"), level: "mldsa65" });
  expect((await request(snap, "version")).response.result).toEqual({ version: JSON.parse(read("package.json")).version });
  expect((await request(snap, "sign")).response.error?.message).toMatch(/not found|does not exist/i);
});

test("S-flask: account is an error in plain words when the Snap holds no key", async () => {
  const snap = await install();
  expect(JSON.stringify((await request(snap, "account")).response.error)).toMatch(/holds no key/);
});

test("S-flask: sendCalls shows the review, and on Approve gives the hash of ONE 0x06 transaction that the fake node checked: the signature, the sender, the approve flagged atomic", async () => {
  const snap = await withKey();
  box.fake.fund(vectorAddress("mldsa65"), TROME);
  box.fake.setToken(CC, vectorAddress("mldsa65"), 50n * 10n ** 10n);
  const calls = [approve, swap()];
  const reply = await request(snap, "sendCalls", { calls });
  const [tx] = box.fake.st.sent;
  expect(reply.response.result).toEqual({ hash: tx!.hash });
  expect(box.fake.st.sent).toHaveLength(1);
  expect(tx!.frame!.sender).toBe(vectorAddress("mldsa65").toLowerCase());
  expect(tx!.frame!.frames.filter((f) => f.mode === 2).map((f) => f.flags)).toEqual([4, 0]);
  expect(box.dialogs).toHaveLength(1);
  expect(box.dialogs[0]).toMatch(/Approval/);
  expect(box.dialogs[0]).toMatch(/Swap\nYou pay\n1 CC/);
}, 60000);

test("S-flask: Reject sends nothing and is the user-rejected error, 4001", async () => {
  const snap = await withKey();
  box.fake.fund(vectorAddress("mldsa65"), TROME);
  box.answer = false;
  const reply = await request(snap, "sendCalls", { calls: [approve] });
  expect(reply.response.error?.data?.cause?.code ?? reply.response.error?.code).toBe(4001);
  expect(box.fake.st.sent).toHaveLength(0);
}, 60000);

test("S-flask: bad params are an invalid-params error, with no dialog", async () => {
  const snap = await withKey();
  const reply = await request(snap, "sendCalls", { calls: [] });
  expect(reply.response.error?.data?.cause?.code ?? reply.response.error?.code).toBe(-32602);
  expect(box.dialogs).toHaveLength(0);
});
