// The built Snap in MetaMask's Snap sandbox (@metamask/snaps-simulation, the engine of snaps-jest), against a fake Ostia node.
// Every call is the real keyring RPC message MetaMask or the companion page sends. `npm run test:snap` builds the bundle first, with the fake node's address in it.
import { installSnap } from "@metamask/snaps-simulation";
import { entropyToMnemonic } from "@scure/bip39";
import { wordlist } from "@scure/bip39/wordlists/english.js";
import { ml_dsa65 } from "@noble/post-quantum/ml-dsa.js";
import { hashTypedData, hexToBytes } from "viem";
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { startFakeNode, type FakeNode } from "./fake-node.ts";
import { serveSnap } from "./serve.ts";

const NODE_PORT = Number(process.env.FAKE_NODE_PORT ?? 18545);
const SNAP_PORT = Number(process.env.SNAP_SERVE_PORT ?? 18546);
const ORIGIN = "http://localhost:8000";
const DEAD = "0x000000000000000000000000000000000000dEaD";

let node: FakeNode, server: Awaited<ReturnType<typeof serveSnap>>;
const installed: Awaited<ReturnType<typeof installSnap>>[] = [];
beforeAll(async () => {
  node = await startFakeNode(NODE_PORT);
  server = await serveSnap(new URL("../..", import.meta.url).pathname, SNAP_PORT);
});
afterAll(async () => {
  for (const s of installed) await s.close();
  await server.close(); await node.close();
});
beforeEach(() => { node.state.nonce = 0n; node.state.deployed.clear(); node.state.estimate = null; node.state.requests.length = 0; });

async function install() {
  const snap = await installSnap(server.id as never);
  // The simulation has no keyring controller behind snap_manageAccounts (the event that tells MetaMask about the new account): answer it as MetaMask does when it accepts the account.
  snap.mockJsonRpc({ method: "snap_manageAccounts", result: null });
  installed.push(snap);
  return snap;
}

type Snap = Awaited<ReturnType<typeof install>>;
type Ui = { ok(value?: string): Promise<void>; cancel(): Promise<void> };
/** Sends a keyring request; `answer(ui)` handles the Snap's dialog, when there is one. */
async function keyring(snap: Snap, origin: string, method: string, params: unknown, answer?: (ui: Ui) => Promise<void>) {
  const pending = snap.onKeyringRequest((params === undefined ? { origin, method } : { origin, method, params }) as never);
  if (answer) await answer((await (pending as any).getInterface()) as Ui);
  return (await pending).response as { result?: any; error?: any };
}

const phraseOf = (byte: number) => entropyToMnemonic(new Uint8Array(32).fill(byte), wordlist);
const submit = (snap: Snap, account: string, method: string, params: unknown[]) =>
  keyring(snap, "metamask", "keyring_submitRequest", { id: "00000000-0000-4000-8000-000000000001", scope: "eip155:770101", account, origin: "https://swap.ostia.testnet.romeprotocol.xyz", request: { method, params } });

test("creates an account after the 24 words are shown and approved, and lists it", async () => {
  const snap = await install();
  let shown = "";
  const res = await keyring(snap, ORIGIN, "keyring_createAccount", { options: {} }, async (ui) => { shown = JSON.stringify(ui); await ui.ok(); });
  expect(res.result).toMatchObject({ type: "eip155:erc4337", scopes: ["eip155:770101"], methods: ["eth_prepareUserOperation", "eth_patchUserOperation", "eth_signUserOperation"] });
  expect(res.result.address).toMatch(/^0x[0-9a-fA-F]{40}$/);
  expect(shown).toContain("1. ");
  expect(shown).toContain("24. ");
  const list = await keyring(snap, ORIGIN, "keyring_listAccounts", undefined);
  expect(list.result).toHaveLength(1);
  expect(JSON.stringify(list.result)).not.toMatch(/seed/i);
});

test("creates nothing when the dialog is rejected", async () => {
  const snap = await install();
  const res = await keyring(snap, ORIGIN, "keyring_createAccount", { options: {} }, (ui) => ui.cancel());
  expect(res.error).toBeDefined();
  expect((await keyring(snap, ORIGIN, "keyring_listAccounts", undefined)).result).toEqual([]);
});

test("imports from the 24 words typed into the Snap's own dialog, to the same address every time", async () => {
  const phrase = phraseOf(3);
  const one = await keyring(await install(), ORIGIN, "keyring_createAccount", { options: { mode: "import" } }, (ui) => ui.ok(phrase));
  const snap2 = await install();
  const two = await keyring(snap2, ORIGIN, "keyring_createAccount", { options: { mode: "import" } }, (ui) => ui.ok(phrase));
  expect(one.result.address).toBe(two.result.address);
  const bad = await keyring(snap2, ORIGIN, "keyring_createAccount", { options: { mode: "import" } }, (ui) => ui.ok("not a phrase"));
  expect(bad.error).toBeDefined();
});

