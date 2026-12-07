import { hexToBytes, type Address, type Hex } from "viem";
import { describe, expect, it } from "vitest";
import { ml_dsa65 } from "@noble/post-quantum/ml-dsa.js";
import { BundlerError, type Bundler, type UserOpReceipt } from "./bundler.ts";
import type { SendChain } from "./chain.ts";
import { ENTRY_POINT, CHAIN_ID, GAS } from "./ostia.ts";
import { feeReserve, prepareOperation, sendCalls, type SendDeps } from "./send.ts";
import { keyFromSeed } from "./signer.ts";
import { packUserOp, userOpHash, executeCalls, initCodeFor, type UserOp } from "./userop.ts";
import { toHex } from "./signer.ts";

const key = keyFromSeed(Uint8Array.from({ length: 32 }, (_, i) => i + 1));
const ACCOUNT = "0x501C4f5E72CFaf9302c95C2530a695dFEd1514cD" as Address;
const A = "0x00000000000000000000000000000000000000aa" as Address, B = "0x00000000000000000000000000000000000000bb" as Address;
const GWEI = 10n ** 9n;
const TX = `0x${"cd".repeat(32)}` as Hex;

function deps(o: { deployed?: boolean; balance?: bigint; deposit?: bigint; estimates?: (bigint | null)[]; receipt?: Partial<UserOpReceipt>; held?: boolean; sendError?: Error; sentHash?: Hex } = {}) {
  const sent: UserOp[] = [];
  const chain = {
    senderCreator: async () => A, computeAddress: async () => ACCOUNT, nonce: async () => (o.deployed === false ? 0n : 4n), hasCode: async () => o.deployed !== false,
    gasPrice: async () => 400n * GWEI, balance: async () => o.balance ?? 10n * 10n ** 18n, deposit: async () => o.deposit ?? 0n,
    estimateCall: async (_f: Address, to: Address) => (o.estimates ?? [])[to === A ? 0 : 1] ?? null,
  } as SendChain;
  const bundler: Bundler = {
    send: async (op) => { if (o.sendError) throw o.sendError; sent.push(op); return o.sentHash ?? userOpHash(packUserOp(op), ENTRY_POINT, CHAIN_ID); },
    receipt: async () => null,
    wait: async (hash) => ({ userOpHash: (typeof hash === "string" ? hash : hash[0]!), success: true, reason: "", transactionHash: TX, actualGasCost: 1n, ...o.receipt }),
  };
  const d: SendDeps = { chain, bundler, account: ACCOUNT, key: () => (o.held === false ? null : key) };
  return { d, sent };
}
const approve = { to: A, value: 0n, data: "0x095ea7b3" as Hex, gas: 100_000n };
const swap = { to: B, value: 0n, data: "0x38ed1739" as Hex, gas: 300_000n };

describe("preparing an operation", () => {
  it("batches approve + swap, with the fallback gas of each (the swap cannot be estimated before its approve) and the account's nonce", async () => {
    const { d } = deps();
    const p = await prepareOperation(d, [approve, swap]);
    expect(p.op.callData).toBe(executeCalls([approve, swap]));
    expect(p.op.nonce).toBe("0x4");
    expect(p.op.initCode).toBe("0x");
    expect(BigInt(p.op.callGasLimit)).toBe(100_000n + 300_000n + 80_000n);
  });
  it("uses an estimate when the node gives one", async () => {
    const { d } = deps({ estimates: [null, 1_000_000n] });
    expect(BigInt((await prepareOperation(d, [approve, swap])).op.callGasLimit)).toBe(100_000n + 1_300_000n + 80_000n);
  });
  it("carries the init code and the first-use gas while the account has no code", async () => {
    const { d } = deps({ deployed: false });
    const p = await prepareOperation(d, [swap]);
    expect(p.op.initCode).toBe(initCodeFor("0xb7773d6f5bef02e3bf84c5e406f6561368c0558d", toHex(key.publicKey)));
    expect(BigInt(p.op.verificationGasLimit)).toBe(GAS.verificationCreate);
    expect(p.op.nonce).toBe("0x0");
  });
});

describe("the account's deposit at the EntryPoint", () => {
  it("is read with the account's balance and kept in the prepared operation", async () => {
    const { d } = deps({ deposit: 7n });
    expect((await prepareOperation(d, [swap])).deposit).toBe(7n);
  });

  it("sends with a balance below the prefund when the deposit covers it all (the EntryPoint takes nothing from the balance)", async () => {
    const full = await prepareOperation(deps().d, [swap]);
    const { d, sent } = deps({ balance: 14n * 10n ** 15n, deposit: full.prefund });
    await sendCalls(d, [swap]);
    expect(sent.length).toBe(1);
  });

  it("sends with a balance of nothing when the deposit covers the prefund, but still needs the coin the calls send", async () => {
    const full = await prepareOperation(deps().d, [swap]);
    const ok = deps({ balance: 0n, deposit: full.prefund + 1n });
    await sendCalls(ok.d, [swap]);
    expect(ok.sent.length).toBe(1);
    const { d, sent } = deps({ balance: 10n ** 18n - 1n, deposit: full.prefund });
    await expect(sendCalls(d, [{ ...swap, value: 10n ** 18n }])).rejects.toThrow(/Not enough tROME/);
    expect(sent.length).toBe(0);
  });

  it("takes only the rest from the balance when the deposit covers the prefund in part", async () => {
    const full = await prepareOperation(deps().d, [swap]);
    const deposit = full.prefund / 4n, rest = full.prefund - deposit;
    const refused = deps({ balance: rest - 1n, deposit });
    await expect(sendCalls(refused.d, [swap])).rejects.toThrow(/Not enough tROME/);
    expect(refused.sent.length).toBe(0);
    const ok = deps({ balance: rest, deposit });
    await sendCalls(ok.d, [swap]);
    expect(ok.sent.length).toBe(1);
  });

  it("names the deposit in the refusal, and the refusal stays within 160 characters", async () => {
    const full = await prepareOperation(deps({ deployed: false }).d, [swap]);
    const { d } = deps({ deployed: false, balance: 123_456_789n * 10n ** 9n, deposit: full.prefund / 3n });
    const e = (await sendCalls(d, [swap]).catch((x: Error) => x)) as Error;
    expect(e.message).toMatch(/Not enough tROME.*needs about.*holds 0\.1234 tROME plus a fee deposit of 0\.\d+ tROME/);
    expect(e.message.length).toBeLessThanOrEqual(160);
  });
});

