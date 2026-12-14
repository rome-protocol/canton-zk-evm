// The home page's Send, and frame-send.ts under it: what is read, what is refused before any dialog, what the dialog shows, and the one transaction that goes out on Approve.
import { formatUnits, getAddress, toHex } from "viem";
import { beforeEach, describe, expect, it } from "vitest";
import { FALLBACK_GAS, MIN_TIP, TOKENS } from "../src/config.ts";
import { BASE_FEE, POOL, UNRESTRICTED_METHODS } from "./fake-chain.ts";
import { find } from "./helpers.ts";
import { harness, holdVectorKey, text, vectorAddress, type Harness } from "./harness.ts";

const TROME = 10n ** 18n;
const CC = TOKENS.find((t) => t.symbol === "CC")!;
const RECIPIENT = "0x2222222222222222222222222222222222222222";
const hex = (b: Uint8Array) => `0x${Buffer.from(b).toString("hex")}`;

let h: Harness;
let account: ReturnType<typeof vectorAddress>;
beforeEach(() => { h = harness(); holdVectorKey(h); account = vectorAddress("mldsa65"); h.fake.fund(account, TROME); });

/** Presses Review and send. */
const send = (f: Partial<{ asset: string; custom: string; to: string; amount: string }> = {}) => h.submit("send-form", { asset: "native", custom: "", to: RECIPIENT, amount: "0.1", ...f });
const frames = () => h.fake.st.sent.filter((t) => t.kind === "frame");

