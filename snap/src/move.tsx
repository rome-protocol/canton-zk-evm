// The move (design 2C, I4 and I5): what a 0.2.x key's ERC-4337 account holds goes to the same key's ML-DSA-65 quantum account in one last operation, which the old gas key sends; then the tROME the gas address holds follows in one transfer.
// It is the only code that still signs an operation or uses the gas key. A later version deletes this file, funding.ts, submit.ts, userop.ts and the gas key in the state; frame sends never touch any of them.
import { Banner, Bold, Box, Button, Copyable, Divider, Heading, Text } from "@metamask/snaps-sdk/jsx";
import type { JSXElement } from "@metamask/snaps-sdk/jsx";
import { toHex, type Address, type Hex } from "viem";
import { privateKeyToAddress } from "viem/accounts";
import { accountAddress, signHash } from "../../shared/pq/account.ts";
import type { SendChain } from "../../shared/pq/chain.ts";
import { directAddress } from "../../shared/pq/frame.ts";
import { fromBalance, prepareOperation, troMe, type SendCall } from "../../shared/pq/send.ts";
import { keyFromSeed } from "../../shared/pq/signer.ts";
import { formatAmount } from "./amount.ts";
import { CHAIN_ID, ENTRY_POINT, READ_TAG, TOKENS, WAIT } from "./config.ts";
import { planFunding } from "./funding.ts";
import { Plain, receiptOutcome } from "./plain.ts";
import { requireOstia, type Rpc } from "./rpc.ts";
import { seedFromHex } from "./seed.ts";
import type { LastSend, SnapState, Store } from "./state.ts";
import { encodeDepositTo, encodeHandleOps, encodeWithdrawTo, operationResult, plainOpError, signTransaction, type ReceiptLike } from "./submit.ts";
import { encodeTransfer, tokenBalance } from "./tokens.ts";
import { packUserOp, userOpHash, type UserOp } from "./userop.ts";

/** The outcome of a transaction by its receipt: a move's operation by the EntryPoint's own report of it, any other by the receipt's status. */
export const settled = (r: ReceiptLike, opHash?: Hex) => (opHash ? operationResult(r, opHash) : receiptOutcome(r));

interface Base { dest: Address; gasAddress: Address; moves: string[]; stays: string[]; gasMissing: bigint }
export type Plan =
  | (Base & { kind: "move"; account: Address; op: UserOp; topUp: bigint })
  | (Base & { kind: "sweep"; amount: bigint; gas: bigint });
export interface Deps { store: Store; rpc: Rpc; chain: SendChain; now(): number; sleep(ms: number): Promise<void> }

/**
 * What there is to move, or null: only a state that holds a gas key (0.2.x) has anything. While the ERC-4337 account holds tROME, a listed token or an EntryPoint deposit it is the move;
 * when none is left and the gas address holds more than its own fee it is the sweep. Both go to the ML-DSA-65 account of the key.
 */
