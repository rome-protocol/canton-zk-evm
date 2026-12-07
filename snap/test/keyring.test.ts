import { EthAccountType, EthMethod, KeyringEvent, type KeyringRequest } from "@metamask/keyring-api";
import { getAddress, hexToBytes, keccak256, type Address, type Hex } from "viem";
import { describe, expect, it } from "vitest";
import { ml_dsa65 } from "@noble/post-quantum/ml-dsa.js";
import { keyFromSeed, toHex } from "../../shared/pq/signer.ts";
import { seedToPhrase } from "../../shared/pq/phrase.ts";
import type { Chain } from "../src/chain.ts";
import { BUNDLER_URL, ENTRY_POINT, FACTORY, GAS, SCOPE } from "../src/config.ts";
import { EMPTY_STATE, PqKeyring, uuid4, type Deps, type State } from "../src/keyring.ts";
import { DUMMY_SIGNATURE, initCodeFor, packUserOp, userOpHash, type UserOp } from "../src/userop.ts";

const CREATOR = getAddress("0x1111111111111111111111111111111111111111");
const RECIPIENT = "0x000000000000000000000000000000000000dEaD";

/** An address that is a function of the creator and the key, as the factory's is. */
const fakeAddress = (creator: Address, pk: Hex): Address => getAddress(`0x${keccak256(`0x${creator.slice(2)}${pk.slice(2)}`).slice(26)}`);

function fakeChain(over: Partial<{ deployed: boolean; nonce: bigint; estimate: bigint | null }> = {}): Chain & { calls: string[] } {
  const calls: string[] = [];
  return {
    calls,
    async senderCreator() { calls.push("senderCreator"); return CREATOR; },
    async computeAddress(creator, pk) { calls.push("computeAddress"); return fakeAddress(creator, pk); },
    async nonce() { return over.nonce ?? 0n; },
    async hasCode() { return over.deployed ?? false; },
    async estimateCall() { return over.estimate === undefined ? null : over.estimate; },
  };
}

function harness(opts: { chain?: Chain; confirmPhrase?: boolean; phrase?: string | null; confirmRemove?: boolean; seeds?: number[] } = {}) {
  let state: State = EMPTY_STATE;
  const events: { event: KeyringEvent; data: Record<string, unknown> }[] = [];
  const shown: string[] = [];
  let counter = 0;
  const seeds = opts.seeds ?? [1, 2, 3, 4, 5, 6];
  const deps: Deps = {
    chain: opts.chain ?? fakeChain(),
    load: async () => state,
    save: async (s) => { state = s; },
    showNewPhrase: async (p) => { shown.push(p); return opts.confirmPhrase ?? true; },
    askPhrase: async () => opts.phrase ?? null,
    confirmRemove: async () => opts.confirmRemove ?? true,
    randomBytes: (n) => new Uint8Array(n).fill(seeds[counter++ % seeds.length]!),
    emit: async (event, data) => { events.push({ event, data }); },
  };
  return { keyring: new PqKeyring(deps), events, shown, getState: () => state, deps };
}

const req = (account: string, method: string, params: unknown[]): KeyringRequest => ({ id: "00000000-0000-4000-8000-000000000001", scope: "", account, request: { method, params } } as KeyringRequest);

