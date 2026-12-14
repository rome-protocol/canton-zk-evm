// The home page's Send screen: the form, and the call it makes. The call is sent by frame-send.ts, which shows and signs it.
import { Box, Button, Dropdown, Field, Form, Heading, Input, Option, Text } from "@metamask/snaps-sdk/jsx";
import type { JSXElement } from "@metamask/snaps-sdk/jsx";
import { getAddress, isAddress, type Address } from "viem";
import { formatAmount, parseAmount } from "./amount.ts";
import { TOKENS, type Token } from "./config.ts";
import type { Request } from "./frame-send.ts";
import type { Rpc } from "./rpc.ts";
import { encodeTransfer, readToken, tokenBalance } from "./tokens.ts";
import { noticeEl, short, Step, type Notice } from "./ui.tsx";
import type { SendChain } from "../../shared/pq/chain.ts";

export interface SendOption { value: string; label: string }
export interface SendForm { asset: string; custom: string; to: string; amount: string }
type Errors = Partial<Record<keyof SendForm, string>>;
export const str = (v: unknown): string => (typeof v === "string" ? v : "");

export const SendScreen = ({ options, form, errors, notice }: { options: readonly SendOption[]; form: SendForm; errors?: Errors; notice?: Notice }): JSXElement => (
  <Box>
    <Heading>Send from your quantum account</Heading>
    <Step n={3} />
    {noticeEl(notice)}
    <Form name="send-form">
      <Field label="What to send" error={errors?.asset}>
        <Dropdown name="asset" value={form.asset}>{options.map((o) => <Option value={o.value}>{o.label}</Option>)}</Dropdown>
      </Field>
      <Field label="Token address, only for Other ERC-20" error={errors?.custom}>
        <Input name="custom" type="text" placeholder="0x..." value={form.custom} />
      </Field>
      <Field label="To" error={errors?.to}>
        <Input name="to" type="text" placeholder="0x... address on Ostia" value={form.to} />
      </Field>
      <Field label="Amount" error={errors?.amount}>
        <Input name="amount" type="text" placeholder="0.0" value={form.amount} />
      </Field>
      <Button type="submit" name="send-submit" variant="primary">Review and send</Button>
    </Form>
    <Text color="muted" size="sm">You review the send in MetaMask before anything is signed. Reject there sends nothing.</Text>
    <Button name="send-back">Back</Button>
  </Box>
);

/** tROME and the listed tokens with what the account holds. */
export async function holdings(d: { rpc: Rpc; chain: SendChain }, account: Address): Promise<SendOption[]> {
  const [bal, ...held] = await Promise.all([d.chain.balance(account), ...TOKENS.map((t) => tokenBalance(d.rpc, t.address, account))]);
  return [{ value: "native", label: `tROME (${formatAmount(bal, 18)})` }, ...TOKENS.map((t, i) => ({ value: t.address, label: `${t.symbol} (${formatAmount(held[i]!, t.decimals)})` }))];
}
export const sendOptions = async (d: { rpc: Rpc; chain: SendChain }, account: Address): Promise<SendOption[]> => [...(await holdings(d, account)), { value: "other", label: "Other ERC-20 token" }];

/** What the form asks for, checked: the call to make and its words, or what is wrong in each field. */
export async function sendRequest(d: { rpc: Rpc; chain: SendChain }, account: Address, v: Record<string, unknown>): Promise<{ form: SendForm; call: Request; summary: string } | { form: SendForm; errors: Errors }> {
  const form: SendForm = { asset: str(v.asset) || "native", custom: str(v.custom).trim(), to: str(v.to).trim(), amount: str(v.amount).trim() };
  const errors: Errors = {};
  let coin: Token | null = null;
  if (form.asset === "other") {
    if (!isAddress(form.custom)) errors.custom = "Paste the token's address (0x and 40 characters).";
    else { coin = await readToken(d.rpc, getAddress(form.custom)); if (!coin) errors.custom = "That address is not an ERC-20 token on Ostia."; }
  } else if (form.asset !== "native") {
    coin = TOKENS.find((t) => t.address.toLowerCase() === form.asset.toLowerCase()) ?? null;
    if (!coin) errors.asset = "Choose what to send.";
  }
  if (!isAddress(form.to)) errors.to = "Paste the address to send to (0x and 40 characters).";
  else if (/^0x0{40}$/i.test(form.to)) errors.to = "That is the zero address: anything sent there is lost.";
  const decimals = coin ? coin.decimals : 18;
  const amount = parseAmount(form.amount, decimals);
  if (!amount.ok) errors.amount = amount.error;
  if (Object.keys(errors).length > 0 || !amount.ok) return { form, errors };
  const held = coin ? await tokenBalance(d.rpc, coin.address, account) : await d.chain.balance(account);
  if (held < amount.value) return { form, errors: { amount: `The account holds ${formatAmount(held, decimals)} ${coin ? coin.symbol : "tROME"}. Send less, or add more to the account first.` } };
  const to = getAddress(form.to), shown = `${formatAmount(amount.value, decimals)} ${coin ? coin.symbol : "tROME"}`;
  return { form, call: coin ? { to: coin.address, value: 0n, data: encodeTransfer(to, amount.value) } : { to, value: amount.value, data: "0x" }, summary: `${shown} to ${short(to)}` };
}
