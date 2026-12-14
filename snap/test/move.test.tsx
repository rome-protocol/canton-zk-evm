// The move of a 0.2.x key (the ERC-4337 account to the ML-DSA-65 quantum account) and the sweep of its gas address, on the fake node.
import { decodeAbiParameters, decodeFunctionData, getAddress, parseTransaction, type Address, type Hex } from "viem";
import { generatePrivateKey, privateKeyToAddress } from "viem/accounts";
import { beforeEach, describe, expect, it } from "vitest";
import { keyFromSeed } from "../../shared/pq/signer.ts";
import { ENTRY_POINT, TOKENS, WTROME } from "../src/config.ts";
import { ENTRY_POINT_ABI, decodeHandleOps } from "../src/submit.ts";
import { ERC20_ABI } from "../src/tokens.ts";
import { GAS_PRICE } from "./fake-chain.ts";
import { harness, holdVectorKey, text, vectorAddress, vectorSeed, type Harness } from "./harness.ts";
import { hasButton } from "./helpers.ts";

const TROME = 10n ** 18n;
const CC = TOKENS.find((t) => t.symbol === "CC")!;
const OLD_ABI = [...ERC20_ABI, ...ENTRY_POINT_ABI];

let h: Harness;
let old: Address;      // the ERC-4337 account of the key
let gas: Address;
let gasKey: Hex;
const dest = () => vectorAddress("mldsa65");

beforeEach(() => {
  h = harness();
  gasKey = generatePrivateKey(); gas = privateKeyToAddress(gasKey);
  holdVectorKey(h, "mldsa65", { gasKey });
  const key = keyFromSeed(vectorSeed("mldsa65"));
  old = h.fake.addrOfKey(key.publicKey) as Address;
  h.fake.st.keys.set(old.toLowerCase(), key.publicKey); h.fake.st.deployed.add(old.toLowerCase());
  h.fake.fund(gas, TROME);
});

/** The calls of a handleOps operation: the single mode (to, value, data packed) or the batch mode. */
function callsOf(callData: Hex): { to: Address; value: bigint; data: Hex }[] {
  const { args } = decodeFunctionData({ abi: [{ type: "function", name: "execute", stateMutability: "payable", inputs: [{ name: "mode", type: "bytes32" }, { name: "c", type: "bytes" }], outputs: [] }], data: callData });
  const [mode, packed] = args as [Hex, Hex];
  if (mode.startsWith("0x01")) {
    const [list] = decodeAbiParameters([{ type: "tuple[]", components: [{ name: "target", type: "address" }, { name: "value", type: "uint256" }, { name: "callData", type: "bytes" }] }], packed);
    return list.map((c) => ({ to: c.target, value: c.value, data: c.callData }));
  }
  return [{ to: getAddress(`0x${packed.slice(2, 42)}`), value: BigInt(`0x${packed.slice(42, 106)}`), data: `0x${packed.slice(106)}` }];
}
const handled = () => decodeHandleOps(h.fake.st.sent.find((t) => t.kind === "handleOps")!.data).ops[0]!;
const MOVE = /Move to direct signing|Move the gas address's tROME/;

describe("who gets a card", () => {
  it("nothing without a gas key, whatever the old account holds", async () => {
    h.state = { seed: h.state.seed };
    h.fake.fund(old, 2n * TROME);
    expect(hasButton((await h.click("refresh"))!.ui, "move-start")).toBe(false);
    expect(text(await h.click("refresh"))).not.toMatch(/Move to direct signing/);
  });

  it("nothing when the old account, the deposit and the gas address are all empty", async () => {
    h.fake.fund(gas, 0n);
    expect(text(await h.click("refresh"))).not.toMatch(MOVE);
  });

  for (const [what, hold] of [["tROME", () => h.fake.fund(old, TROME)], ["a listed token", () => h.fake.setToken(CC.address, old, 5n)], ["an EntryPoint deposit", () => h.fake.st.deposits.set(old.toLowerCase(), 3n * TROME)]] as const) {
    it(`a card when the old account holds ${what}`, async () => {
      hold();
      expect(hasButton((await h.click("refresh"))!.ui, "move-start")).toBe(true);
    });
  }
});

