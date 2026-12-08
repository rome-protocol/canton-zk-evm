// What the person sees: the Snap's home page in MetaMask, and the confirmation of a send. Plain data in, interface out; nothing here reads the network or touches a key.
import { Address, Banner, Box, Button, CollapsibleSection, Container, Copyable, Divider, Dropdown, Field, Footer, Form, Heading, Input, Link, Option, Row, Spinner, Text, Bold } from "@metamask/snaps-sdk/jsx";
import type { JSXElement } from "@metamask/snaps-sdk/jsx";
import type { Address as Addr, Hex } from "viem";
import { CHAIN_ID, EXPLORER, FAUCET_URL, NETWORK, RPC_URL, addressUrl, txUrl } from "./config.ts";

export const STEP_NAMES = ["Your key", "Your account", "Send"] as const;
const Step = ({ n }: { n: 1 | 2 | 3 }) => <Text color="muted" size="sm">{`Step ${n} of 3 · ${STEP_NAMES[n - 1]}`}</Text>;

/** `copy` is a long value the text speaks of (an address): it is shown in full under the notice, where it wraps and can be copied. */
export interface Notice { severity: "info" | "success" | "warning" | "danger"; title: string; text: string; copy?: string }
const noticeEl = (n?: Notice): JSXElement | null => (n ? (
  <Box>
    <Banner title={n.title} severity={n.severity}><Text>{n.text}</Text></Banner>
    {n.copy ? <Copyable value={n.copy} /> : null}
  </Box>
) : null);

/**
 * The width budget of MetaMask's popup, 360 px. A Row puts its label on the left and its value on the right, so a value that is long runs into the label: a value of more than ROW_VALUE_MAX characters goes under its label instead.
 * Long strings with no space (an address) are never put in a Text: they are an Address (shortened) or a Copyable (wraps, and can be copied).
 */
export const ROW_VALUE_MAX = 22;
export const ROW_LABEL_MAX = 22;
const Line = ({ label, value, tooltip }: { label: string; value: string; tooltip?: string }): JSXElement => (
  value.length <= ROW_VALUE_MAX
    ? <Row label={label} tooltip={tooltip}><Text>{value}</Text></Row>
    : <Box><Text color="muted" size="sm">{label}</Text><Text>{value}</Text></Box>
);
/** A full address under its label: it wraps within the width and can be copied. */
const FullAddress = ({ label, address }: { label: string; address: Addr }): JSXElement => (
  <Box><Text color="muted" size="sm">{label}</Text><Copyable value={address} /></Box>
);

// ---- Step 1: the key

export const KeyChoice = ({ notice }: { notice?: Notice }): JSXElement => (
  <Box>
    <Heading>Ostia quantum account</Heading>
    <Step n={1} />
    <Text>A quantum-safe account on Ostia TestNet. Its key is an ML-DSA-65 key that stays inside this Snap, in storage MetaMask encrypts. Choose how to get your key.</Text>
    {noticeEl(notice)}
    <Button name="new-key" variant="primary">Create a new quantum key</Button>
    <Text color="muted" size="sm">You get 24 words. They are the only way back to the account. You write them down, then prove it with a 3-word check.</Text>
    <Divider />
    <Button name="have-words">I already have my 24 words</Button>
    <Text color="muted" size="sm">The same 24 words as on the Swap's Quantum Safe page give the same account here.</Text>
  </Box>
);

const rows = (words: readonly string[]): string[] => {
  const out: string[] = [];
  for (let i = 0; i < words.length; i += 2) out.push(words.slice(i, i + 2).map((w, j) => `${i + j + 1}. ${w}`).join("    "));
  return out;
};

