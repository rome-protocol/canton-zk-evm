// What the person sees on the Snap's home page in MetaMask. Plain data in, interface out; nothing here reads the network or touches a key.
import { Banner, Box, Button, CollapsibleSection, Copyable, Divider, Field, Form, Heading, Input, Link, Row, Text, Bold } from "@metamask/snaps-sdk/jsx";
import type { JSXElement } from "@metamask/snaps-sdk/jsx";
import type { Address as Addr, Hex } from "viem";
import type { Level } from "../../shared/pq/frame.ts";
import { CHAIN_ID, EXPLORER, FAUCET_URL, LEVEL_NAME, LEVELS_OFFERED, NETWORK, RPC_URL, addressUrl, txUrl } from "./config.ts";

export const STEP_NAMES = ["Your key", "Your account", "Send"] as const;
export const Step = ({ n }: { n: 1 | 2 | 3 }) => <Text color="muted" size="sm">{`Step ${n} of 3 · ${STEP_NAMES[n - 1]}`}</Text>;

/** `copy` is a long value the text speaks of (an address): it is shown in full under the notice, where it wraps and can be copied. */
export interface Notice { severity: "info" | "success" | "warning" | "danger"; title: string; text: string; copy?: string }
export const noticeEl = (n?: Notice): JSXElement | null => (n ? (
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
/** The longest run of characters with no space a Text may hold: about 28 characters is 250 px of the 328 px a line has. A longer one (a huge amount) goes in a Copyable, which wraps. */
export const WORD_MAX = 28;
export const Line = ({ label, value, tooltip }: { label: string; value: string; tooltip?: string }): JSXElement => (
  value.length <= ROW_VALUE_MAX
    ? <Row label={label} tooltip={tooltip}><Text>{value}</Text></Row>
    : <Box><Text color="muted" size="sm">{label}</Text>{value.split(" ").some((w) => w.length > WORD_MAX) ? <Copyable value={value} /> : <Text>{value}</Text>}</Box>
);
export const short = (a: string): string => `${a.slice(0, 8)}...${a.slice(-6)}`;
/** A full address under its label: it wraps within the width and can be copied. */
export const FullAddress = ({ label, address }: { label: string; address: Addr }): JSXElement => (
  <Box><Text color="muted" size="sm">{label}</Text><Copyable value={address} /></Box>
);

// ---- Step 1: the key

export const KeyChoice = ({ notice }: { notice?: Notice }): JSXElement => (
  <Box>
    <Heading>Ostia quantum account</Heading>
    <Step n={1} />
    <Text>A quantum account on Ostia TestNet. Its key is an ML-DSA key (ML-DSA-65, or ML-DSA-87 if you choose it) that stays inside this Snap, in storage MetaMask encrypts. Choose how to get your key.</Text>
    {noticeEl(notice)}
    <Button name="new-key" variant="primary">Create a new quantum key</Button>
    <Text color="muted" size="sm">You get 24 words. They are the only way back to the account. You write them down, then prove it with a 3-word check.</Text>
    <Divider />
    <Button name="have-words">I already have my 24 words</Button>
    <Text color="muted" size="sm">The same 24 words as on the Swap's Quantum accounts page give the same account here.</Text>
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
    <Text>Type your 24 words in order, with a space between them. They stay inside this Snap. They give the same account as the Swap's Quantum accounts page.</Text>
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
  level: Level;
  /** The account of the key at that level: worked out from the key, with no read of the chain. */
  account?: Addr;
  deployed?: boolean;
  balances?: readonly TokenLine[];
  /** The account holds tROME: it pays its own network fee, so it must before it can send. */
  funded?: boolean;
  last?: { status: "pending" | "ok" | "failed"; summary: string; txHash?: Hex; reason?: string };
  /** What a 0.2.x key may still do: the move and the sweep (move.tsx). */
  cards?: JSXElement;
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
    <Text><Bold>Level</Bold></Text>
    <Text color="muted" size="sm">Your 24 words give a key and an account at each level. Pick the one you use.</Text>
    <Box>{LEVELS_OFFERED.map((l) => <Button name={`level-${l}`} disabled={l === v.level}>{l === v.level ? `${LEVEL_NAME[l]} (chosen)` : LEVEL_NAME[l]}</Button>)}</Box>
    {v.account ? (
      <Box>
        <Text><Bold>Your quantum account</Bold></Text>
        <Copyable value={v.account} />
        <Text color="muted" size="sm">Your tokens live here. Only your {LEVEL_NAME[v.level]} key can move them, and the account pays its own network fee. {v.deployed === false ? "It is created on the chain by its first send." : null}</Text>
        {v.balances ? <Box>{v.balances.map((b) => <Line label={b.symbol} value={b.text} />)}</Box> : null}
        <Link href={addressUrl(v.account)}>Open the account on the explorer</Link>
        {v.funded === undefined ? null : v.funded
          ? <Banner title="Ready to send" severity="success"><Text>The account holds tROME for the network fee.</Text></Banner>
          : <Banner title="Fund the account first" severity="warning"><Text>{v.deployed === true ? "Once the account exists, only a sender that estimates gas can fund it: a transfer fixed at 21,000 gas fails. Send tROME to the address above from a wallet or the faucet." : "Send tROME to the address above, from the faucet or any wallet."} A send needs tROME in the account for its network fee, and cannot start without it.</Text></Banner>}
        <Link href={FAUCET_URL}>Open the faucet</Link>
      </Box>
    ) : null}
    {v.cards ?? null}
    <Divider />
    <Step n={3} />
    <Button name="open-send" variant="primary" disabled={v.network !== "ok"}>Send</Button>
    <Button name="open-swap" disabled={v.network !== "ok"}>Swap</Button>
    <Button name="refresh">Refresh</Button>
    <CollapsibleSection label="More">
      <Button name="reveal-words">Show my 24 words</Button>
      <Button name="remove-key" variant="destructive">Remove my key from this Snap</Button>
    </CollapsibleSection>
  </Box>
);

export const Words = ({ words }: { words: readonly string[] }): JSXElement => (
  <Box>
    <Heading>Your 24 words</Heading>
    <Banner title="Anyone with these words can use your account" severity="warning"><Text>Keep them offline. Close this when you have them.</Text></Banner>
    <Box>{rows(words).map((r) => <Text>{r}</Text>)}</Box>
  </Box>
);

export const RemoveKey = ({ account, gas }: { account?: Addr; gas?: boolean }): JSXElement => (
  <Box>
    <Heading>Remove your key from this Snap?</Heading>
    {account ? <Copyable value={account} /> : null}
    <Text>The Snap forgets the key. The account stays on the chain, and your 24 words bring it back. Without the words it cannot be used again.</Text>
    {gas ? <Text>The gas address this Snap made before, and anything it holds, stays in this Snap.</Text> : null}
  </Box>
);
