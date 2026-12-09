import { describe, expect, it } from "vitest";
import { encodeFunctionData } from "viem";
import { RethError } from "../reth.ts";
import { ACCOUNT_CREATED, quantumFor, USER_OPERATION_EVENT } from "../quantum.ts";
import { REAL } from "../signature.test.ts";
import { CACHE_CONTROL } from "./cache.ts";
import { REST_FIELDS as F } from "./fields.ts";
import { SIGNATURE_OPS_MAX, signatureRoutes } from "./signature-routes.ts";

const d = quantumFor(770101)!;
const HASH = REAL.transaction.hash!;
const ACCOUNT = "0x7b11297ea5195536935b54c789e7bcb6ab5b8e9a";
const keys = (o: object) => Object.keys(o).sort();

type Rpc = (method: string, params: unknown[]) => Promise<unknown>;
const nodeWith = (tx: unknown, receipt: unknown): Rpc => async (method) => {
  if (method === "eth_getTransactionByHash") return tx;
  if (method === "eth_getTransactionReceipt") return receipt;
  throw new Error(`unexpected ${method}`);
};
const real: Rpc = nodeWith(REAL.transaction, REAL.receipt);
const build = (rpc: Rpc, quantum: { through: number | null; accounts: string[] } | null = { through: 153000, accounts: [] }) =>
  signatureRoutes({ reth: { rpc } as never, chainId: 770101, ...(quantum ? { quantum: { deployment: d, rest: { accountsAmong: async () => ({ through: quantum.through, accounts: new Set(quantum.accounts) }) } } } : {}) });
const get = async (routes: ReturnType<typeof build>, hash = HASH) => routes(["api", "txs", hash, "signature"], new URLSearchParams())!();
const body = (a: { body: unknown }) => a.body as Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any

