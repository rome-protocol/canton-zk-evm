import { describe, expect, it } from "vitest";
import { planFunding, type FundingInput } from "../src/funding.ts";
import { TX_GAS } from "../src/config.ts";

const TROME = 10n ** 18n;
const maxFee = 130_000_000_000n; // 130 gwei, the real run's
const base: FundingInput = { prefund: 286_000_000_000_000_000n, deposit: 0n, accountBalance: 0n, value: 0n, gasBalance: TROME, maxFee };

describe("who pays an operation's fee", () => {
  it("is the fee deposit when it already covers the prefund: no top-up", () => {
    const f = planFunding({ ...base, deposit: base.prefund });
    expect(f.paidBy).toBe("deposit");
    expect(f.topUp).toBe(0n);
    expect(f.gasNeeds).toBe(TX_GAS.handleOps * maxFee);
  });

  it("is the account itself when it holds the rest of the prefund and the value to send", () => {
    const f = planFunding({ ...base, deposit: 100_000_000_000_000_000n, accountBalance: TROME, value: 5n * 10n ** 17n });
    expect(f.paidBy).toBe("account");
    expect(f.topUp).toBe(0n);
  });

  it("is a top-up from the gas address when the account cannot pay it, for exactly the part the deposit lacks", () => {
    const f = planFunding({ ...base, deposit: 100_000_000_000_000_000n });
    expect(f.paidBy).toBe("gas address");
    expect(f.topUp).toBe(186_000_000_000_000_000n);
    expect(f.gasNeeds).toBe(f.topUp + TX_GAS.deposit * maxFee + TX_GAS.handleOps * maxFee);
  });

  it("tops up from the gas address when the account's tROME is what the person sends", () => {
    const f = planFunding({ ...base, accountBalance: TROME, value: TROME });
    expect(f.paidBy).toBe("gas address");
  });

  it("says what the gas address lacks, and is ready when it holds enough", () => {
    const short = planFunding({ ...base, gasBalance: 10n ** 17n });
    expect(short.gasMissing).toBe(short.gasNeeds - 10n ** 17n);
    expect(short.ready).toBe(false);
    const ok = planFunding({ ...base, gasBalance: base.prefund * 3n });
    expect(ok.gasMissing).toBe(0n);
    expect(ok.ready).toBe(true);
  });

  it("is not ready when the account holds less than the tROME to send", () => {
    const f = planFunding({ ...base, value: 5n, accountBalance: 4n, gasBalance: 10n * TROME });
    expect(f.valueMissing).toBe(1n);
    expect(f.ready).toBe(false);
  });
});
