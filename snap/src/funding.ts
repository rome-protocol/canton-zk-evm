// Who pays what for one send. Two things are paid: the operation's prefund (the EntryPoint takes it from the account's fee deposit, then from its balance, and refunds what the operation does not use),
// and the two ordinary transactions of the gas key (the handleOps transaction, and a top-up of the account's deposit when needed). The gas key is refunded the used fee as the handleOps beneficiary.
import { TX_GAS } from "./config.ts";

export interface FundingInput {
  /** The most the EntryPoint holds for the operation: every gas limit at the maximum fee. */
  prefund: bigint;
  /** The account's deposit at the EntryPoint. */
  deposit: bigint;
  /** The account's own tROME. */
  accountBalance: bigint;
  /** The tROME the send itself moves out of the account (0 for a token). */
  value: bigint;
  /** The gas address's tROME. */
  gasBalance: bigint;
  /** The maximum fee per gas of the gas key's transactions, in wei. */
  maxFee: bigint;
}

export interface Funding {
  paidBy: "deposit" | "account" | "gas address";
  /** What the gas key pays into the account's deposit before the operation (0 unless paidBy is "gas address"). */
  topUp: bigint;
  /** The most the gas address needs for this send: its transactions' fees at their limits, plus the top-up. */
  gasNeeds: bigint;
  gasMissing: bigint;
  /** The tROME the account lacks for the value it is asked to send. */
  valueMissing: bigint;
  ready: boolean;
}

export function planFunding(i: FundingInput): Funding {
  const shortfall = i.prefund > i.deposit ? i.prefund - i.deposit : 0n;
  const paidBy = shortfall === 0n ? "deposit" : i.accountBalance >= shortfall + i.value ? "account" : "gas address";
  const topUp = paidBy === "gas address" ? shortfall : 0n;
  const gasNeeds = TX_GAS.handleOps * i.maxFee + (topUp > 0n ? topUp + TX_GAS.deposit * i.maxFee : 0n);
  const gasMissing = gasNeeds > i.gasBalance ? gasNeeds - i.gasBalance : 0n;
  const valueMissing = i.value > i.accountBalance ? i.value - i.accountBalance : 0n;
  return { paidBy, topUp, gasNeeds, gasMissing, valueMissing, ready: gasMissing === 0n && valueMissing === 0n };
}
