import { describe, expect, it } from "vitest";
import { Plain, plainReadError, plainSendError, READ_FAILED, receiptOutcome, SEND_LIMIT } from "../src/plain.ts";

describe("the words of a failed frame send", () => {
  it("names the public RPC's send limit, but only for the refusal of the send itself", () => {
    const limit = Object.assign(new Error("429 rate limit"), { code: -32005 });
    expect(plainSendError(limit)).toBe(SEND_LIMIT);
    expect(plainSendError(limit, false)).toBe(READ_FAILED);
  });
  it("names an account that does not cover the send", () => {
    for (const m of ["the sender's balance does not cover max_fee plus the values", "insufficient funds for gas * price + value"]) expect(plainSendError(new Error(m))).toMatch(/does not hold enough tROME/);
  });
  it("names an earlier send still pending, and says to send again", () => {
    for (const m of ["nonce too low", "already known", "replacement transaction underpriced"]) expect(plainSendError(new Error(m))).toMatch(/still being processed.*send again/i);
  });
  it("names a fee the network refused", () => {
    for (const m of ["max fee below the pool's minimum", "max_fee too low"]) expect(plainSendError(new Error(m))).toMatch(/refused the fee/);
  });
  it("names MetaMask's refusal, and gives the first line of anything else", () => {
    expect(plainSendError(Object.assign(new Error("User rejected the request."), { code: 4001 }))).toMatch(/Cancelled/);
    expect(plainSendError(new Error("boom\nsecond line"))).toBe("boom");
  });
  it("a read that fails says the network could not be read; a plain message is kept", () => {
    expect(plainReadError(new Error("Failed to fetch"))).toBe(READ_FAILED);
    expect(plainReadError(new Plain("Wait."))).toBe("Wait.");
  });
});

describe("a receipt's status", () => {
  it("1 is ok, 0 is a failed transaction whose fee was used, and a receipt without a status is ok", () => {
    expect(receiptOutcome({ status: "0x1" })).toEqual({ ok: true });
    expect(receiptOutcome({})).toEqual({ ok: true });
    const r = receiptOutcome({ status: "0x0" });
    expect(r.ok === false && r.reason).toMatch(/network fee was used/);
  });
});