export async function planMove(d: Deps, s: SnapState): Promise<Plan | null> {
  if (!s.gasKey || !s.seed) return null;
  const c = d.chain, key = keyFromSeed(seedFromHex(s.seed)), dest = directAddress("mldsa65", key.publicKey), gasAddress = privateKeyToAddress(s.gasKey);
  key.signingKey.fill(0); // only the public key is used here
  if (!s.account) { s.account = await accountAddress(c, key); await d.store.save(s); }
  const account = s.account;
  const [balance, deposit, held, gasBalance, gasPrice] = await Promise.all([
    c.balance(account), c.deposit(account), Promise.all(TOKENS.map((t) => tokenBalance(d.rpc, t.address, account))), c.balance(gasAddress), c.gasPrice(),
  ]);
  const maxFee = (gasPrice * 13n) / 10n;
  const calls = (withdraw: bigint, value: bigint): SendCall[] => [
    ...TOKENS.flatMap((t, i) => (held[i]! > 0n ? [{ to: t.address, value: 0n, data: encodeTransfer(dest, held[i]!) }] : [])),
    ...(withdraw > 0n ? [{ to: ENTRY_POINT, value: 0n, data: encodeWithdrawTo(dest, withdraw) }] : []),
    ...(value > 0n ? [{ to: dest, value, data: "0x" as Hex }] : []),
  ];
  const sweep = async (): Promise<Plan | null> => {
    if (gasBalance === 0n) return null;
    const est = await d.rpc.request<Hex>("eth_estimateGas", [{ from: gasAddress, to: dest, value: toHex(gasBalance) }]).catch(() => null);
    const gas = est === null ? 0n : (BigInt(est) * 13n) / 10n, amount = gasBalance - gas * maxFee;
    return gas === 0n || amount <= 0n ? null : { kind: "sweep", dest, gasAddress, gas, amount, moves: [`${formatAmount(amount, 18)} tROME from the gas address`], stays: [], gasMissing: 0n };
  };
  if (balance === 0n && deposit === 0n && held.every((h) => h === 0n)) return sweep();
  const reads = { chain: c, bundler: undefined as never, account, key: () => key };
  // The operation's own fee comes out of the deposit first, then the account's balance: what moves is what is left after it. The upper bounds give the fee, then the real amounts are planned from it.
  const upper = await prepareOperation(reads, calls(deposit, balance));
  const shortfall = fromBalance(upper.prefund, deposit);
  const withdraw = deposit > upper.prefund ? deposit - upper.prefund : 0n, value = balance >= shortfall ? balance - shortfall : balance;
  const list = calls(withdraw, value);
  if (list.length === 0) return sweep();
  const p = await prepareOperation(reads, list);
  if (p.prefund > upper.prefund) throw new Plain("The network fee changed while the move was planned. Press Refresh and try again.");
  const f = planFunding({ prefund: p.prefund, deposit, accountBalance: balance, value, gasBalance, maxFee });
  const moves = [...TOKENS.flatMap((t, i) => (held[i]! > 0n ? [`${formatAmount(held[i]!, t.decimals)} ${t.symbol}`] : [])), ...(withdraw + value > 0n ? [`${formatAmount(withdraw + value, 18)} tROME`] : [])];
  return {
    kind: "move", dest, gasAddress, account, op: p.op, topUp: f.topUp, gasMissing: f.gasMissing, moves,
    stays: [`The part of the ${troMe(p.prefund)} held for the fee that is not used returns to the old account's fee deposit.`, "Any token the Snap does not list."],
  };
}

const Body = ({ p }: { p: Plan }): JSXElement => (
  <Box>
    <Text><Bold>Moves</Bold></Text>
    {p.moves.map((m) => <Text>{m}</Text>)}
    {p.stays.length ? <Text><Bold>Stays</Bold></Text> : null}
    {p.stays.map((m) => <Text>{m}</Text>)}
    <Text color="muted" size="sm">To your ML-DSA-65 quantum account</Text>
    <Copyable value={p.dest} />
  </Box>
);

/** The card on the home page. */
export const MoveCard = ({ p }: { p: Plan }): JSXElement => (
  <Box>
    <Divider />
    <Banner title={p.kind === "move" ? "Move to direct signing" : "Move the gas address's tROME"} severity="info">
      <Text>{p.kind === "move" ? "Your old ERC-4337 account still holds funds. One last operation moves them to your quantum account." : "The gas address of your old setup still holds tROME. One transfer moves it to your quantum account."}</Text>
    </Banner>
    <Body p={p} />
    {p.gasMissing > 0n
      ? <Box><Banner title="Fund the gas address first" severity="warning"><Text>{`The move needs ${troMe(p.gasMissing)} more on the gas address, which sends it. Most of it comes back after the move.`}</Text></Banner><Copyable value={p.gasAddress} /></Box>
      : <Button name="move-start" variant="primary">{p.kind === "move" ? "Move my funds" : "Move the tROME"}</Button>}
  </Box>
);

/** The plain confirmation before anything is signed or sent. */
export const MoveConfirm = ({ p }: { p: Plan }): JSXElement => (
  <Box>
    <Heading>{p.kind === "move" ? "Move to direct signing" : "Move the gas address's tROME"}</Heading>
    <Body p={p} />
    <Text color="muted" size="sm">{p.kind === "move" ? "Approve signs one operation with your ML-DSA-65 key. The old gas key only sends it. Reject sends nothing." : "Approve sends one ordinary transfer from the gas address. Reject sends nothing."}</Text>
  </Box>
);