describe("GET /api/txs/{hash}/signature on the real handleOps transaction", () => {
  it("is the one route", () => {
    expect(build(real).paths).toEqual(["/api/txs/{hash}/signature"]);
  });

  it("says the transaction is signed with ECDSA, not quantum-safe, by the bundler's key, with the values the node holds", async () => {
    const a = await get(build(real));
    expect(a.status).toBe(200);
    expect(a.headers?.["cache-control"]).toBe(CACHE_CONTROL.composite);
    const b = body(a);
    expect(keys(b)).toEqual([...F.signature].sort());
    expect(keys(b.transaction)).toEqual([...F.signatureTransaction].sort());
    expect(b.transaction).toEqual({
      scheme: "ECDSA (secp256k1)", quantumSafe: false, signer: "0x93b393d96357168adb8810ed5d700a789bb1f5b6", type: 2, yParity: 1, v: "1",
      r: "0xc9040999951ed12a68b49c29825aba1a98d12ba0f25836445da151cc1a19feed", s: "0x27cf7d06365ac4e2c27586eabe8078acf87a2b306ebc6c205ae8e22141e5737b",
    });
  });

  it("says the bundle carries a quantum-safe signature: the operation's account is made in this very bundle, signed with ML-DSA-65, checked on the chain", async () => {
    const b = body(await get(build(real)));
    expect(b.quantumSafe).toBe(true);
    expect(keys(b.bundle)).toEqual([...F.signatureBundle].sort());
    expect(b.bundle).toMatchObject({ entryPoint: d.entryPoint, validator: d.validator, through: 153000, operationCount: 1, truncated: false });
    const op = b.bundle.operations[0];
    expect(keys(op)).toEqual([...F.signatureOperation].sort());
    expect(op).toMatchObject({
      index: 0, sender: ACCOUNT, quantumAccount: true, createdHere: true, scheme: "ML-DSA-65", quantumSafe: true, signatureBytes: 3309,
      userOpHash: "0x43dda84afe31fe2061c52a2be2e8cfdb4cba4fe6441c3efe71b7e51979ca76c3", checkedOnChain: true, success: true,
    });
    expect(op.signature).toMatch(/^0xf21dde4b955c6b26ff/);
    expect(op.signature).toHaveLength(2 + 3309 * 2);
  });

  it("knows an account from the factory's list, not only one made in the bundle", async () => {
    const op = { ...REAL.transaction };
    // The same bundle with the account named as one the index holds: its init code is the same here, so the answer is true either way; the list is what is asked.
    const asked: string[][] = [];
    const routes = signatureRoutes({ reth: { rpc: nodeWith(op, REAL.receipt) } as never, chainId: 770101, quantum: { deployment: d, rest: { accountsAmong: async (a) => (asked.push(a), { through: 200000, accounts: new Set(a) }) } } });
    const b = body(await get(routes));
    expect(asked).toEqual([[ACCOUNT]]);
    expect(b.bundle.operations[0].quantumAccount).toBe(true);
  });

  it("has an operation with no event as not checked, with no result, and the hash computed from the operation", async () => {
    const b = body(await get(build(nodeWith(REAL.transaction, { ...REAL.receipt, logs: [] }))));
    expect(b.bundle.operations[0]).toMatchObject({ checkedOnChain: false, success: null, userOpHash: "0x43dda84afe31fe2061c52a2be2e8cfdb4cba4fe6441c3efe71b7e51979ca76c3" });
    // A transaction still waiting has no receipt at all.
    const waiting = body(await get(build(nodeWith({ ...REAL.transaction, blockNumber: null }, null))));
    expect(waiting.bundle.operations[0]).toMatchObject({ checkedOnChain: false, success: null, createdHere: false, quantumAccount: null, scheme: null, quantumSafe: false });
    // The init code alone makes no account: nothing is known until the block is counted.
    expect(waiting.quantumSafe).toBeNull();
  });

  it("does not take a reverted transaction's init code for an account made: no AccountCreated in the receipt, so no Quantum Safe account and no ML-DSA-65 signature", async () => {
    const reverted = { ...REAL.receipt, status: "0x0", logs: [] };
    const counted = body(await get(build(nodeWith(REAL.transaction, reverted), { through: 153000, accounts: [] })));
    expect(counted.quantumSafe).toBe(false);
    expect(counted.bundle.operations[0]).toMatchObject({ createdHere: false, quantumAccount: false, scheme: null, quantumSafe: false, signatureBytes: 3309, checkedOnChain: false });
    const uncounted = body(await get(build(nodeWith(REAL.transaction, reverted), { through: 0x25225, accounts: [] })));
    expect(uncounted.quantumSafe).toBeNull();
    expect(uncounted.bundle.operations[0]).toMatchObject({ createdHere: false, quantumAccount: null, scheme: null });
  });

  it("takes an account as made here only from the factory's own AccountCreated for that sender", async () => {
    const own = (l: { address: string; topics: string[] }) => l.topics[0] === ACCOUNT_CREATED;
    expect(REAL.receipt.logs.some(own)).toBe(true);
    const fromOther = { ...REAL.receipt, logs: REAL.receipt.logs.map((l) => (own(l) ? { ...l, address: "0x" + "dd".repeat(20) } : l)) };
    expect(body(await get(build(nodeWith(REAL.transaction, fromOther), { through: 153000, accounts: [] }))).bundle.operations[0]).toMatchObject({ createdHere: false, quantumAccount: false });
    const forOther = { ...REAL.receipt, logs: REAL.receipt.logs.map((l) => (own(l) ? { ...l, topics: [l.topics[0]!, "0x" + "00".repeat(12) + "ab".repeat(20)] } : l)) };
    expect(body(await get(build(nodeWith(REAL.transaction, forOther), { through: 153000, accounts: [] }))).bundle.operations[0]).toMatchObject({ createdHere: false, quantumAccount: false });
  });

  it("reports an operation that ran and failed as checked and failed", async () => {
    const logs = REAL.receipt.logs.map((l) => (l.topics[0] === USER_OPERATION_EVENT ? { ...l, data: l.data.slice(0, 66) + "0".repeat(64) + l.data.slice(130) } : l));
    const op = body(await get(build(nodeWith(REAL.transaction, { ...REAL.receipt, logs })))).bundle.operations[0];
    expect(op).toMatchObject({ checkedOnChain: true, success: false });
  });
});