export const ShowWords = ({ words }: { words: readonly string[] }): JSXElement => (
  <Box>
    <Heading>Write down your 24 words</Heading>
    <Step n={1} />
    <Banner title="Anyone with these words can use your account" severity="warning">
      <Text>They are the key itself. Write them on paper, in this order, and keep them offline. Do not screenshot them or save them in a file. They are shown again only if you ask.</Text>
    </Banner>
    <Box>{rows(words).map((r) => <Text>{r}</Text>)}</Box>
    <Button name="words-written" variant="primary">I have written them down</Button>
    <Button name="cancel-create">Cancel</Button>
  </Box>
);

export const CheckWords = ({ positions, errors, values }: { positions: readonly number[]; errors?: Record<string, string>; values?: Record<string, string> }): JSXElement => (
  <Box>
    <Heading>Check your words</Heading>
    <Step n={1} />
    <Text>Type the words you wrote down at these places. This shows that you can restore the account.</Text>
    <Form name="check-form">
      {positions.map((p) => (
        <Field label={`Word ${p}`} error={errors?.[`word-${p}`]}>
          <Input name={`word-${p}`} type="text" placeholder={`Word ${p}`} value={values?.[`word-${p}`] ?? ""} />
        </Field>
      ))}
      <Button type="submit" name="check-submit" variant="primary">Check and keep my key</Button>
    </Form>
    <Button name="show-words-again">Show the words again</Button>
    <Button name="cancel-create">Cancel</Button>
  </Box>
);

export const ImportWords = ({ error }: { error?: string }): JSXElement => (
  <Box>
    <Heading>Use my 24 words</Heading>
    <Step n={1} />
    <Text>Type your 24 words in order, with a space between them. They stay inside this Snap. They give the same account as the Swap's Quantum Safe page.</Text>
    <Form name="import-form">
      <Field label="Your 24 words" error={error}>
        <Input name="phrase" type="password" placeholder="word1 word2 word3 ..." />
      </Field>
      <Button type="submit" name="import-submit" variant="primary">Use these words</Button>
    </Form>
    <Button name="import-back">Back</Button>
  </Box>
);

// ---- Step 2: the account

export interface TokenLine { symbol: string; text: string }
export interface AccountView {
  network: "ok" | "wrong" | "unreadable";
  chainText?: string;
  account?: Addr;
  gasAddress: Addr;
  deployed?: boolean;
  balances?: readonly TokenLine[];
  gasBalanceText?: string;
  /** "needs about X tROME for your next send, holds Y" and whether it is enough. */
  gasLine?: { text: string; enough: boolean };
  feeDepositText?: string;
  last?: { status: "pending" | "ok" | "failed"; summary: string; txHash?: Hex; reason?: string };
  notice?: Notice;
}

const NetworkHelp = ({ wrong, chainText }: { wrong: boolean; chainText?: string }): JSXElement => (
  <Box>
    <Banner title={wrong ? "Switch to Ostia TestNet" : "The network could not be read"} severity="warning">
      <Text>{wrong ? `MetaMask is on another network${chainText ? ` (${chainText})` : ""}. This account lives on Ostia TestNet.` : "MetaMask did not answer. Check your connection and refresh."}</Text>
    </Banner>
    {wrong ? <Button name="switch-network" variant="primary">Switch to Ostia TestNet</Button> : null}
    {wrong ? (
      <CollapsibleSection label="Ostia is not in my MetaMask">
        <Text>A Snap cannot add a network for you. In MetaMask choose Settings, Networks, Add a network manually, and enter these, then come back here and press Refresh.</Text>
        <Text>Network name</Text><Copyable value={NETWORK.name} />
        <Text>RPC URL</Text><Copyable value={RPC_URL} />
        <Text>Chain ID</Text><Copyable value={String(CHAIN_ID)} />
        <Text>Currency symbol</Text><Copyable value={NETWORK.coin.symbol} />
        <Text>Block explorer URL</Text><Copyable value={EXPLORER} />
      </CollapsibleSection>
    ) : null}
  </Box>
);