describe("createAccount", () => {
  it("makes one ERC-4337 account from a new seed, shows its 24 words once, and keeps no seed in the account object", async () => {
    const h = harness();
    const account = await h.keyring.createAccount();
    expect(account.type).toBe(EthAccountType.Erc4337);
    expect(account.scopes).toEqual([SCOPE]);
    expect(account.methods).toEqual([EthMethod.PrepareUserOperation, EthMethod.PatchUserOperation, EthMethod.SignUserOperation]);
    expect(h.shown).toHaveLength(1);
    expect(h.shown[0]!.split(" ")).toHaveLength(24);
    const seed = new Uint8Array(32).fill(1);
    expect(h.shown[0]).toBe(seedToPhrase(seed));
    // the address: factory.computeAddress(senderCreator, publicKey), the init-code route (no ECDSA transaction)
    expect(account.address).toBe(fakeAddress(CREATOR, toHex(keyFromSeed(seed).publicKey)));
    const json = JSON.stringify(account);
    expect(json).not.toContain("01".repeat(32));
    expect(json).not.toContain(h.shown[0]!.split(" ")[0]! + " ");
    expect(h.events).toHaveLength(1);
    expect(h.events[0]!.event).toBe(KeyringEvent.AccountCreated);
    expect(await h.keyring.listAccounts()).toEqual([account]);
    expect(await h.keyring.getAccount(account.id)).toEqual(account);
    expect(h.getState().accounts[account.id]!.seed).toBe("01".repeat(32));
  });

  it("creates nothing when the 24 words are not confirmed", async () => {
    const h = harness({ confirmPhrase: false });
    await expect(h.keyring.createAccount()).rejects.toThrow(/not confirmed/);
    expect(h.getState()).toEqual(EMPTY_STATE);
    expect(h.events).toHaveLength(0);
  });

  it("imports from the phrase, to the same address as the account the phrase was shown for", async () => {
    const a = harness();
    const created = await a.keyring.createAccount();
    const b = harness({ phrase: ` ${a.shown[0]!.toUpperCase()} ` });
    const imported = await b.keyring.createAccount({ mode: "import" });
    expect(imported.address).toBe(created.address);
    expect(b.shown).toHaveLength(0);
  });

  it("refuses a bad phrase, a cancelled import and an unknown mode", async () => {
    await expect(harness({ phrase: "abandon abandon" }).keyring.createAccount({ mode: "import" })).rejects.toThrow(/24 words/);
    await expect(harness({ phrase: null }).keyring.createAccount({ mode: "import" })).rejects.toThrow(/cancelled/);
    await expect(harness().keyring.createAccount({ mode: "x" })).rejects.toThrow(/Unknown mode/);
  });

  // MetaMask drops the account from its list even when the Snap's keyring_deleteAccount throws (a rejected dialog), while the seed stays here.
  it("announces the stored account again when the same words are imported, so a rejected removal can be undone", async () => {
    const a = harness();
    const created = await a.keyring.createAccount();
    await expect(a.keyring.deleteAccount(created.id)).resolves.toBeUndefined();
    const h = harness({ confirmRemove: false, phrase: a.shown[0]! });
    const first = await h.keyring.createAccount();
    await expect(h.keyring.deleteAccount(first.id)).rejects.toThrow(/not removed/);
    expect(h.getState().accounts[first.id]!.seed).toBe("01".repeat(32));
    const eventsBefore = h.events.length;
    const again = await h.keyring.createAccount({ mode: "import" });
    expect(again).toEqual(first);
    expect(h.events).toHaveLength(eventsBefore + 1);
    expect(h.events.at(-1)!.event).toBe(KeyringEvent.AccountCreated);
    expect((h.events.at(-1)!.data.account as { id: string }).id).toBe(first.id);
    expect(Object.keys(h.getState().accounts)).toEqual([first.id]);
  });

  it("says so when MetaMask refuses the stored account again (it is still listed there)", async () => {
    const h = harness({ phrase: seedToPhrase(new Uint8Array(32).fill(1)) });
    await h.keyring.createAccount({ mode: "import" });
    h.deps.emit = async () => { throw new Error("Account address already exists"); };
    await expect(h.keyring.createAccount({ mode: "import" })).rejects.toThrow(/already in this Snap.*already exists/);
    expect(Object.keys(h.getState().accounts)).toHaveLength(1);
  });

  it("makes version-4 UUIDs", () => {
    expect(uuid4(new Uint8Array(16).fill(255))).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
  });
});