describe("a bundle of operations of accounts that are not Quantum Safe", () => {
  const abi = [{ type: "function", name: "handleOps", stateMutability: "nonpayable", inputs: [{ name: "ops", type: "tuple[]", components: [
    { name: "sender", type: "address" }, { name: "nonce", type: "uint256" }, { name: "initCode", type: "bytes" }, { name: "callData", type: "bytes" }, { name: "accountGasLimits", type: "bytes32" },
    { name: "preVerificationGas", type: "uint256" }, { name: "gasFees", type: "bytes32" }, { name: "paymasterAndData", type: "bytes" }, { name: "signature", type: "bytes" }] }, { name: "beneficiary", type: "address" }], outputs: [] }] as const;
  const op = (n: number, signature = "0x" + "11".repeat(65)) => ({ sender: ("0x" + n.toString(16).padStart(40, "0")) as `0x${string}`, nonce: 1n, initCode: "0x" as const, callData: "0x" as const, accountGasLimits: ("0x" + "00".repeat(32)) as `0x${string}`, preVerificationGas: 1n, gasFees: ("0x" + "00".repeat(32)) as `0x${string}`, paymasterAndData: "0x" as const, signature: signature as `0x${string}` });
  const tx = (ops: ReturnType<typeof op>[]) => ({ ...REAL.transaction, input: encodeFunctionData({ abi, functionName: "handleOps", args: [ops, "0x0000000000000000000000000000000000000001"] }) });

  it("says no when the index has counted past the transaction and the sender is not one of the factory's", async () => {
    const b = body(await get(build(nodeWith(tx([op(0xaa)]), { logs: [] }), { through: 0x25226, accounts: [] })));
    expect(b.quantumSafe).toBe(false);
    expect(b.bundle.operations[0]).toMatchObject({ quantumAccount: false, createdHere: false, scheme: null, quantumSafe: false, signatureBytes: 65 });
  });

  it("says not known (null, never no) when the index has not counted to the transaction's block yet", async () => {
    for (const through of [null, 0x25225]) {
      const b = body(await get(build(nodeWith(tx([op(0xaa)]), { logs: [] }), { through, accounts: [] })));
      expect(b.bundle.operations[0]).toMatchObject({ quantumAccount: null, scheme: null, quantumSafe: false });
      expect(b.quantumSafe).toBeNull();
    }
  });

  it("says not known when one operation is not counted yet and no other is quantum-safe, and yes when another is", async () => {
    const bb = "0x" + "bb".padStart(40, "0"), counted = { through: 0x25225, accounts: [bb] };
    const wrongSize = body(await get(build(nodeWith(tx([op(0xaa), op(0xbb, "0x" + "22".repeat(64))]), { logs: [] }), counted)));
    expect(wrongSize.bundle.operations.map((o: { quantumAccount: boolean | null }) => o.quantumAccount)).toEqual([null, true]);
    expect(wrongSize.quantumSafe).toBeNull();
    const signed = body(await get(build(nodeWith(tx([op(0xaa), op(0xbb, "0x" + "22".repeat(3309))]), { logs: [] }), counted)));
    expect(signed.bundle.operations.map((o: { quantumSafe: boolean }) => o.quantumSafe)).toEqual([false, true]);
    expect(signed.quantumSafe).toBe(true);
  });

  it("names the scheme only for a quantum account whose signature has the ML-DSA-65 size", async () => {
    const b = body(await get(build(nodeWith(tx([op(0xaa, "0x" + "22".repeat(64))]), { logs: [] }), { through: 0x25226, accounts: ["0x" + "aa".padStart(40, "0")] })));
    expect(b.bundle.operations[0]).toMatchObject({ quantumAccount: true, scheme: null, quantumSafe: false, signatureBytes: 64 });
    expect(b.quantumSafe).toBe(false);
  });

  it("lists the first operations and says how many there are", async () => {
    const many = Array.from({ length: SIGNATURE_OPS_MAX + 3 }, (_, i) => op(0x100 + i));
    const b = body(await get(build(nodeWith(tx(many), { logs: [] }), { through: 0x25226, accounts: [] })));
    expect(b.bundle).toMatchObject({ operationCount: SIGNATURE_OPS_MAX + 3, truncated: true });
    expect(b.bundle.operations).toHaveLength(SIGNATURE_OPS_MAX);
  });

  it("works the headline out over every operation of the call, not only the listed ones: the 21st, a counted account with an ML-DSA-65 signature, makes it quantum-safe", async () => {
    const many = [...Array.from({ length: SIGNATURE_OPS_MAX }, (_, i) => op(0x100 + i)), op(0xfff, "0x" + "33".repeat(3309))];
    const asked: string[][] = [];
    const routes = signatureRoutes({ reth: { rpc: nodeWith(tx(many), { logs: [] }) } as never, chainId: 770101, quantum: { deployment: d, rest: { accountsAmong: async (a) => (asked.push(a), { through: 0x25226, accounts: new Set(["0x" + "fff".padStart(40, "0")]) }) } } });
    const b = body(await get(routes));
    expect(asked).toHaveLength(1);
    expect(asked[0]).toHaveLength(SIGNATURE_OPS_MAX + 1);
    expect(b.bundle).toMatchObject({ operationCount: SIGNATURE_OPS_MAX + 1, truncated: true });
    expect(b.bundle.operations).toHaveLength(SIGNATURE_OPS_MAX);
    expect(b.bundle.operations.every((o: { quantumSafe: boolean }) => !o.quantumSafe)).toBe(true);
    expect(b.quantumSafe).toBe(true);
  });

  it("says not known over every operation too: an uncounted 21st operation keeps the headline null", async () => {
    const many = Array.from({ length: SIGNATURE_OPS_MAX + 1 }, (_, i) => op(0x100 + i));
    // Counted past the block for the listed senders is not a thing: the index's block is one number, so all are no, or all are not known.
    const b = body(await get(build(nodeWith(tx(many), { logs: [] }), { through: 0x25225, accounts: [] })));
    expect(b.quantumSafe).toBeNull();
  });

  it("matches each event to its own operation by sender when the operations share events out of order", async () => {
    const event = (sender: string, success: boolean) => ({ address: d.entryPoint, topics: [USER_OPERATION_EVENT, "0x" + (success ? "01" : "02").repeat(32), "0x" + "00".repeat(12) + sender.slice(2).padStart(40, "0"), "0x" + "00".repeat(32)], data: "0x" + "00".repeat(32) + (success ? "00".repeat(31) + "01" : "00".repeat(32)) + "00".repeat(64) });
    const first = "0x" + "a1".padStart(40, "0"), second = "0x" + "a2".padStart(40, "0");
    const receipt = { logs: [event(second, false), event(first, true)] };
    const b = body(await get(build(nodeWith(tx([op(0xa1), op(0xa2)]), receipt), { through: 0x25226, accounts: [] })));
    expect(b.bundle.operations.map((o: { sender: string; success: boolean; userOpHash: string }) => [o.sender, o.success, o.userOpHash.slice(0, 6)])).toEqual([[first, true, "0x0101"], [second, false, "0x0202"]]);
  });
});

