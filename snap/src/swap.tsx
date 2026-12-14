// The home page's Swap screen: the form, the router's quote, and the calls a swap makes (the approve first for a token, then the swap). frame-send.ts shows and signs them as one transaction.
import { Box, Button, Dropdown, Field, Form, Heading, Input, Option, Text } from "@metamask/snaps-sdk/jsx";
import type { JSXElement } from "@metamask/snaps-sdk/jsx";
import { decodeFunctionResult, encodeFunctionData, type Address } from "viem";
import type { SendChain } from "../../shared/pq/chain.ts";
import { formatAmount, parseAmount } from "./amount.ts";
import { ROUTER, TOKENS, WTROME, READ_TAG } from "./config.ts";
import type { Request } from "./frame-send.ts";
import { ROUTER_ABI } from "./router.ts";
import type { Rpc } from "./rpc.ts";
import { str, holdings, type SendOption } from "./send.tsx";
import { encodeApprove, tokenBalance } from "./tokens.ts";
import { noticeEl, Step, type Notice } from "./ui.tsx";

export interface SwapForm { from: string; to: string; amount: string; slippage: string }
type Errors = Partial<Record<keyof SwapForm, string>>;
export const SWAP_DEFAULTS: SwapForm = { from: "native", to: TOKENS[1]!.address, amount: "", slippage: "0.5" };
/** The deadline of a swap: this long after the latest block. */
const DEADLINE_S = 20 * 60;

export const SwapScreen = ({ options, form, errors, notice }: { options: readonly SendOption[]; form: SwapForm; errors?: Errors; notice?: Notice }): JSXElement => (
  <Box>
    <Heading>Swap from your quantum account</Heading>
    <Step n={3} />
    {noticeEl(notice)}
    <Form name="swap-form">
      <Field label="You pay" error={errors?.from}>
        <Dropdown name="from" value={form.from}>{options.map((o) => <Option value={o.value}>{o.label}</Option>)}</Dropdown>
      </Field>
      <Field label="You get" error={errors?.to}>
        <Dropdown name="to" value={form.to}>{options.map((o) => <Option value={o.value}>{o.label}</Option>)}</Dropdown>
      </Field>
      <Field label="Amount to pay" error={errors?.amount}>
        <Input name="amount" type="text" placeholder="0.0" value={form.amount} />
      </Field>
      <Field label="Slippage, in percent" error={errors?.slippage}>
        <Input name="slippage" type="text" placeholder="0.5" value={form.slippage} />
      </Field>
      <Button type="submit" name="swap-submit" variant="primary">Review and swap</Button>
    </Form>
    <Text color="muted" size="sm">You review the approval and the swap in MetaMask before anything is signed. Reject there sends nothing.</Text>
    <Button name="send-back">Back</Button>
  </Box>
);

/** The swap the form asks for, quoted by the router: its calls and its words, or what is wrong in each field. */
export async function swapRequest(d: { rpc: Rpc; chain: SendChain }, account: Address, v: Record<string, unknown>): Promise<{ form: SwapForm; calls: Request[]; summary: string } | { form: SwapForm; errors: Errors }> {
  const form: SwapForm = { from: str(v.from) || "native", to: str(v.to) || "native", amount: str(v.amount).trim(), slippage: str(v.slippage).trim() || "0.5" };
  const token = (value: string) => TOKENS.find((t) => t.address.toLowerCase() === value.toLowerCase());
  const [tin, tout] = [token(form.from), token(form.to)];
  const errors: Errors = {};
  if (form.from !== "native" && !tin) errors.from = "Choose what to pay with.";
  if (form.to !== "native" && !tout) errors.to = "Choose what to get.";
  const decimals = tin ? tin.decimals : 18, symbol = tin ? tin.symbol : "tROME";
  const amount = parseAmount(form.amount, decimals), slippage = parseAmount(form.slippage, 2);
  if (!amount.ok) errors.amount = amount.error;
  if (!slippage.ok) errors.slippage = slippage.error;
  else if (slippage.value >= 10_000n) errors.slippage = "Slippage must be less than 100.";
  if (Object.keys(errors).length > 0 || !amount.ok || !slippage.ok) return { form, errors };
  const held = tin ? await tokenBalance(d.rpc, tin.address, account) : await d.chain.balance(account);
  if (held < amount.value) return { form, errors: { amount: `The account holds ${formatAmount(held, decimals)} ${symbol}. Pay less, or add more to the account first.` } };

  const path = [tin?.address ?? WTROME, tout?.address ?? WTROME];
  const quote = await d.rpc.request<`0x${string}`>("eth_call", [{ to: ROUTER, data: encodeFunctionData({ abi: ROUTER_ABI, functionName: "getAmountsOut", args: [amount.value, path] }) }, READ_TAG])
    .then((out) => decodeFunctionResult({ abi: ROUTER_ABI, functionName: "getAmountsOut", data: out }).at(-1)!, () => null);
  if (quote === null || quote === 0n) return { form, errors: { to: "No pool for this pair." } };
  const min = (quote * (10_000n - slippage.value)) / 10_000n;
  const block = await d.rpc.request<{ timestamp: `0x${string}` }>("eth_getBlockByNumber", ["latest", false]);
  const deadline = BigInt(block.timestamp) + BigInt(DEADLINE_S);
  const swap = (functionName: "swapExactTokensForETH" | "swapExactTokensForTokens"): Request => ({ to: ROUTER, value: 0n, data: encodeFunctionData({ abi: ROUTER_ABI, functionName, args: [amount.value, min, path, account, deadline] }) });
  const calls: Request[] = !tin
    ? [{ to: ROUTER, value: amount.value, data: encodeFunctionData({ abi: ROUTER_ABI, functionName: "swapExactETHForTokens", args: [min, path, account, deadline] }) }]
    : [{ to: tin.address, value: 0n, data: encodeApprove(ROUTER, amount.value) }, swap(tout ? "swapExactTokensForTokens" : "swapExactTokensForETH")];
  return { form, calls, summary: `${formatAmount(amount.value, decimals)} ${symbol} for at least ${formatAmount(min, tout?.decimals ?? 18)} ${tout?.symbol ?? "tROME"}` };
}
