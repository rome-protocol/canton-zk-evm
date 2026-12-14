import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { getAddress, parseTransaction, recoverTransactionAddress, type Address, type Hex } from "viem";
import { generatePrivateKey, privateKeyToAddress } from "viem/accounts";
import { ENTRY_POINT, CHAIN_ID } from "../src/config.ts";
import { Plain, plainReadError, READ_FAILED } from "../src/plain.ts";
import { decodeHandleOps, encodeDepositTo, encodeHandleOps, encodeWithdrawTo, operationResult, plainOpError, signTransaction, USER_OP_EVENT } from "../src/submit.ts";
import { userOpHash } from "../src/userop.ts";

// The first run of this route on Ostia TestNet (block 154,053): a random key sent handleOps([op], itself) and the op ran, success = 1.
const fx = JSON.parse(readFileSync(new URL("./fixtures/self-submit-tx.json", import.meta.url), "utf8")) as {
  hash: Hex; from: Address; to: Address; nonce: number; gas: number; maxFeePerGas: Hex; maxPriorityFeePerGas: Hex; input: Hex;
  receipt: { status: Hex; userOperationEvent: { address: Address; topics: Hex[]; data: Hex } };
};

describe("the handleOps transaction of the real run", () => {
  const { ops, beneficiary } = decodeHandleOps(fx.input);
  const op = ops[0]!;

  it("decodes to one operation whose hash is the one the EntryPoint logged", () => {
    expect(ops).toHaveLength(1);
    expect(beneficiary).toBe(getAddress(fx.from));
    expect(userOpHash(op, ENTRY_POINT, CHAIN_ID)).toBe(fx.receipt.userOperationEvent.topics[1]);
    expect(getAddress(op.sender)).toBe(getAddress(`0x${fx.receipt.userOperationEvent.topics[2]!.slice(26)}`));
    expect(op.initCode.length).toBeGreaterThan(2);
  });

  it("is rebuilt byte for byte by the Snap's encoder, with the submitter as the beneficiary", () => {
    expect(encodeHandleOps(op, beneficiary)).toBe(fx.input);
  });

  it("starts with the handleOps selector and goes to the EntryPoint", () => {
    expect(fx.input.slice(0, 10)).toBe("0x765e827f");
    expect(fx.to.toLowerCase()).toBe(ENTRY_POINT);
  });

  it("reads the real receipt as a success", () => {
    const log = fx.receipt.userOperationEvent;
    const res = operationResult({ status: fx.receipt.status, logs: [log] }, fx.receipt.userOperationEvent.topics[1]!);
    // the third word of the event is the fee the operation really cost, 0.0954 tROME in the real run
    expect(res).toEqual({ ok: true, fee: BigInt(`0x${log.data.slice(2 + 128, 2 + 192)}`) });
    expect(res.ok && res.fee).toBe(95_410_000_022_898_400n);
    expect(log.topics[0]).toBe(USER_OP_EVENT);
  });
});

describe("the receipt of a send", () => {
  const hash: Hex = `0x${"ab".repeat(32)}`;
  const word = (n: bigint) => n.toString(16).padStart(64, "0");
  const event = (success: bigint, h: Hex = hash) => ({ address: ENTRY_POINT, topics: [USER_OP_EVENT, h, `0x${"00".repeat(32)}`, `0x${"00".repeat(32)}`] as Hex[], data: `0x${word(0n)}${word(success)}${word(5n)}${word(7n)}` as Hex });
  it("is ok when the EntryPoint says success for this operation", () => {
    expect(operationResult({ status: "0x1", logs: [event(1n)] }, hash)).toEqual({ ok: true, fee: 5n });
  });
  it("is a failed call when the operation ran and its call reverted", () => {
    const r = operationResult({ status: "0x1", logs: [event(0n)] }, hash);
    expect(r.ok).toBe(false);
    expect(r.ok === false && r.reason).toMatch(/call failed|reverted/i);
  });
  it("is a refusal when the transaction itself reverted", () => {
    const r = operationResult({ status: "0x0", logs: [] }, hash);
    expect(r.ok === false && r.reason).toMatch(/network did not accept|reverted/i);
  });
  it("ignores another operation's event and an event of another contract", () => {
    const other: Hex = `0x${"cd".repeat(32)}`;
    expect(operationResult({ status: "0x1", logs: [event(1n, other)] }, hash).ok).toBe(false);
    expect(operationResult({ status: "0x1", logs: [{ ...event(1n), address: "0x000000000000000000000000000000000000dEaD" }] }, hash).ok).toBe(false);
  });
});

