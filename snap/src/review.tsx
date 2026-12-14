// What the person reads before a send is signed. Every row is decoded from the frames of the unsigned transaction itself, never from what a caller says it is.
import { Banner, Bold, Box, Heading, Text } from "@metamask/snaps-sdk/jsx";
import type { JSXElement } from "@metamask/snaps-sdk/jsx";
import { decodeFunctionData, encodeFunctionData, formatUnits, maxUint256, type Address, type Hex } from "viem";
import type { FrameTx, Level } from "../../shared/pq/frame.ts";
import { LEVEL_NAME, NETWORK, ROUTER, TOKENS, type Token } from "./config.ts";
import { ROUTER_ABI } from "./router.ts";
import type { Rpc } from "./rpc.ts";
import { ERC20_ABI, readToken } from "./tokens.ts";
import { FullAddress, Line, short } from "./ui.tsx";

const SENDER = 2;
const same = (a: string | null, b: string): boolean => a !== null && a.toLowerCase() === b.toLowerCase();

/** One call of the transaction as the person reads it. A null token is tROME. */
export type Item =
  | { kind: "send"; to: Address; asset: Address | null; amount: bigint }
  | { kind: "approval"; asset: Address; spender: Address; amount: bigint }
  | { kind: "swap"; pay: { asset: Address | null; amount: bigint }; get: { asset: Address | null; min: bigint }; path: readonly Address[]; to: Address }
  | { kind: "unknown"; target: Address | null; value: bigint; selector: string };

const abi = [...ERC20_ABI, ...ROUTER_ABI];

/** A call's data read by the ABI; data the ABI would not write back byte for byte (extra bytes, padding) is not read at all. */
function read(data: Hex): { name: string; args: readonly unknown[] } | undefined {
  try {
    const { functionName, args } = decodeFunctionData({ abi, data });
    return encodeFunctionData({ abi, functionName, args } as never) === data.toLowerCase() ? { name: functionName, args: args ?? [] } : undefined;
  } catch { return undefined; }
}

/** The rows of a transaction: one per SENDER frame (the proof, the deploy and the verify frames are the account's own, and a caller cannot add them). */
export function items(tx: FrameTx): Item[] {
  return tx.frames.filter((f) => f.mode === SENDER).map((f): Item => {
    const unknown: Item = { kind: "unknown", target: f.target, value: f.value, selector: f.data.length >= 10 ? f.data.slice(0, 10) : "none" };
    const to = f.target, c = f.data === "0x" ? undefined : read(f.data), a = (c?.args ?? []) as any[];
    if (to === null) return unknown;
    if (f.data === "0x") return { kind: "send", to, asset: null, amount: f.value };
    if (!c) return unknown;
    const path = (c.name === "swapExactETHForTokens" ? a[1] : a[2]) as Address[] | undefined;
    if (c.name.startsWith("swapExact") && (path?.length ?? 0) < 2) return unknown; // the router needs a pair at least
    if (same(to, ROUTER) && c.name === "swapExactETHForTokens") return { kind: "swap", pay: { asset: null, amount: f.value }, get: { asset: a[1].at(-1), min: a[0] }, path: a[1], to: a[2] };
    if (f.value !== 0n) return unknown;
    if (c.name === "transfer") return { kind: "send", to: a[0], asset: to, amount: a[1] };
    if (c.name === "approve") return { kind: "approval", asset: to, spender: a[0], amount: a[1] };
    if (!same(to, ROUTER) || (c.name !== "swapExactTokensForETH" && c.name !== "swapExactTokensForTokens")) return unknown;
    return { kind: "swap", pay: { asset: a[2][0], amount: a[0] }, get: { asset: c.name === "swapExactTokensForETH" ? null : a[2].at(-1), min: a[1] }, path: a[2], to: a[3] };
  });
}