async function waitFor(d: Deps, hash: Hex): Promise<ReceiptLike | null> {
  const end = d.now() + WAIT.perTxMs;
  for (;;) {
    const r = await d.rpc.request<ReceiptLike | null>("eth_getTransactionReceipt", [hash]).catch(() => null);
    if (r) return r;
    if (d.now() >= end) return null;
    await d.sleep(WAIT.pollMs);
  }
}

/** An ordinary transaction from the gas key: the node's estimate with a margin (never 21,000), refused, not sent blind, when the gas address cannot pay it. */
async function sendFromGasKey(rpc: Rpc, key: Hex, t: { to: Address; data: Hex; value: bigint; gas?: bigint }, maxFee: bigint, gasPrice: bigint): Promise<Hex> {
  const from = privateKeyToAddress(key);
  const gas = t.gas ?? (BigInt(await rpc.request<string>("eth_estimateGas", [{ from, to: t.to, data: t.data, value: toHex(t.value) }])) * 13n) / 10n;
  if (BigInt(await rpc.request<string>("eth_getBalance", [from, READ_TAG])) < gas * maxFee + t.value) throw new Error("insufficient funds for gas * price + value");
  const nonce = Number(BigInt(await rpc.request<string>("eth_getTransactionCount", [from, "pending"])));
  const raw = await signTransaction(key, { nonce, to: t.to, data: t.data, value: t.value, gas, maxFeePerGas: maxFee, maxPriorityFeePerGas: gasPrice });
  try { return await rpc.request<Hex>("eth_sendRawTransaction", [raw]); } catch (e) { throw new Plain(plainOpError(e)); }
}

/** Sends the plan from the gas key and waits for its block. `remember` is told as soon as the transaction is sent; what it gives back is the outcome. Throws plain words when nothing was sent. */
export async function execute(d: Deps, s: SnapState, p: Plan, remember: (last: LastSend) => Promise<void>): Promise<LastSend> {
  const gasKey = s.gasKey!;
  let toppedUp = false;
  try {
    await requireOstia(d.rpc);
    const gasPrice = await d.chain.gasPrice(), maxFee = (gasPrice * 13n) / 10n;
    const send = (to: Address, data: Hex, value: bigint, gas?: bigint) => sendFromGasKey(d.rpc, gasKey, { to, data, value, gas }, maxFee, gasPrice);
    const settle = async (txHash: Hex, summary: string, opHash?: Hex): Promise<LastSend> => {
      const pending: LastSend = { txHash, summary, status: "pending", ...(opHash ? { opHash } : {}) };
      await remember(pending);
      const r = await waitFor(d, txHash);
      if (!r) return pending;
      const res = settled(r, opHash);
      return { ...pending, status: res.ok ? "ok" : "failed", ...(res.ok ? {} : { reason: res.reason }) };
    };
    if (p.kind === "sweep") return await settle(await send(p.dest, "0x", p.amount, p.gas), `Moved ${p.moves[0]} to your quantum account.`);
    if (p.topUp > 0n) {
      const hash = await send(ENTRY_POINT, encodeDepositTo(p.account), p.topUp);
      const r = await waitFor(d, hash);
      if (!r || BigInt(r.status ?? "0x1") === 0n) throw new Plain("The fee deposit is not confirmed. Nothing was signed with your key. Wait a minute, press Refresh and move again.");
      toppedUp = true;
    }
    const hash = userOpHash(packUserOp({ ...p.op, signature: "0x" }), ENTRY_POINT, CHAIN_ID);
    const key = keyFromSeed(seedFromHex(s.seed!));
    let signature: Hex;
    try { signature = signHash(key, hash); } finally { key.signingKey.fill(0); }
    const signed: UserOp = { ...p.op, signature };
    return await settle(await send(ENTRY_POINT, encodeHandleOps(packUserOp(signed), privateKeyToAddress(gasKey)), 0n), `Moved ${p.moves.join(", ")} to your quantum account.`, hash);
  } catch (e) { throw new Plain(`${e instanceof Plain ? e.message : plainOpError(e, false)}${toppedUp ? " The fee already moved into your account's deposit stays yours." : ""}`); }
}