describe("the gas key's transactions", () => {
  const key = generatePrivateKey();
  it("signs a type-2 transaction on Ostia that recovers to the gas address", async () => {
    const raw = await signTransaction(key, { nonce: 3, to: ENTRY_POINT, data: "0x1234", value: 0n, gas: 1_376_456n, maxFeePerGas: 130_000_000_000n, maxPriorityFeePerGas: 100_000_000_000n });
    expect(raw.startsWith("0x02")).toBe(true);
    const tx = parseTransaction(raw);
    expect(tx.chainId).toBe(CHAIN_ID);
    expect(tx.type).toBe("eip1559");
    expect(tx.nonce).toBe(3);
    expect(tx.to?.toLowerCase()).toBe(ENTRY_POINT);
    expect(tx.gas).toBe(1_376_456n);
    expect(tx.maxFeePerGas).toBe(130_000_000_000n);
    expect(tx.maxPriorityFeePerGas).toBe(100_000_000_000n);
    expect(await recoverTransactionAddress({ serializedTransaction: raw as `0x02${string}` })).toBe(privateKeyToAddress(key));
  });
  it("encodes withdrawTo(to, amount)", () => {
    const to: Address = "0xf935c8ef62fe387312b011ada80bb775445f8cb3";
    expect(encodeWithdrawTo(to, 255n)).toBe(`0x205c2878${to.slice(2).padStart(64, "0")}${"ff".padStart(64, "0")}`);
  });
  it("encodes depositTo(account)", () => {
    const account: Address = "0xf935c8ef62fe387312b011ada80bb775445f8cb3";
    const data = encodeDepositTo(account);
    expect(data.slice(0, 10)).toBe("0xb760faf9");
    expect(data.slice(10)).toBe(account.slice(2).padStart(64, "0"));
  });
});

describe("the words of a failed transaction of the gas key", () => {
  it("names the public RPC's send limit", () => {
    for (const m of ["rate limit exceeded", "429 Too Many Requests", "send limit reached for this address"]) expect(plainOpError(new Error(m))).toMatch(/60 .* hour.*20/s);
  });
  it("names a gas address without tROME", () => {
    expect(plainOpError(new Error("insufficient funds for gas * price + value"))).toMatch(/gas address .*tROME/i);
  });
  it("names an account without tROME for the fee", () => {
    expect(plainOpError(new Error('execution reverted: FailedOp(0, "AA21 didn\'t pay prefund")'))).toMatch(/tROME in the account .*fee/i);
  });
  it("names a pending earlier transaction", () => {
    expect(plainOpError(new Error("nonce too low"))).toMatch(/still being processed/i);
    expect(plainOpError(new Error("replacement transaction underpriced"))).toMatch(/still being processed|fee moved/i);
  });
  it("names a refusal in MetaMask and the first line of anything else", () => {
    expect(plainOpError(Object.assign(new Error("User rejected the request."), { code: 4001 }))).toMatch(/cancelled|rejected/i);
    expect(plainOpError(new Error("boom\nsecond line"))).toBe("boom");
  });
});

describe("the words of a failed read", () => {
  it("says the network could not be read, whatever the node said, and never names the send limit", () => {
    for (const m of ["rate limit exceeded", "429 Too Many Requests", "network down", "Failed to fetch"]) expect(plainReadError(new Error(m))).toBe(READ_FAILED);
    expect(READ_FAILED).toMatch(/could not be read/);
    expect(READ_FAILED).toMatch(/Refresh/);
    expect(plainReadError(Object.assign(new Error("x"), { code: -32005 }))).toBe(READ_FAILED);
  });
  it("keeps a message that is already in plain words", () => {
    expect(plainReadError(new Plain("MetaMask is not on Ostia TestNet. Switch to it, then try again."))).toMatch(/not on Ostia TestNet/);
  });
  it("gives the send-limit message only to the refusal of the send itself", () => {
    const limit = Object.assign(new Error("429 rate limit"), { code: -32005 });
    expect(plainOpError(limit, true)).toMatch(/60 .* hour.*20/s);
    expect(plainOpError(limit, false)).toBe(READ_FAILED);
    expect(plainOpError(new Error("insufficient funds for gas"), false)).toMatch(/gas address/);
  });
});