const LastSend = ({ last }: { last: NonNullable<AccountView["last"]> }): JSXElement => (
  <Banner title={last.status === "pending" ? "Your last send is on its way" : last.status === "ok" ? "Your last send went through" : "Your last send failed"} severity={last.status === "ok" ? "success" : last.status === "pending" ? "info" : "danger"}>
    <Text>{`${last.summary}${last.reason ? ` ${last.reason}` : ""}`}</Text>
    {last.txHash ? <Link href={txUrl(last.txHash)}>See it on the explorer</Link> : null}
  </Banner>
);

export const AccountHome = ({ v }: { v: AccountView }): JSXElement => (
  <Box>
    <Heading>Ostia quantum account</Heading>
    <Step n={2} />
    {noticeEl(v.notice)}
    {v.network !== "ok" ? <NetworkHelp wrong={v.network === "wrong"} chainText={v.chainText} /> : null}
    {v.last ? <LastSend last={v.last} /> : null}
    {v.account ? (
      <Box>
        <Text><Bold>Your quantum account</Bold></Text>
        <Copyable value={v.account} />
        <Text color="muted" size="sm">Your tokens live here. Only your ML-DSA-65 key can move them. {v.deployed === false ? "It is created on the chain by its first send." : null}</Text>
        {v.balances ? <Box>{v.balances.map((b) => <Line label={b.symbol} value={b.text} />)}</Box> : null}
        {v.feeDepositText ? <Line label="Fee deposit" value={v.feeDepositText} tooltip="tROME the account keeps at the EntryPoint to pay network fees. What a send does not use stays there." /> : null}
        <Link href={addressUrl(v.account)}>Open the account on the explorer</Link>
      </Box>
    ) : null}
    <Divider />
    <Text><Bold>Fund the gas address</Bold></Text>
    <Text color="muted" size="sm">The account pays its network fees, and the Snap's gas address sends the transaction: an ordinary address the Snap created, which the account refunds after each send. Put tROME on it from the faucet, and nothing on the account is needed for fees.</Text>
    <Copyable value={v.gasAddress} />
    {v.gasBalanceText ? <Line label="Gas address holds" value={v.gasBalanceText} /> : null}
    {v.gasLine ? <Banner title={v.gasLine.enough ? "Ready to send" : "Fund the gas address first"} severity={v.gasLine.enough ? "success" : "warning"}><Text>{v.gasLine.text}</Text></Banner> : null}
    <Link href={FAUCET_URL}>Open the faucet</Link>
    <Divider />
    <Step n={3} />
    <Button name="open-send" variant="primary" disabled={v.network !== "ok"}>Send</Button>
    <Button name="refresh">Refresh</Button>
    <CollapsibleSection label="More">
      <Button name="reveal-words">Show my 24 words</Button>
      <Button name="remove-key" variant="destructive">Remove my key from this Snap</Button>
    </CollapsibleSection>
  </Box>
);

// ---- Step 3: send