describe("prepareUserOperation", () => {
  const tx = { to: RECIPIENT, value: "0xe8d4a51000", data: "0x" };

  it("returns the account's execute, the nonce, the reference gas, the init code while the account has no code, the bundler URL and a dummy signature of the real size", async () => {
    const h = harness();
    const account = await h.keyring.createAccount();
    const res = await h.keyring.submitRequest(req(account.id, EthMethod.PrepareUserOperation, [tx]));
    expect(res.pending).toBe(false);
    const op = (res as unknown as { result: unknown }).result as { nonce: string; initCode: string; callData: string; dummySignature: string; dummyPaymasterAndData: string; bundlerUrl: string; gasLimits: Record<string, string> };
    expect(op.callData).toMatch(/^0xe9ae5c53/);
    expect(op.callData).toContain("000000000000000000000000000000000000dead000000000000000000000000000000000000000000000000000000e8d4a51000");
    expect(op.nonce).toBe("0x0");
    expect(op.initCode).toBe(initCodeFor(FACTORY, toHex(keyFromSeed(new Uint8Array(32).fill(1)).publicKey)));
    expect(op.dummyPaymasterAndData).toBe("0x");
    expect(op.dummySignature).toBe(DUMMY_SIGNATURE);
    expect(op.bundlerUrl).toBe(BUNDLER_URL);
    expect(op.gasLimits).toEqual({ callGasLimit: `0x${GAS.call.toString(16)}`, verificationGasLimit: `0x${GAS.verificationCreate.toString(16)}`, preVerificationGas: `0x${GAS.preVerificationCreate.toString(16)}` });
  });

  it("leaves the init code out once the account exists, and uses the reference gas and the chain's nonce", async () => {
    const h = harness({ chain: fakeChain({ deployed: true, nonce: 7n }) });
    const account = await h.keyring.createAccount();
    const op = ((await h.keyring.submitRequest(req(account.id, EthMethod.PrepareUserOperation, [tx]))) as unknown as { result: { nonce: string; initCode: string; gasLimits: Record<string, string> } }).result;
    expect(op.nonce).toBe("0x7");
    expect(op.initCode).toBe("0x");
    expect(op.gasLimits).toEqual({ callGasLimit: "0x30d40", verificationGasLimit: "0x927c0", preVerificationGas: "0x249f0" });
  });

  it("gives a big inner call its estimate with a margin, never less than the 200,000 call gas floor", async () => {
    const h = harness({ chain: fakeChain({ deployed: true, estimate: 400_000n }) });
    const account = await h.keyring.createAccount();
    const op = ((await h.keyring.submitRequest(req(account.id, EthMethod.PrepareUserOperation, [{ ...tx, data: "0x12345678" }]))) as unknown as { result: { gasLimits: { callGasLimit: string } } }).result;
    expect(BigInt(op.gasLimits.callGasLimit)).toBe(400_000n * 13n / 10n + 80_000n);
    const small = harness({ chain: fakeChain({ deployed: true, estimate: 21_000n }) });
    const a2 = await small.keyring.createAccount();
    const op2 = ((await small.keyring.submitRequest(req(a2.id, EthMethod.PrepareUserOperation, [tx]))) as unknown as { result: { gasLimits: { callGasLimit: string } } }).result;
    expect(BigInt(op2.gasLimits.callGasLimit)).toBe(GAS.call);
  });

  it("refuses more than one transaction, a missing recipient, a bad value and bad data", async () => {
    const h = harness();
    const account = await h.keyring.createAccount();
    const go = (params: unknown[]) => h.keyring.submitRequest(req(account.id, EthMethod.PrepareUserOperation, params));
    await expect(go([tx, tx])).rejects.toThrow(/One transaction/);
    await expect(go([{ value: "0x1" }])).rejects.toThrow(/recipient/);
    await expect(go([{ ...tx, value: "12" }])).rejects.toThrow(/value/);
    await expect(go([{ ...tx, data: "0xabc" }])).rejects.toThrow(/hex bytes/);
  });
});