describe("the move", () => {
  beforeEach(() => {
    h.fake.fund(old, 2n * TROME);
    h.fake.setToken(CC.address, old, 5n * 10n ** 10n);
    h.fake.setToken(WTROME, old, 3n * TROME);
    h.fake.st.deposits.set(old.toLowerCase(), 5n * TROME / 10n);
  });

  it("the card says what moves, what stays, and where it goes", async () => {
    const s = text(await h.click("refresh"));
    expect(s).toMatch(/Move to direct signing/);
    expect(s).toMatch(/Moves\n3 WtROME\n5 CC\n2\.\d+ tROME\n/);
    expect(s).toMatch(/Stays\nThe part of the 0\.\d+ tROME held for the fee that is not used returns to the old account's fee deposit/);
    expect(s).toMatch(/Any token the Snap does not list/);
    expect(s).toContain(dest());
  });

  it("is ONE operation, ML-DSA-65 signed, sent by the gas key as handleOps: every listed token's balance, the deposit less the prefund, and the tROME, all to the ML-DSA-65 account", async () => {
    await h.click("move-start");
    expect(h.dialogs[0]).toMatch(/Move to direct signing/);
    expect(h.dialogs[0]).toContain(dest());
    expect(h.fake.st.sent.map((t) => t.kind)).toEqual(["handleOps"]); // the fake checked the ML-DSA-65 signature against the old account's key
    const tx = h.fake.st.sent[0]!;
    expect(tx.from).toBe(gas);
    expect(decodeHandleOps(tx.data).beneficiary).toBe(gas);
    const op = handled();
    expect(op.sender.toLowerCase()).toBe(old.toLowerCase());
    const calls = callsOf(op.callData);
    const names = calls.map((c) => (c.data === "0x" ? "tROME" : decodeFunctionData({ abi: OLD_ABI, data: c.data }).functionName));
    expect(names).toEqual(["transfer", "transfer", "withdrawTo", "tROME"]);
    expect(calls[0]).toMatchObject({ to: getAddress(WTROME) });
    expect(calls[1]).toMatchObject({ to: getAddress(CC.address) });
    for (const c of calls.slice(0, 2)) expect(decodeFunctionData({ abi: OLD_ABI, data: c.data }).args![0]).toBe(dest());
    expect(decodeFunctionData({ abi: OLD_ABI, data: calls[0]!.data }).args![1]).toBe(3n * TROME);
    expect(decodeFunctionData({ abi: OLD_ABI, data: calls[1]!.data }).args![1]).toBe(5n * 10n ** 10n);
    const withdraw = decodeFunctionData({ abi: OLD_ABI, data: calls[2]!.data }).args as [Address, bigint];
    expect(calls[2]!.to).toBe(getAddress(ENTRY_POINT));
    expect(withdraw[0]).toBe(dest());
    expect(withdraw[1]).toBeGreaterThan(0n);
    expect(withdraw[1]).toBeLessThan(5n * TROME / 10n);
    expect(calls[3]).toMatchObject({ to: dest(), value: 2n * TROME }); // the deposit pays the fee, so all the balance moves
    expect(h.state.last).toMatchObject({ status: "ok" });
    expect(h.notices[0]).toMatch(/^Moved 3 WtROME, 5 CC/);
  });

  it("the deposit less the operation's own prefund is what is withdrawn", async () => {
    await h.click("move-start");
    const op = handled();
    const total = 5n * TROME / 10n;
    const prefund = (BigInt(`0x${op.accountGasLimits.slice(2, 34)}`) + BigInt(`0x${op.accountGasLimits.slice(34)}`) + op.preVerificationGas) * BigInt(`0x${op.gasFees.slice(34)}`);
    const w = decodeFunctionData({ abi: OLD_ABI, data: callsOf(op.callData)[2]!.data }).args as [Address, bigint];
    expect(w[1]).toBe(total - prefund);
  });

  it("when the balance pays the fee (no deposit), the tROME that moves is the balance less the prefund, and there is no withdrawal", async () => {
    h.fake.st.deposits.set(old.toLowerCase(), 0n);
    await h.click("move-start");
    expect(h.fake.st.sent.map((t) => t.kind)).toEqual(["handleOps"]);
    const calls = callsOf(handled().callData);
    const last = calls[calls.length - 1]!;
    expect(calls.some((c) => c.data !== "0x" && decodeFunctionData({ abi: OLD_ABI, data: c.data }).functionName === "withdrawTo")).toBe(false);
    expect(last.to).toBe(dest());
    expect(last.value).toBeLessThan(2n * TROME);
    expect(last.value).toBeGreaterThan(18n * TROME / 10n);
  });

  it("when the old account holds no tROME, the gas address first pays the fee into the deposit, then the operation moves the tokens", async () => {
    h.fake.fund(old, 0n);
    h.fake.st.deposits.set(old.toLowerCase(), 0n);
    await h.click("move-start");
    expect(h.fake.st.sent.map((t) => t.kind)).toEqual(["depositTo", "handleOps"]);
    expect(h.fake.st.sent[0]!.value).toBeGreaterThan(0n);
    const names = callsOf(handled().callData).map((c) => decodeFunctionData({ abi: OLD_ABI, data: c.data }).functionName);
    expect(names).toEqual(["transfer", "transfer"]);
    expect(h.state.last?.status).toBe("ok");
  });

  it("asks first: Reject sends nothing", async () => {
    h.approve = false;
    expect(await h.click("move-start")).toBeNull();
    expect(h.fake.st.sent).toHaveLength(0);
    expect(h.state.last).toBeUndefined();
  });

  it("a gas address that cannot fund the move gets a card that says how much more it needs and has no button", async () => {
    h.fake.fund(gas, 10n ** 15n);
    const s = await h.click("refresh");
    expect(text(s)).toMatch(/Fund the gas address first/);
    expect(text(s)).toContain(gas);
    expect(hasButton(s!.ui, "move-start")).toBe(false);
  });

  it("an operation whose call reverted is a failed move in plain words", async () => {
    h.fake.st.opSuccess = false;
    await h.click("move-start");
    expect(h.state.last).toMatchObject({ status: "failed" });
    expect(h.notices[0]).toMatch(/move failed/);
  });

  it("no frame transaction is made, and the gas key signs only an ordinary type-2 transaction", async () => {
    await h.click("move-start");
    expect(h.fake.st.sent.every((t) => t.kind !== "frame")).toBe(true);
    expect(parseTransaction(h.fake.st.sent[0]!.raw).type).toBe("eip1559");
  });
});

describe("the sweep of the gas address", () => {
  it("shows when nothing is left to move and the gas address holds more than its own fee, and sends one type-2 transfer of the balance less gas x max fee to the ML-DSA-65 account, with the node's estimate x 13/10 as its gas", async () => {
    h.fake.st.estimate = 25_000n;
    const s = await h.click("refresh");
    expect(text(s)).toMatch(/Move the gas address's tROME/);
    await h.click("move-start");
    expect(h.fake.st.sent).toHaveLength(1);
    const tx = parseTransaction(h.fake.st.sent[0]!.raw);
    const maxFee = (GAS_PRICE * 13n) / 10n;
    expect(tx.gas).toBe(32_500n); // never 21,000
    expect(tx.to?.toLowerCase()).toBe(dest().toLowerCase());
    expect(tx.value).toBe(TROME - 32_500n * maxFee);
    expect(h.state.last).toMatchObject({ status: "ok" });
    expect(h.notices[0]).toMatch(/^Moved .* tROME from the gas address to your quantum account/);
  });

  it("is not offered while the old account still holds something to move", async () => {
    h.fake.setToken(CC.address, old, 5n);
    expect(text(await h.click("refresh"))).toMatch(/Move to direct signing/);
    expect(text(await h.click("refresh"))).not.toMatch(/Move the gas address's tROME/);
  });

  it("is not offered when the gas address holds no more than its own fee, or nothing", async () => {
    h.fake.fund(gas, 1_000_000n);
    expect(text(await h.click("refresh"))).not.toMatch(MOVE);
    h.fake.fund(gas, 0n);
    expect(text(await h.click("refresh"))).not.toMatch(MOVE);
  });

  it("is not offered after it was made", async () => {
    await h.click("move-start");
    h.fake.fund(gas, 10_000n);
    expect(text(await h.click("refresh"))).not.toMatch(MOVE);
  });
});