export interface SendOption { value: string; label: string }
export interface SendForm { asset: string; custom: string; to: string; amount: string }
export const SendScreen = ({ options, form, errors, notice }: { options: readonly SendOption[]; form: SendForm; errors?: Partial<Record<keyof SendForm, string>>; notice?: Notice }): JSXElement => (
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

export interface ConfirmView {
  from: Addr; to: Addr; amount: string; symbol: string; contract?: Addr;
  feeText: string; paidByText: string; topUpText?: string;
}

/** What MetaMask shows before anything is signed: Approve signs with ML-DSA-65 and sends; Reject sends nothing. `interactive` adds the two buttons (the dialog's own); otherwise MetaMask's own buttons are used. */
export const ConfirmSend = ({ c, interactive }: { c: ConfirmView; interactive?: boolean }): JSXElement => {
  const body = (
    <Box>
      <Heading>Confirm send</Heading>
      <Row label="From"><Address address={c.from} displayName={false} /></Row>
      <FullAddress label="To" address={c.to} />
      <Line label="Amount" value={`${c.amount} ${c.symbol}`} />
      {c.contract ? <FullAddress label="Token contract" address={c.contract} /> : null}
      <Line label="Network fee up to" value={c.feeText} tooltip="The most the account sets aside. What the send does not use stays in the account's fee deposit." />
      <Line label="Fee paid from" value={c.paidByText} />
      {c.topUpText ? <Box><Text color="muted" size="sm">Before sending</Text><Text>{c.topUpText}</Text></Box> : null}
      <Line label="Network" value="Ostia TestNet" />
      <Line label="Signature" value="ML-DSA-65" />
      <Text color="muted" size="sm">Approve signs this send with your quantum-safe ML-DSA-65 key and sends it. The outer transaction is signed by the Snap's ordinary gas key; the account itself only moves with the ML-DSA-65 signature. Reject sends nothing.</Text>
    </Box>
  );
  // The dialog's own footer with two buttons: MetaMask then leaves the approval to the Snap and adds no buttons of its own.
  return interactive ? (
    <Container>
      {body}
      <Footer>
        <Button name="reject-send">Reject</Button>
        <Button name="approve-send" variant="primary">Approve</Button>
      </Footer>
    </Container>
  ) : body;
};

export const Busy = ({ steps, current }: { steps: readonly string[]; current: number }): JSXElement => (
  <Box>
    <Heading>Sending</Heading>
    <Step n={3} />
    <Spinner />
    {steps.map((s, i) => <Text color={i < current ? "success" : i === current ? "default" : "muted"}>{`${i < current ? "Done" : i === current ? "Now" : "Next"}: ${s}`}</Text>)}
    <Text color="muted" size="sm">This takes about half a minute. If you close this window, the send still finishes: open the Snap's home page afterwards to see the result.</Text>
  </Box>
);

export interface DoneView { ok: boolean; pending?: boolean; title: string; text: string; txHash?: Hex; amount?: string; to?: Addr; feeUsed?: string }
export const Done = ({ d }: { d: DoneView }): JSXElement => (
  // One button only. A Footer with a single button makes MetaMask add a Cancel of its own, and a finished send has nothing to cancel: the button is in the body, with no Footer.
  <Container>
    <Box>
      <Heading>{d.ok ? "Done" : d.pending ? "Sent" : "Not sent"}</Heading>
      <Step n={3} />
      <Banner title={d.title} severity={d.ok ? "success" : d.pending ? "info" : "danger"}><Text>{d.text}</Text></Banner>
      {d.amount ? <Line label="Amount" value={d.amount} /> : null}
      {d.to ? <FullAddress label="To" address={d.to} /> : null}
      {d.feeUsed ? <Line label="Network fee used" value={d.feeUsed} /> : null}
      {d.txHash ? <Link href={txUrl(d.txHash)}>See it on the explorer</Link> : null}
      {d.txHash ? <Text color="muted" size="sm">If the link does not open, copy it into your browser:</Text> : null}
      {d.txHash ? <Copyable value={txUrl(d.txHash)} /> : null}
      <Button name="close-dialog" variant="primary">{d.ok || d.pending ? "Done" : "Close"}</Button>
    </Box>
  </Container>
);

export const Words = ({ words }: { words: readonly string[] }): JSXElement => (
  <Box>
    <Heading>Your 24 words</Heading>
    <Banner title="Anyone with these words can use your account" severity="warning"><Text>Keep them offline. Close this when you have them.</Text></Banner>
    <Box>{rows(words).map((r) => <Text>{r}</Text>)}</Box>
  </Box>
);

export const RemoveKey = ({ account }: { account?: Addr }): JSXElement => (
  <Box>
    <Heading>Remove your key from this Snap?</Heading>
    {account ? <Copyable value={account} /> : null}
    <Text>The Snap forgets the key. The account stays on the chain, and your 24 words bring it back. Without the words it cannot be used again. Anything the gas address holds stays in this Snap.</Text>
  </Box>
);