describe("a transaction that is not a bundle", () => {
  const plain = { ...REAL.transaction, to: "0x" + "cc".repeat(20), input: "0x" };
  it("has its own signature only, and no bundle", async () => {
    const b = body(await get(build(nodeWith(plain, null))));
    expect(b.quantumSafe).toBe(false);
    expect(b.bundle).toBeNull();
    expect(b.transaction).toMatchObject({ scheme: "ECDSA (secp256k1)", quantumSafe: false });
  });
  it("has no bundle for a call of the EntryPoint that is not handleOps", async () => {
    expect(body(await get(build(nodeWith({ ...plain, to: d.entryPoint, input: "0xb760faf9" + "00".repeat(32) }, null)))).bundle).toBeNull();
  });
  it("has no bundle where the chain has no post-quantum deployment, and still gives the signature", async () => {
    const b = body(await get(build(real, null)));
    expect(b.bundle).toBeNull();
    expect(b.quantumSafe).toBe(false);
    expect(b.transaction.r).toMatch(/^0xc9040999/);
  });
  it("is not a bundle when it is sent to another address, however its input reads", async () => {
    expect(body(await get(build(nodeWith({ ...REAL.transaction, to: "0x" + "cc".repeat(20) }, REAL.receipt)))).bundle).toBeNull();
  });
});

describe("what the route refuses", () => {
  it("answers 400 for a hash that is not one, 404 where the node holds nothing, and 502 where the node cannot be read or has no signature", async () => {
    const r = build(real);
    expect((await get(r, "0x12")).status).toBe(400);
    expect((await get(build(nodeWith(null, null)))).status).toBe(404);
    expect((await get(build(async () => { throw new RethError("eth_getTransactionByHash: cannot reach reth (x)"); }))).status).toBe(502);
    expect((await get(build(nodeWith({ ...REAL.transaction, r: undefined }, null)))).status).toBe(502);
    expect((await get(build(nodeWith({ ...REAL.transaction, from: "nope" }, null)))).status).toBe(502);
  });
  it("does not cache a refusal", async () => {
    expect((await get(build(nodeWith(null, null)))).headers).toBeUndefined();
  });
});

describe("GET /api/txs/{hash}/signature on a type 0x06 (frame) transaction", () => {
  it("says it has no ECDSA signature of its own, as not found, and not that the node's answer is bad", async () => {
    const frame = { hash: HASH, type: "0x6", from: "0x" + "11".repeat(20), nonce: "0x0", frames: [], maxFee: "0x1", maxPriorityFeePerGas: "0x1" };
    const a = await get(build(nodeWith(frame, null)));
    expect(a.status).toBe(404);
    expect(body(a).error).toMatch(/no ECDSA signature of its own/);
  });
});
