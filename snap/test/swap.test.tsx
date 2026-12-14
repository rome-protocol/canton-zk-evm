// The home page's Swap: the router's quote, the calls it makes, and what the dialog shows of them.
import { decodeFunctionData, getAddress } from "viem";
import { beforeEach, describe, expect, it } from "vitest";
import { ROUTER, TOKENS, WTROME } from "../src/config.ts";
import { ROUTER_ABI } from "../src/router.ts";
import { BLOCK_TIME } from "./fake-chain.ts";
import { harness, holdVectorKey, text, vectorAddress, type Harness } from "./harness.ts";

const TROME = 10n ** 18n;
const CC = TOKENS.find((t) => t.symbol === "CC")!;
const hex = (b: Uint8Array) => `0x${Buffer.from(b).toString("hex")}` as const;
const pool = (a: string, b: string) => `${a},${b}`.toLowerCase();

let h: Harness;
let account: ReturnType<typeof vectorAddress>;
beforeEach(() => {
  h = harness(); holdVectorKey(h); account = vectorAddress("mldsa65");
  h.fake.fund(account, TROME);
  h.fake.setToken(CC.address, account, 50n * 10n ** 10n);
  h.fake.setToken(WTROME, account, 3n * TROME);
  h.fake.st.pools.set(pool(WTROME, CC.address), 7n); h.fake.st.pools.set(pool(CC.address, WTROME), 5n);
});

const swap = (f: Partial<{ from: string; to: string; amount: string; slippage: string }> = {}) => h.submit("swap-form", { from: "native", to: CC.address, amount: "0.1", slippage: "0.5", ...f });
const frames = () => h.fake.st.sent.filter((t) => t.kind === "frame");
const sender = () => frames()[0]!.frame!.frames.filter((f) => f.mode === 2);
const decode = (data: Uint8Array) => decodeFunctionData({ abi: ROUTER_ABI, data: hex(data) });

describe("the swap form", () => {
  it("opens with tROME and the listed tokens, with the balances, and a slippage of 0.5 %", async () => {
    const s = text(await h.click("open-swap"));
    expect(s).toMatch(/tROME \(1\)/);
    expect(s).toMatch(/CC \(50\)/);
    expect(s).toMatch(/Slippage, in percent/);
    expect(s).not.toMatch(/Other ERC-20/);
  });

  it("says No pool for this pair when the router cannot quote it, and opens no dialog", async () => {
    expect(text(await swap({ from: "native", to: WTROME }))).toMatch(/No pool for this pair/); // tROME is WtROME in the path: a pair with itself
    h.fake.st.pools.clear();
    expect(text(await swap())).toMatch(/No pool for this pair/);
    expect(h.dialogs).toHaveLength(0);
    expect(h.fake.st.sent).toHaveLength(0);
  });

  it("checks the amount, the slippage and what the account holds", async () => {
    expect(text(await swap({ amount: "abc" }))).toMatch(/must be a number/);
    expect(text(await swap({ slippage: "abc" }))).toMatch(/must be a number/);
    expect(text(await swap({ slippage: "100" }))).toMatch(/less than 100/);
    expect(text(await swap({ amount: "5" }))).toMatch(/The account holds 1 tROME/);
    expect(text(await swap({ from: CC.address, amount: "500" }))).toMatch(/The account holds 50 CC/);
    expect(h.dialogs).toHaveLength(0);
  });
});

describe("a swap from tROME", () => {
  it("is one swapExactETHForTokens call with the tROME as its value: the quote less the slippage, the account as the recipient, a deadline 20 minutes after the latest block", async () => {
    await swap({ amount: "0.1", slippage: "1" });
    const [call] = sender();
    expect(sender()).toHaveLength(1);
    expect(call).toMatchObject({ target: ROUTER, value: TROME / 10n, flags: 0 });
    const { functionName, args } = decode(call!.data);
    const quote = (TROME / 10n) * 7n;
    expect(functionName).toBe("swapExactETHForTokens");
    expect(args).toEqual([(quote * 9_900n) / 10_000n, [getAddress(WTROME), getAddress(CC.address)], getAddress(account), BLOCK_TIME + 1_200n]);
    expect(h.dialogs[0]).toMatch(/You pay\n0\.1 tROME/);
    expect(h.dialogs[0]).toMatch(/You get at least/);
    expect(h.dialogs[0]).toMatch(/Path\nWtROME > CC/);
    expect(h.dialogs[0]).not.toMatch(/Not paid to your account|Unknown call/);
    expect(h.notices[0]).toMatch(/^Sent 0\.1 tROME for at least/);
  });

  it("quotes at the block the Snap reads, by getAmountsOut on the router with the path [WtROME, token]", async () => {
    await swap();
    const q = h.fake.st.calls.find((c) => c.method === "eth_call" && (c.params[0] as { to: string }).to === ROUTER)!;
    expect(q.params[1]).toBe("pending");
  });
});

describe("a swap from a token", () => {
  it("is the approve of the exact amount to the router and then the swap, in ONE transaction, the approve flagged atomic", async () => {
    await swap({ from: CC.address, to: "native", amount: "2" });
    expect(frames()).toHaveLength(1);
    const [approve, swapCall] = sender();
    expect(approve).toMatchObject({ target: CC.address.toLowerCase(), value: 0n, flags: 4 });
    expect(hex(approve!.data)).toBe(`0x095ea7b3${ROUTER.slice(2).padStart(64, "0")}${(2n * 10n ** 10n).toString(16).padStart(64, "0")}`);
    expect(swapCall).toMatchObject({ target: ROUTER, value: 0n, flags: 0 });
    const { functionName, args } = decode(swapCall!.data);
    expect(functionName).toBe("swapExactTokensForETH");
    expect(args).toEqual([2n * 10n ** 10n, (2n * 10n ** 10n * 5n * 9_950n) / 10_000n, [getAddress(CC.address), getAddress(WTROME)], getAddress(account), BLOCK_TIME + 1_200n]);
    expect(h.dialogs[0]).toMatch(/Approval/);
    expect(h.dialogs[0]).toMatch(/Swap/);
    expect(h.dialogs[0]).not.toMatch(/Not the Swap's router/);
  });

  it("a token for a token is swapExactTokensForTokens", async () => {
    await swap({ from: WTROME, to: CC.address, amount: "1" });
    expect(decode(sender()[1]!.data).functionName).toBe("swapExactTokensForTokens");
  });

  it("sends nothing when the person rejects", async () => {
    h.approve = false;
    await swap({ from: CC.address, to: "native", amount: "2" });
    expect(h.fake.st.sent).toHaveLength(0);
    expect(h.dialogs).toHaveLength(1);
  });
});