describe("patchUserOperation and signUserOperation", () => {
  const unsigned = (sender: string, over: Partial<UserOp> = {}): UserOp => ({
    sender, nonce: "0x0", initCode: "0x", callData: "0xe9ae5c53", callGasLimit: "0x30d40", verificationGasLimit: "0x927c0", preVerificationGas: "0x249f0",
    maxFeePerGas: "0x1e449a9414", maxPriorityFeePerGas: "0x174876e810", paymasterAndData: "0x", signature: DUMMY_SIGNATURE, ...over,
  });

  it("patches with no paymaster", async () => {
    const h = harness();
    const account = await h.keyring.createAccount();
    const res = await h.keyring.submitRequest(req(account.id, EthMethod.PatchUserOperation, [unsigned(account.address)]));
    expect(res).toEqual({ pending: false, result: { paymasterAndData: "0x" } });
  });

  it("signs the EntryPoint's userOpHash with the seed's ML-DSA-65 key: 3,309 bytes the key's public half verifies", async () => {
    const h = harness();
    const account = await h.keyring.createAccount();
    const op = unsigned(account.address);
    const res = (await h.keyring.submitRequest(req(account.id, EthMethod.SignUserOperation, [op]))) as unknown as { pending: boolean; result: string };
    expect(res.pending).toBe(false);
    const hash = userOpHash(packUserOp({ ...op, signature: "0x" }), ENTRY_POINT, 770101);
    const sig = hexToBytes(res.result as Hex);
    expect(sig.length).toBe(3309);
    expect(ml_dsa65.verify(sig, hexToBytes(hash), keyFromSeed(new Uint8Array(32).fill(1)).publicKey)).toBe(true);
  });

  it("signs a first operation whose init code is the account's own, and only that init code", async () => {
    const h = harness();
    const account = await h.keyring.createAccount();
    const own = initCodeFor(FACTORY, toHex(keyFromSeed(new Uint8Array(32).fill(1)).publicKey));
    await expect(h.keyring.submitRequest(req(account.id, EthMethod.SignUserOperation, [unsigned(account.address, { initCode: own })]))).resolves.toMatchObject({ pending: false });
    const other = initCodeFor(FACTORY, toHex(keyFromSeed(new Uint8Array(32).fill(2)).publicKey));
    await expect(h.keyring.submitRequest(req(account.id, EthMethod.SignUserOperation, [unsigned(account.address, { initCode: other })]))).rejects.toThrow(/init code/);
  });

  it("refuses an operation of another sender, one with a paymaster, and a missing operation", async () => {
    const h = harness();
    const account = await h.keyring.createAccount();
    const go = (params: unknown[]) => h.keyring.submitRequest(req(account.id, EthMethod.SignUserOperation, params));
    await expect(go([unsigned(RECIPIENT)])).rejects.toThrow(/not from this account/);
    await expect(go([unsigned(account.address, { paymasterAndData: `0x${"11".repeat(20)}` })])).rejects.toThrow(/paymaster/);
    await expect(go([])).rejects.toThrow(/missing/);
  });
});

describe("the rest of the keyring", () => {
  it("refuses a method it does not have, and an unknown account", async () => {
    const h = harness();
    const account = await h.keyring.createAccount();
    await expect(h.keyring.submitRequest(req(account.id, "personal_sign", ["0x00", account.address]))).rejects.toThrow(/not supported/i);
    await expect(h.keyring.submitRequest(req("00000000-0000-4000-8000-0000000000ff", EthMethod.PatchUserOperation, []))).rejects.toThrow(/not found/);
  });

  it("filters chains to Ostia TestNet, refuses an update, and removes the seed only on confirmation", async () => {
    const h = harness({ confirmRemove: false });
    const account = await h.keyring.createAccount();
    expect(await h.keyring.filterAccountChains(account.id, ["eip155:1", SCOPE])).toEqual([SCOPE]);
    await expect(h.keyring.updateAccount()).rejects.toThrow(/cannot be changed/);
    await expect(h.keyring.deleteAccount(account.id)).rejects.toThrow(/not removed/);
    expect(Object.keys(h.getState().accounts)).toEqual([account.id]);
    const h2 = harness();
    const a2 = await h2.keyring.createAccount();
    await h2.keyring.deleteAccount(a2.id);
    expect(h2.getState().accounts).toEqual({});
    await expect(h2.keyring.deleteAccount(a2.id)).resolves.toBeUndefined();
  });

  it("has no export method: the seed never leaves", () => {
    expect((new PqKeyring(harness().deps) as unknown as Record<string, unknown>).exportAccount).toBeUndefined();
  });
});