describe("sending", () => {
  it("signs the userOpHash with ML-DSA-65 (the signature verifies with the key), sends it, waits, and gives the transaction hash", async () => {
    const { d, sent } = deps();
    const r = await sendCalls(d, [approve, swap]);
    expect(r.transactionHash).toBe(TX);
    expect(sent.length).toBe(1);
    const op = sent[0]!;
    const hash = userOpHash(packUserOp(op), ENTRY_POINT, CHAIN_ID);
    expect(hexToBytes(op.signature as Hex).length).toBe(3309);
    expect(ml_dsa65.verify(hexToBytes(op.signature as Hex), hexToBytes(hash), key.publicKey)).toBe(true);
  });

  it("tells when it is sent (before the wait for the block)", async () => {
    const order: string[] = [];
    const { d } = deps();
    const wait = d.bundler.wait;
    d.bundler.wait = async (...a) => { order.push("wait"); return wait(...a); };
    await sendCalls(d, [swap], { sent: () => order.push("sent") });
    expect(order).toEqual(["sent", "wait"]);
  });

  it("refuses a locked signer before anything is read or sent", async () => {
    const { d, sent } = deps({ held: false });
    await expect(sendCalls(d, [swap])).rejects.toThrow(/locked/);
    expect(sent.length).toBe(0);
  });

  it("says plainly when the account does not hold the fee: what it needs and what it has, and sends nothing", async () => {
    const { d, sent } = deps({ deployed: false, balance: 5n * 10n ** 17n });
    await expect(sendCalls(d, [swap])).rejects.toThrow(/Not enough tROME.*needs about 1\.\d+ tROME.*holds 0\.5 tROME/);
    expect(sent.length).toBe(0);
  });

  it("keeps every message of its own within the 160 characters the page shows whole", async () => {
    const { d } = deps({ deployed: false, balance: 1n });
    const e = await sendCalls(d, [swap]).catch((x: Error) => x);
    expect((e as Error).message.length).toBeLessThanOrEqual(160);
  });

  it("counts the coin the calls send on top of the fee", async () => {
    const { d } = deps({ balance: 10n ** 18n });
    await expect(sendCalls(d, [{ ...swap, value: 10n ** 18n }])).rejects.toThrow(/Not enough tROME/);
  });

  it("gives the bundler's error as it is (a throttle in plain words)", async () => {
    const { d } = deps({ sendError: new BundlerError("The bundler is limiting how fast this account can send.", -32504) });
    await expect(sendCalls(d, [swap])).rejects.toThrow(/limiting/);
  });

  it("gives the revert reason when the account's call failed in the block", async () => {
    const { d } = deps({ receipt: { success: false, reason: "AA23 reverted: UniswapV2Router: EXPIRED" } });
    await expect(sendCalls(d, [swap])).rejects.toThrow(/EXPIRED/);
  });

  it("waits for the receipt of its own hash, and of the bundler's too when the bundler names another (it still lands)", async () => {
    const waited: unknown[] = [];
    const { d } = deps({ sentHash: `0x${"11".repeat(32)}` });
    const wait = d.bundler.wait;
    d.bundler.wait = async (h, o) => { waited.push(h); return wait(h, o); };
    await sendCalls(d, [swap]);
    expect((waited[0] as string[]).length).toBe(2);
    expect((waited[0] as string[])[1]).toBe(`0x${"11".repeat(32)}`);
  });
});

describe("the fee the account must keep", () => {
  it("is larger for a first use than for a later one, and grows with the call gas", async () => {
    const first = await feeReserve(deps({ deployed: false }).d, 300_000n);
    const later = await feeReserve(deps({ deployed: true }).d, 300_000n);
    expect(first).toBeGreaterThan(later);
    expect(await feeReserve(deps().d, 3_100_000n)).toBeGreaterThan(later);
    expect(later).toBeGreaterThanOrEqual((300_000n + 80_000n + GAS.verification + GAS.preVerification) * 520n * GWEI);
  });

  it("is the prefund less the account's deposit at the EntryPoint, and nothing once the deposit covers it", async () => {
    const full = await feeReserve(deps().d, 300_000n);
    expect(await feeReserve(deps({ deposit: full / 4n }).d, 300_000n)).toBe(full - full / 4n);
    expect(await feeReserve(deps({ deposit: full }).d, 300_000n)).toBe(0n);
    expect(await feeReserve(deps({ deposit: full * 5n }).d, 300_000n)).toBe(0n);
  });
});