const addressesOf = (i: Item): (Address | null)[] =>
  i.kind === "send" ? [i.asset] : i.kind === "approval" ? [i.asset] : i.kind === "swap" ? [i.pay.asset, i.get.asset, ...i.path] : [];

/** The review dialog's content: a plain confirmation, so MetaMask adds Approve and Reject. */
export async function review(rpc: Rpc, a: { account: Address; level: Level; tx: FrameTx }): Promise<JSXElement> {
  const list = items(a.tx);
  const known = new Map<string, Token | null>(TOKENS.map((t) => [t.address.toLowerCase(), t]));
  for (const t of new Set(list.flatMap(addressesOf))) if (t && !known.has(t.toLowerCase())) known.set(t.toLowerCase(), await readToken(rpc, t));
  const listed = (t: Address): boolean => TOKENS.some((x) => same(t, x.address));
  /** A token by its symbol; one the Snap does not list also by its address, since any contract can claim any symbol. */
  const name = (t: Address | null): string => t === null ? "tROME" : listed(t) ? known.get(t.toLowerCase())!.symbol : `${known.get(t.toLowerCase())?.symbol ?? "token"} ${short(t)}`;
  const amount = (t: Address | null, v: bigint): string => {
    const info = t === null ? { decimals: 18 } : known.get(t.toLowerCase());
    return `${info ? formatUnits(v, info.decimals) : `${v} base units of`} ${name(t)}`;
  };
  const contract = (t: Address | null) => (t !== null && !listed(t) ? <FullAddress label="Token contract" address={t} /> : null);
  const warn = (title: string, text: string) => <Banner title={title} severity="warning"><Text>{text}</Text></Banner>;
  const rows = list.map((i) => {
    if (i.kind === "send") return <Box><Text><Bold>Send</Bold></Text><Line label="Amount" value={amount(i.asset, i.amount)} /><FullAddress label="To" address={i.to} />{contract(i.asset)}</Box>;
    if (i.kind === "approval") {
      return (
        <Box>
          <Text><Bold>Approval</Bold></Text><Line label="Token" value={name(i.asset)} />{contract(i.asset)}
          <Line label="Amount" value={i.amount === maxUint256 ? "unlimited" : amount(i.asset, i.amount)} /><FullAddress label="Spender" address={i.spender} />
          {same(i.spender, ROUTER) ? null : warn("Not the Swap's router", "This lets another address spend your token.")}
        </Box>
      );
    }
    if (i.kind === "swap") {
      return (
        <Box>
          <Text><Bold>Swap</Bold></Text><Line label="You pay" value={amount(i.pay.asset, i.pay.amount)} /><Line label="You get at least" value={amount(i.get.asset, i.get.min)} />
          <Line label="Path" value={i.path.map(name).join(" > ")} />
          {same(i.to, a.account) ? null : <Box>{warn("Not paid to your account", "The tokens of this swap go to another address.")}<FullAddress label="Recipient" address={i.to} /></Box>}
        </Box>
      );
    }
    return (
      <Box>
        {warn("Unknown call", "This is not a send, an approval or a swap through the Swap's router. Approve it only if you know what it does.")}
        {i.target ? <FullAddress label="Target" address={i.target} /> : null}<Line label="Value" value={amount(null, i.value)} /><Line label="Call data starts with" value={i.selector} />
      </Box>
    );
  });
  return (
    <Box>
      <Heading>Confirm send</Heading>
      <FullAddress label={`From, ${LEVEL_NAME[a.level]} account`} address={a.account} />
      {rows}
      <Line label="Network fee up to" value={`${formatUnits(a.tx.maxFee, 18)} tROME`} />
      <Line label="Network" value={NETWORK.name} />
      <Line label="Signature" value={`${LEVEL_NAME[a.level]} (post-quantum)`} />
      <Text color="muted" size="sm">Approve signs these calls with your quantum key and sends them as one transaction. Reject sends nothing.</Text>
    </Box>
  );
}
