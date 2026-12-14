// The review is decoded from the frames of the unsigned transaction: every row kind, at both levels, with the vector seeds' keys.
import { encodeFunctionData, formatUnits, getAddress, maxUint256, type Address, type Hex } from "viem";
import { describe, expect, it } from "vitest";
import { directAddress, directKey, unsignedSend, type Level } from "../../shared/pq/frame.ts";
import { ROUTER, TOKENS, WTROME } from "../src/config.ts";
import { items, review } from "../src/review.tsx";
import { ROUTER_ABI } from "../src/router.ts";
import { makeRpc } from "../src/rpc.ts";
import { encodeApprove, encodeTransfer } from "../src/tokens.ts";
import { createFakeChain } from "./fake-chain.ts";
import { allText, assertInterface } from "./helpers.ts";
import { vectorSeed } from "./harness.ts";

const CC = TOKENS.find((t) => t.symbol === "CC")!.address;
const OTHER = getAddress("0x5555555555555555555555555555555555555555");
const STRANGER = getAddress("0x2222222222222222222222222222222222222222");
const TROME = 10n ** 18n;
const GWEI = 10n ** 9n;

const swapData = (name: "swapExactETHForTokens" | "swapExactTokensForETH" | "swapExactTokensForTokens", to: Address, path: Address[]): Hex =>
  encodeFunctionData({ abi: ROUTER_ABI, functionName: name, args: (name === "swapExactETHForTokens" ? [5n * 10n ** 9n, path, to, 1_700_001_200n] : [10n ** 10n, 5n * 10n ** 9n, path, to, 1_700_001_200n]) as never });

/** The review of a transaction of the vector seed's key at a level, as the dialog's text. */
async function reviewed(level: Level, calls: { to: Address; value?: bigint; data?: Hex }[]) {
  const key = directKey(vectorSeed(level), level), account = directAddress(level, key.publicKey);
  const tx = unsignedSend({ level, publicKey: key.publicKey, nonce: 0n, baseFee: 7n, tip: 100n * GWEI, calls: calls.map((c) => ({ to: c.to, value: c.value ?? 0n, data: c.data ?? "0x", gas: 100_000n })) });
  const fake = createFakeChain();
  fake.st.metas.set(OTHER.toLowerCase(), { symbol: "OTH", decimals: 6 });
  const ui = await review(makeRpc({ request: ({ method, params }) => fake.request(method, params) }), { account, level, tx });
  assertInterface(ui);
  return { tx, account, text: allText(ui as never) };
}