test("prepares the operation: execute callData, the first-use init code, the nonce, the reference gas, the bundler", async () => {
  const snap = await install();
  const created = await keyring(snap, ORIGIN, "keyring_createAccount", { options: { mode: "import" } }, (ui) => ui.ok(phraseOf(7)));
  const tx = { to: DEAD, value: "0xe8d4a51000", data: "0x" };
  const prep = await submit(snap, created.result.id, "eth_prepareUserOperation", [tx]);
  expect(prep.result.pending).toBe(false);
  const op = prep.result.result;
  expect(op.callData.startsWith("0xe9ae5c53")).toBe(true);
  expect(op.initCode.length).toBeGreaterThan(2 + 2 * (20 + 4 + 1952));
  expect(op.nonce).toBe("0x0");
  expect(op.bundlerUrl).toBe(`http://127.0.0.1:${NODE_PORT}/bundler`);
  expect(op.dummySignature).toHaveLength(2 + 2 * 3309);
  expect(node.state.requests.map((r) => r.method)).toEqual(expect.arrayContaining(["eth_call", "eth_getCode"]));
  expect(op.gasLimits.callGasLimit).toBe("0x30d40");

  node.state.deployed.add(created.result.address.toLowerCase());
  node.state.nonce = 1n;
  const again = (await submit(snap, created.result.id, "eth_prepareUserOperation", [tx])).result.result;
  expect(again.initCode).toBe("0x");
  expect(again.nonce).toBe("0x1");
  expect(again.gasLimits.verificationGasLimit).toBe("0x927c0");
});

test("signs the userOpHash with ML-DSA-65: 3,309 bytes that verify with the seed's key over the EntryPoint's EIP-712 hash", async () => {
  const publicKey = ml_dsa65.keygen(new Uint8Array(32).fill(5)).publicKey;
  const snap = await install();
  const account = (await keyring(snap, ORIGIN, "keyring_createAccount", { options: { mode: "import" } }, (ui) => ui.ok(phraseOf(5)))).result;
  const op = {
    sender: account.address, nonce: "0x1", initCode: "0x", callData: "0xe9ae5c53", callGasLimit: "0x30d40", verificationGasLimit: "0x927c0", preVerificationGas: "0x249f0",
    maxFeePerGas: "0x1e449a9414", maxPriorityFeePerGas: "0x174876e810", paymasterAndData: "0x", signature: "0x",
  };
  const signed = await submit(snap, account.id, "eth_signUserOperation", [op]);
  const sig = hexToBytes(signed.result.result);
  expect(sig.length).toBe(3309);
  const pad16 = (n: string) => BigInt(n).toString(16).padStart(32, "0");
  const hex32 = (hi: string, lo: string) => `0x${pad16(hi)}${pad16(lo)}` as const;
  const hash = hashTypedData({
    domain: { name: "ERC4337", version: "1", chainId: 770101, verifyingContract: "0x3727f1a34a72c573f3420713197e5df5e2cf19d2" },
    types: { PackedUserOperation: [
      { name: "sender", type: "address" }, { name: "nonce", type: "uint256" }, { name: "initCode", type: "bytes" }, { name: "callData", type: "bytes" },
      { name: "accountGasLimits", type: "bytes32" }, { name: "preVerificationGas", type: "uint256" }, { name: "gasFees", type: "bytes32" }, { name: "paymasterAndData", type: "bytes" }] },
    primaryType: "PackedUserOperation",
    message: { sender: op.sender as `0x${string}`, nonce: 1n, initCode: "0x", callData: op.callData as `0x${string}`, accountGasLimits: hex32(op.verificationGasLimit, op.callGasLimit), preVerificationGas: 0x249f0n, gasFees: hex32(op.maxPriorityFeePerGas, op.maxFeePerGas), paymasterAndData: "0x" },
  });
  expect(ml_dsa65.verify(sig, hexToBytes(hash), publicKey)).toBe(true);
  const patched = await submit(snap, account.id, "eth_patchUserOperation", [op]);
  expect(patched.result).toEqual({ pending: false, result: { paymasterAndData: "0x" } });
});

test("keeps dapps to the methods they need: no signing, no removing, no export, no update", async () => {
  const snap = await install();
  for (const method of ["keyring_submitRequest", "keyring_deleteAccount", "keyring_exportAccount", "keyring_updateAccount"]) {
    const res = await keyring(snap, ORIGIN, method, { id: "x", account: { id: "x" }, request: { method: "eth_signUserOperation", params: [] } });
    expect(res.error, method).toBeDefined();
  }
});

test("removes an account only when the person confirms, from MetaMask", async () => {
  const snap = await install();
  const created = await keyring(snap, ORIGIN, "keyring_createAccount", { options: {} }, (ui) => ui.ok());
  const id = created.result.id;
  const no = await keyring(snap, "metamask", "keyring_deleteAccount", { id }, (ui) => ui.cancel());
  expect(no.error).toBeDefined();
  expect((await keyring(snap, ORIGIN, "keyring_listAccounts", undefined)).result).toHaveLength(1);
  await keyring(snap, "metamask", "keyring_deleteAccount", { id }, (ui) => ui.ok());
  expect((await keyring(snap, ORIGIN, "keyring_listAccounts", undefined)).result).toEqual([]);
});