describe("the send form", () => {
  it("opens with the balances in the choices", async () => {
    h.fake.setToken(CC.address, account, 7n * 10n ** 10n);
    const s = text(await h.click("open-send"));
    expect(s).toMatch(/tROME \(1\)/);
    expect(s).toMatch(/CC \(7\)/);
    expect(s).toMatch(/Other ERC-20 token/);
    expect(s).toMatch(/Reject there sends nothing/);
  });

  it("will not open on another network", async () => {
    h.fake.st.chainId = 56;
    expect(text(await h.click("open-send"))).toMatch(/Switch to Ostia TestNet/);
  });

  it("tells the person what is wrong with the address and the amount, in the fields, and keeps what was typed", async () => {
    expect(text(await send({ to: "0x123" }))).toMatch(/Paste the address to send to/);
    expect(text(await send({ to: "0x0000000000000000000000000000000000000000" }))).toMatch(/zero address/);
    expect(text(await send({ amount: "" }))).toMatch(/Enter an amount/);
    expect(text(await send({ amount: "abc" }))).toMatch(/must be a number/);
    expect(text(await send({ amount: "5" }))).toMatch(/The account holds 1 tROME/);
    expect(text(await send({ asset: "other", custom: "nope" }))).toMatch(/Paste the token's address/);
    expect(text(await send({ asset: "other", custom: "0x000000000000000000000000000000000000dEaD" }))).toMatch(/not an ERC-20 token/);
    expect(h.dialogs).toHaveLength(0);
    expect(h.fake.st.sent).toHaveLength(0);
    const kept = await send({ to: "0x123", amount: "0.5" });
    expect(find(kept!.ui as never, (e) => e.type === "Input" && e.props.name === "amount")[0]!.props.value).toBe("0.5");
  });

  it("does not send an ERC-20 the account does not hold, or more than it holds", async () => {
    h.fake.setToken(CC.address, account, 10n ** 10n);
    expect(text(await send({ asset: CC.address, amount: "2" }))).toMatch(/The account holds 1 CC/);
    expect(h.dialogs).toHaveLength(0);
  });
});

describe("before any dialog", () => {
  it("refuses in plain words when the account cannot pay the fee and the amount, and opens no dialog", async () => {
    h.fake.fund(account, 10n ** 15n);
    const s = text(await send({ amount: "0.0005" }));
    expect(s).toMatch(/does not hold enough tROME for this send/);
    expect(s).toMatch(/it needs up to 0\.\d+ tROME/);
    expect(h.dialogs).toHaveLength(0);
    expect(h.fake.st.sent).toHaveLength(0);
  });

  it("refuses an amount the account holds whole, since the fee comes on top of it", async () => {
    h.fake.fund(account, TROME / 10n);
    expect(text(await send({ amount: "0.1" }))).toMatch(/does not hold enough tROME/);
    expect(h.dialogs).toHaveLength(0);
  });

  it("will not send from another network", async () => {
    h.fake.st.chainId = 56;
    expect(text(await send())).toMatch(/Switch to Ostia TestNet/);
    expect(h.dialogs).toHaveLength(0);
  });
});

describe("the dialog", () => {
  it("shows the decoded send, from the frames: the account and its level, to, amount, the fee up to the transaction's max fee, the network, and the one signature", async () => {
    h.approve = false;
    await send({ amount: "0.25" });
    const d = h.dialogs[0]!;
    expect(d).toContain(account);
    expect(d).toMatch(/ML-DSA-65 account/);
    expect(d).toContain(RECIPIENT);
    expect(d).toContain("0.25 tROME");
    expect(d).toMatch(/Network fee up to\n0\.\d+ tROME/);
    expect(d).toMatch(/Network\nOstia TestNet/);
    expect(d).toMatch(/Signature\nML-DSA-65 \(post-quantum\)/);
    expect(d).toMatch(/Reject sends nothing/);
    expect(d).not.toMatch(/gas key|ECDSA/i);
  });

  it("signs and sends nothing when the person rejects, and lets the lock go: the next send goes through", async () => {
    h.approve = false;
    let sentBefore = -1;
    h.beforeConfirm = () => { sentBefore = h.fake.st.sent.length; };
    expect(await send()).toBeNull();
    expect(sentBefore).toBe(0);
    expect(h.fake.st.calls.some((c) => c.method === "eth_sendRawTransaction")).toBe(false);
    expect(h.state.last).toBeUndefined();
    expect(h.notices).toHaveLength(0);
    h.approve = true;
    await send();
    expect(frames()).toHaveLength(1);
  });
});

describe("Approve", () => {
  it("sends ONE frame transaction from the account, the first with its deploy frame, its max fee the one that was shown, and the node's hash is kept as a pending send", async () => {
    expect(await send({ amount: "0.1" })).toBeNull(); // the confirmation deleted the home page: nothing is shown on it
    expect(h.homeDeleted).toBe(true);
    const [tx] = frames();
    expect(h.fake.st.sent).toHaveLength(1);
    const f = tx!.frame!;
    expect(f.sender).toBe(account.toLowerCase());
    expect(f.nonce).toBe(0n);
    expect(f.frames.map((x) => x.mode)).toEqual([3, 0, 1, 2]);
    expect(f.frames[3]).toMatchObject({ target: RECIPIENT, value: TROME / 10n, flags: 0 });
    expect(h.dialogs[0]).toContain(`Network fee up to\n${formatUnits(f.maxFee, 18)} tROME`); // the fake checked the signature and the fee terms
    expect(h.state.last).toMatchObject({ status: "pending", txHash: tx!.hash });
    expect(h.notices[0]).toMatch(/^Sent 0\.1 tROME to 0x222222/);
    expect(text(await h.click("refresh"))).toMatch(/Your last send went through/);
    expect(h.state.last?.status).toBe("ok");
  });

  it("the next send is at nonce 1 and has no deploy frame", async () => {
    await send();
    await send();
    expect(frames().map((t) => [t.frame!.nonce, t.frame!.frames.map((x) => x.mode)])).toEqual([[0n, [3, 0, 1, 2]], [1n, [3, 1, 2]]]);
  });

  it("sends an ERC-20 as a transfer call of its contract, and another token by its address with the contract on the dialog", async () => {
    h.fake.setToken(CC.address, account, 20n * 10n ** 10n);
    await send({ asset: CC.address, amount: "1.5" });
    const sender = frames()[0]!.frame!.frames[3]!;
    expect(sender.target).toBe(CC.address.toLowerCase());
    expect(hex(sender.data)).toContain("a9059cbb");
    expect(hex(sender.data)).toContain(RECIPIENT.slice(2));
    expect(h.dialogs[0]).toMatch(/Amount\n1\.5 CC/);
    h.approve = false;
    h.dialogs.length = 0;
    const other = "0x5555555555555555555555555555555555555555";
    h.fake.st.metas.set(other, { symbol: "OTH", decimals: 6 });
    h.fake.setToken(other, account, 3_000_000n);
    await send({ asset: "other", custom: other, amount: "2" });
    expect(h.dialogs[0]).toContain(getAddress(other));
    expect(h.dialogs[0]).toMatch(/Token contract/);
    expect(h.dialogs[0]).toMatch(/Amount\n2 OTH 0x555555/);
  });

  it("sends at the account's chosen level: the ML-DSA-87 verifier, its account and its signature, all checked by the fake node", async () => {
    await h.click("level-mldsa87");
    h.fake.fund(vectorAddress("mldsa87"), TROME);
    await send();
    const tx = frames()[0]!;
    expect(tx.level).toBe("mldsa87");
    expect(tx.frame!.sender).toBe(vectorAddress("mldsa87").toLowerCase());
    expect(tx.frame!.frames[0]!.target).toBe("0x0000000000000000000000000000000000007714");
    expect(h.dialogs[0]).toMatch(/Signature\nML-DSA-87 \(post-quantum\)/);
  });
});

describe("the fee and the gas of a send", () => {
  it("uses the base fee of the latest block and a tip of at least 100 gwei; a higher tip of the node is kept", async () => {
    await send();
    const low = frames()[0]!.frame!;
    expect(low.maxPriorityFeePerGas).toBe(MIN_TIP);
    h.fake.st.gasPrice = BASE_FEE + 3n * MIN_TIP;
    await send();
    const high = frames()[1]!.frame!;
    expect(high.maxPriorityFeePerGas).toBe(3n * MIN_TIP);
    expect(high.maxFee).toBeGreaterThan(low.maxFee);
  });

  it("reads the fee only through methods MetaMask lets a Snap call: the node refuses any other with method-not-found", async () => {
    await expect(h.fake.request("eth_maxPriorityFeePerGas")).rejects.toMatchObject({ code: -32601 });
    h.fake.st.calls.length = 0;
    await send();
    expect(frames()).toHaveLength(1);
    expect(h.fake.st.calls.map((c) => c.method).filter((m) => !UNRESTRICTED_METHODS.includes(m))).toEqual([]);
  });

  it("sizes a call by the node's estimate from the account times 13/10, else the call's own gas, else 300,000", async () => {
    h.fake.st.estimate = 50_000n;
    await send();
    expect(frames()[0]!.frame!.frames[3]!.execLimit).toBe(65_000n);
    h.fake.st.estimate = null;
    await send();
    expect(frames()[1]!.frame!.frames[2]!.execLimit).toBe(FALLBACK_GAS);
  });

  it("the estimate is asked of the account's own address, with the call's value and data", async () => {
    await send({ amount: "0.1" });
    const est = h.fake.st.calls.find((c) => c.method === "eth_estimateGas")!;
    expect(est.params[0]).toMatchObject({ from: account, to: RECIPIENT, value: toHex(TROME / 10n), data: "0x" });
  });
});

describe("when the network changes under the person's hands", () => {
  it("sends nothing when MetaMask is switched to another network while the confirmation is open", async () => {
    h.beforeConfirm = () => { h.fake.st.chainId = 56; };
    expect(await send()).toBeNull(); // the confirmation deleted the home page: the outcome is kept and notified
    expect(h.fake.st.sent).toHaveLength(0);
    expect(h.fake.st.calls.some((c) => c.method === "eth_sendRawTransaction")).toBe(false);
    expect(h.state.last).toMatchObject({ status: "failed" });
    expect(h.state.last?.reason).toMatch(/not on Ostia TestNet/);
    expect(h.notices[0]).toMatch(/did not go through/);
  });
});

describe("one send at a time", () => {
  it("a second send while the first is waiting for the person is refused in plain words, with nothing signed for it", async () => {
    let release!: () => void;
    h.confirmHold = new Promise<void>((r) => { release = r; });
    let second: Awaited<ReturnType<typeof send>> = null;
    h.beforeConfirm = () => { h.beforeConfirm = null; void send().then((r) => { second = r; release(); }); };
    await send();
    expect(text(second)).toMatch(/A send is already running/);
    expect(frames()).toHaveLength(1);
  });
});

describe("when the node says no", () => {
  const failed = async (message: string, code?: number) => {
    h.fake.st.sendError = { message, ...(code === undefined ? {} : { code }) };
    expect(await send()).toBeNull();
    expect(h.state.last).toMatchObject({ status: "failed" });
    expect(h.state.last?.txHash).toBeUndefined();
    expect(h.notices[0]).toMatch(/did not go through/);
    return h.state.last!.reason!;
  };
  it("names the public RPC's send limit", async () => { expect(await failed("rate limit exceeded", -32005)).toMatch(/60 an hour and 20 at once/); });
  it("names an earlier send still pending as a nonce refusal: send again", async () => { expect(await failed(POOL.Nonce)).toMatch(/still being processed.*send again/); });
  it("names a fee the network refused: send again", async () => {
    for (const m of [POOL.MaxFee, POOL.PriorityFeeBelowMinimum]) expect(await failed(m)).toMatch(/refused the fee.*Send again/);
  });
  it("names a balance that does not cover the send", async () => { for (const m of [POOL.PayerBalance, POOL.SenderBalance]) expect(await failed(m)).toMatch(/does not hold enough tROME/); });
  it("does not retry by itself: one attempt reached the node", async () => {
    await failed(POOL.Nonce);
    expect(h.fake.st.calls.filter((c) => c.method === "eth_sendRawTransaction")).toHaveLength(1);
  });
});

describe("the result of a send comes from the receipt's status", () => {
  it("a send not in a block yet stays pending on Refresh, and is settled by the receipt later", async () => {
    h.fake.st.mineAfterPolls = 1;
    await send();
    expect(text(await h.click("refresh"))).toMatch(/Your last send is on its way/);
    expect(h.state.last?.status).toBe("pending");
    expect(text(await h.click("refresh"))).toMatch(/Your last send went through/);
  });

  it("a receipt with status 0 is a failed send", async () => {
    await send();
    (h.fake.st.receipts.get(frames()[0]!.hash) as { status: string }).status = "0x0";
    const s = text(await h.click("refresh"));
    expect(s).toMatch(/Your last send failed/);
    expect(s).toMatch(/network fee was used/);
    expect(h.state.last?.status).toBe("failed");
  });
});
