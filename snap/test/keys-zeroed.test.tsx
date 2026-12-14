// Every ML-DSA signing key the Snap makes is zeroed once it is used: the home page, the Swap page's handler and the move. The two key makers are wrapped to keep each key they give.
import { getAddress } from "viem";
import { generatePrivateKey, privateKeyToAddress } from "viem/accounts";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { handle } from "../src/handler.ts";
import { makeRpc } from "../src/rpc.ts";
import { ROUTER, TOKENS, WTROME } from "../src/config.ts";
import { encodeApprove } from "../src/tokens.ts";
import { harness, holdVectorKey, vectorAddress, type Harness } from "./harness.ts";
import { allText, assertInterface } from "./helpers.ts";

const made = vi.hoisted(() => [] as Uint8Array[]);
vi.mock("../../shared/pq/frame.ts", async (orig) => {
  const m = await orig<typeof import("../../shared/pq/frame.ts")>();
  return { ...m, directKey: (...a: Parameters<typeof m.directKey>) => { const k = m.directKey(...a); made.push(k.signingKey); return k; } };
});
vi.mock("../../shared/pq/signer.ts", async (orig) => {
  const m = await orig<typeof import("../../shared/pq/signer.ts")>();
  return { ...m, keyFromSeed: (...a: Parameters<typeof m.keyFromSeed>) => { const k = m.keyFromSeed(...a); made.push(k.signingKey); return k; } };
});

const TROME = 10n ** 18n;
const RECIPIENT = "0x2222222222222222222222222222222222222222";
const CC = TOKENS.find((t) => t.symbol === "CC")!.address;
const zeroed = () => { expect(made.length).toBeGreaterThan(0); for (const k of made) expect(k.every((b) => b === 0)).toBe(true); };

let h: Harness;
beforeEach(() => { made.length = 0; h = harness(); holdVectorKey(h); h.fake.fund(vectorAddress("mldsa65"), TROME); });

describe("signing keys are zeroed after use", () => {
  it("the home page: showing the account, and a send that is approved", async () => {
    await h.click("refresh");
    zeroed();
    made.length = 0;
    await h.submit("send-form", { asset: "native", custom: "", to: RECIPIENT, amount: "0.1" });
    expect(h.fake.st.sent).toHaveLength(1);
    zeroed();
  });

  it("the home page: a send that is rejected", async () => {
    h.approve = false;
    await h.submit("send-form", { asset: "native", custom: "", to: RECIPIENT, amount: "0.1" });
    expect(h.fake.st.sent).toHaveLength(0);
    zeroed();
  });

  it("the Swap page's handler: account, and sendCalls", async () => {
    const d = { store: { load: async () => structuredClone(h.state), save: async () => {} }, rpc: makeRpc({ request: ({ method, params }) => h.fake.request(method, params) }), async confirm(c: unknown) { assertInterface(c); allText(c as never); return true; } };
    await handle(d as never, "account", undefined);
    zeroed();
    made.length = 0;
    await handle(d as never, "sendCalls", { calls: [{ to: CC, value: "0x0", data: encodeApprove(ROUTER, 10n ** 10n) }] });
    expect(h.fake.st.sent).toHaveLength(1);
    zeroed();
  });

  it("the move: its plan, and the signature of its operation", async () => {
    const gasKey = generatePrivateKey(), gas = privateKeyToAddress(gasKey);
    holdVectorKey(h, "mldsa65", { gasKey });
    const { keyFromSeed } = await vi.importActual<typeof import("../../shared/pq/signer.ts")>("../../shared/pq/signer.ts");
    const key = keyFromSeed(Uint8Array.from(Buffer.from(h.state.seed!, "hex")));
    const old = getAddress(h.fake.addrOfKey(key.publicKey));
    h.fake.st.keys.set(old.toLowerCase(), key.publicKey); h.fake.st.deployed.add(old.toLowerCase());
    h.fake.fund(gas, TROME); h.fake.fund(old, 2n * TROME); h.fake.setToken(WTROME, old, TROME);
    await h.click("refresh");
    zeroed();
    made.length = 0;
    await h.click("move-start");
    expect(h.fake.st.sent.some((t) => t.kind === "handleOps")).toBe(true);
    zeroed();
  });
});
