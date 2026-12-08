import { describe, expect, it } from "vitest";
import { formatAmount, parseAmount } from "../src/amount.ts";

describe("amounts the person types", () => {
  it("reads decimals up to the token's own", () => {
    expect(parseAmount("1.5", 18)).toEqual({ ok: true, value: 1_500_000_000_000_000_000n });
    expect(parseAmount("0.0000000001", 10)).toEqual({ ok: true, value: 1n });
    expect(parseAmount(" 2 ", 10)).toEqual({ ok: true, value: 20_000_000_000n });
    expect(parseAmount(".5", 18)).toEqual({ ok: true, value: 500_000_000_000_000_000n });
  });
  it("refuses an empty, zero, negative, non-numeric or too fine amount in words", () => {
    expect(parseAmount("", 18)).toMatchObject({ ok: false, error: expect.stringMatching(/enter an amount/i) });
    expect(parseAmount("0", 18)).toMatchObject({ ok: false, error: expect.stringMatching(/more than 0/i) });
    expect(parseAmount("0.0", 18)).toMatchObject({ ok: false });
    expect(parseAmount("-1", 18)).toMatchObject({ ok: false, error: expect.stringMatching(/number/i) });
    expect(parseAmount("1e3", 18)).toMatchObject({ ok: false });
    expect(parseAmount("1,5", 18)).toMatchObject({ ok: false, error: expect.stringMatching(/point/i) });
    expect(parseAmount("0.00000000001", 10)).toMatchObject({ ok: false, error: expect.stringMatching(/10 decimals/) });
  });
  it("refuses a very long malformed amount at once (the check runs in linear time)", () => {
    const started = performance.now();
    expect(parseAmount(`${"1".repeat(200_000)}x`, 18)).toMatchObject({ ok: false, error: expect.stringMatching(/number/i) });
    expect(parseAmount(`${"1".repeat(200_000)}.${"1".repeat(200_000)}x`, 18)).toMatchObject({ ok: false });
    expect(performance.now() - started).toBeLessThan(500);
  });
  it("reads the same strings as before: a trailing point, a leading point, no digits", () => {
    expect(parseAmount("1.", 18)).toEqual({ ok: true, value: 1_000_000_000_000_000_000n });
    expect(parseAmount(".", 18)).toMatchObject({ ok: false });
    expect(parseAmount("1.2.3", 18)).toMatchObject({ ok: false });
  });
  it("shows an amount with at most 6 decimals and no trailing zeros", () => {
    expect(formatAmount(0n, 18)).toBe("0");
    expect(formatAmount(1_500_000_000_000_000_000n, 18)).toBe("1.5");
    expect(formatAmount(286_000_000_000_000_000n, 18)).toBe("0.286");
    expect(formatAmount(1n, 18)).toBe("<0.000001");
    expect(formatAmount(20_000_000_001n, 10)).toBe("2");
    expect(formatAmount(123_456_789_123_456_789n, 18)).toBe("0.123456");
  });
});