describe("every row kind", () => {
  for (const level of ["mldsa65", "mldsa87"] as const) {
    const name = level === "mldsa65" ? "ML-DSA-65" : "ML-DSA-87";
    it(`${level}: a send of tROME, a transfer, an approval of the router, a swap, the fee, the network and the signature`, async () => {
      const r = await reviewed(level, [
        { to: STRANGER, value: 3n * TROME / 2n },
        { to: CC, data: encodeTransfer(STRANGER, 12n * 10n ** 9n) },
        { to: CC, data: encodeApprove(ROUTER, 10n ** 10n) },
        { to: ROUTER, data: swapData("swapExactTokensForETH", directAddress(level, directKey(vectorSeed(level), level).publicKey), [CC, WTROME]) },
      ]);
      expect(r.text).toContain(r.account);
      expect(r.text).toContain(`${name} account`);
      expect(r.text).toMatch(/Send\nAmount\n1\.5 tROME/);
      expect(r.text).toContain(STRANGER);
      expect(r.text).toMatch(/Amount\n1\.2 CC/);
      expect(r.text).toMatch(/Approval\nToken\nCC/);
      expect(r.text).toMatch(/Amount\n1 CC/);
      expect(r.text).toContain(getAddress(ROUTER));
      expect(r.text).toMatch(/Swap\nYou pay\n1 CC\nYou get at least\n0\.000000005 tROME\nPath\nCC > WtROME/);
      expect(r.text).toContain(`Network fee up to\n${formatUnits(r.tx.maxFee, 18)} tROME`);
      expect(r.text).toMatch(/Network\nOstia TestNet/);
      expect(r.text).toContain(`Signature\n${name} (post-quantum)`);
      expect(r.text).not.toMatch(/Unknown call|Not the Swap's router|Not paid to your account/);
    });
  }

  it("the three swap selectors are read: tROME in, tROME out, token for token", async () => {
    const r = await reviewed("mldsa65", [
      { to: ROUTER, value: TROME, data: swapData("swapExactETHForTokens", directAddress("mldsa65", directKey(vectorSeed("mldsa65"), "mldsa65").publicKey), [WTROME, CC]) },
    ]);
    expect(r.text).toMatch(/You pay\n1 tROME/);
    expect(r.text).toMatch(/You get at least\n0\.5 CC/);
    expect(r.text).toMatch(/Path\nWtROME > CC/);
  });

  it("an approval of everything is called unlimited, and a spender other than the router is marked", async () => {
    const r = await reviewed("mldsa65", [{ to: CC, data: encodeApprove(STRANGER, maxUint256) }]);
    expect(r.text).toMatch(/Amount\nunlimited/);
    expect(r.text).toMatch(/Not the Swap's router/);
    expect(r.text).toContain(STRANGER);
  });

  it("a recipient other than the account is shown and marked", async () => {
    const r = await reviewed("mldsa65", [{ to: ROUTER, data: swapData("swapExactTokensForTokens", STRANGER, [CC, WTROME]) }]);
    expect(r.text).toMatch(/Not paid to your account/);
    expect(r.text).toMatch(/Recipient/);
    expect(r.text).toContain(STRANGER);
  });

  it("a token the Snap does not list is shown with its address and read by the token's own decimals", async () => {
    const r = await reviewed("mldsa65", [{ to: OTHER, data: encodeTransfer(STRANGER, 2_500_000n) }]);
    expect(r.text).toContain(OTHER);
    expect(r.text).toMatch(/Token contract/);
    expect(r.text).toMatch(/Amount\n2\.5 OTH 0x555555/);
  });

  it("a token that does not answer is shown in base units", async () => {
    const dead = getAddress("0x6666666666666666666666666666666666666666");
    const r = await reviewed("mldsa65", [{ to: dead, data: encodeTransfer(STRANGER, 2_500_000n) }]);
    expect(r.text).toMatch(/Amount\n2500000 base units of token 0x666666/);
  });
});

describe("what is not a send, an approval or a swap of the router is an unknown call under a warning, never a swap", () => {
  const me = directAddress("mldsa65", directKey(vectorSeed("mldsa65"), "mldsa65").publicKey);
  const cases: [string, { to: Address; value?: bigint; data?: Hex }][] = [
    ["a swap selector to another target", { to: STRANGER, data: swapData("swapExactTokensForTokens", me, [CC, WTROME]) }],
    ["a selector nobody here knows", { to: STRANGER, data: "0xdeadbeef" }],
    ["a transfer that also carries tROME", { to: CC, value: 1n, data: encodeTransfer(STRANGER, 1n) }],
    ["a token swap that also carries tROME", { to: ROUTER, value: 1n, data: swapData("swapExactTokensForTokens", me, [CC, WTROME]) }],
    ["a transfer with bytes after its arguments", { to: CC, data: `${encodeTransfer(STRANGER, 1n)}00` as Hex }],
    ["short data", { to: STRANGER, data: "0x1234" }],
    ["a swap with no path", { to: ROUTER, data: swapData("swapExactTokensForTokens", me, []) }],
    ["a swap with a path of one token", { to: ROUTER, value: 1n, data: swapData("swapExactETHForTokens", me, [WTROME]) }],
    ["a read of the router", { to: ROUTER, data: encodeFunctionData({ abi: ROUTER_ABI, functionName: "getAmountsOut", args: [1n, [CC, WTROME]] }) }],
  ];
  for (const [name, call] of cases) {
    it(name, async () => {
      const r = await reviewed("mldsa65", [call]);
      expect(r.text).toMatch(/Unknown call/);
      expect(r.text).toContain(call.to);
      expect(r.text).toMatch(/Call data starts with/);
      expect(r.text).not.toMatch(/You pay|Amount\n.* CC\n/);
      expect(items(r.tx)[0]!.kind).toBe("unknown");
    });
  }
  it("shows the value and the first four bytes of the call", async () => {
    const r = await reviewed("mldsa65", [{ to: STRANGER, value: TROME, data: "0xdeadbeef00" }]);
    expect(r.text).toMatch(/Value\n1 tROME/);
    expect(r.text).toMatch(/Call data starts with\n0xdeadbeef/);
  });
});

describe("only the sender frames are read", () => {
  it("the proof, deploy and verify frames of the account are not rows, and a first send reads the same as a later one", async () => {
    const first = await reviewed("mldsa65", [{ to: STRANGER, value: 1n }]);
    expect(first.tx.frames.length).toBe(4);
    expect(items(first.tx)).toEqual([{ kind: "send", to: STRANGER, asset: null, amount: 1n }]);
  });
});
