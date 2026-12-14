// The Snap's screens fit the popup of MetaMask (360 px wide): no label runs into a value, no address is wider than the line, no button name is too long for a footer.
import { describe, expect, it } from "vitest";
import { Address, Box, Button, Container, Footer, Row, Text } from "@metamask/snaps-sdk/jsx";
import { directAddress, directKey, unsignedSend } from "../../shared/pq/frame.ts";
import { getAddress, type Address as Addr, type Hex } from "viem";
import { ROUTER, TOKENS, txUrl } from "../src/config.ts";
import { MoveCard, MoveConfirm, type Plan } from "../src/move.tsx";
import { review } from "../src/review.tsx";
import { makeRpc } from "../src/rpc.ts";
import { SendScreen } from "../src/send.tsx";
import { SWAP_DEFAULTS, SwapScreen } from "../src/swap.tsx";
import { encodeApprove, encodeTransfer } from "../src/tokens.ts";
import { AccountHome, CheckWords, ImportWords, KeyChoice, RemoveKey, ShowWords, Words, type AccountView } from "../src/ui.tsx";
import { createFakeChain } from "./fake-chain.ts";
import { vectorSeed } from "./harness.ts";
import { find, layoutProblems } from "./helpers.ts";

const A: Addr = "0x2282c7ea40dEafEF0F30F19A87e843a1F8e0FdB8";
const B: Addr = "0x0000000000000000000000000000000000dEaD00";
const TX = `0x${"68fdcbd6".repeat(8)}` as Hex;
const LONG = "123456789.123456789012345678 WtROME";
const words = Array.from({ length: 24 }, (_, i) => ["abandon", "mushroom", "wrestle", "zoo"][i % 4]!);

describe("the layout check itself", () => {
  it("finds what runs over the width", () => {
    expect(layoutProblems(<Row label="Amount"><Text>{LONG}</Text></Row>)).toHaveLength(1);
    expect(layoutProblems(<Row label="From"><Address address={A} truncate={false} /></Row>)).toHaveLength(1);
    expect(layoutProblems(<Box><Address address={A} truncate={false} /></Box>)).toHaveLength(1);
    expect(layoutProblems(<Text>{A}</Text>)).toHaveLength(1);
    expect(layoutProblems(<Row label="A label that is far too long to fit"><Text>1</Text></Row>)).toHaveLength(1);
    expect(layoutProblems(<Container><Box><Text>x</Text></Box><Footer><Button name="a">Approve and send</Button></Footer></Container>)).toHaveLength(1);
  });
  it("accepts a short value in a Row, a shortened address, and a long text that wraps", () => {
    expect(layoutProblems(<Row label="Network"><Text>Ostia TestNet</Text></Row>)).toEqual([]);
    expect(layoutProblems(<Row label="From"><Address address={A} /></Row>)).toEqual([]);
    expect(layoutProblems(<Text>This is a long sentence that wraps at the edge of the popup as every sentence does, and it is fine.</Text>)).toEqual([]);
  });
});

const home = (over: Partial<AccountView> = {}): AccountView => ({
  network: "ok", level: "mldsa65", account: A, deployed: true, funded: true,
  balances: [{ symbol: "tROME", text: "123456789.123456789012345678" }, { symbol: "WtROME", text: LONG }, { symbol: "CC", text: "5" }],
  last: { status: "ok", summary: "Sent 0.000001 tROME to 0x000000...00dEaD.", txHash: TX }, ...over,
});
const plan = (over: Partial<Plan> = {}): Plan => ({ kind: "move", dest: A, gasAddress: B, account: B, op: {} as never, topUp: 0n, gasMissing: 0n, moves: [LONG, "123456789.123456789012345678 tROME"], stays: ["The part of the 0.286 tROME held for the fee that is not used returns to the old account's fee deposit.", "Any token the Snap does not list."], ...over } as Plan);

describe("every screen fits 360 px, with the longest values", () => {
  const screens: Record<string, unknown> = {
    "key choice": <KeyChoice notice={{ severity: "danger", title: "Something went wrong", text: "MetaMask did not answer. Check your connection and try again in a moment." }} />,
    "words shown": <ShowWords words={words} />,
    "words again": <Words words={words} />,
    "check words": <CheckWords positions={[3, 12, 24]} errors={{ "word-3": "That is not the third word." }} />,
    "import": <ImportWords error="These are not 24 words of the list." />,
    "home": <AccountHome v={home()} />,
    "home, level 87, not funded": <AccountHome v={home({ level: "mldsa87", funded: false, last: { status: "failed", summary: "A send failed.", reason: "The network refused it for a reason that is long enough to wrap onto several lines of the screen." } })} />,
    "home, wrong network": <AccountHome v={home({ network: "wrong", chainText: "chain 56" })} />,
    "home, unreadable": <AccountHome v={home({ network: "unreadable" })} />,
    "home, no tokens": <AccountHome v={home({ balances: undefined, funded: undefined, last: undefined, deployed: false })} />,
    "home, move card": <AccountHome v={home({ cards: <MoveCard p={plan()} /> })} />,
    "home, move card, gas address short": <AccountHome v={home({ cards: <MoveCard p={plan({ gasMissing: 123456789123456789n })} /> })} />,
    "home, sweep card": <AccountHome v={home({ cards: <MoveCard p={plan({ kind: "sweep", amount: 1n, gas: 1n, moves: ["123456789.123456789012345678 tROME from the gas address"], stays: [] })} /> })} />,
    "move confirm": <MoveConfirm p={plan()} />,
    "sweep confirm": <MoveConfirm p={plan({ kind: "sweep", amount: 1n, gas: 1n, stays: [] })} />,
    "send": <SendScreen options={[{ value: "native", label: `tROME (${LONG})` }]} form={{ asset: "native", custom: "", to: A, amount: LONG }} errors={{ to: "Not an address.", amount: "More than the account holds." }} />,
    "swap": <SwapScreen options={[{ value: "native", label: `tROME (${LONG})` }, { value: TOKENS[1]!.address, label: `CC (${LONG})` }]} form={{ ...SWAP_DEFAULTS, amount: LONG }} errors={{ to: "No pool for this pair." }} notice={{ severity: "danger", title: "Not sent", text: "The account does not hold enough tROME for this send. Add tROME and send again." }} />,
    "remove key": <RemoveKey account={A} gas />,
  };
  for (const [name, ui] of Object.entries(screens)) {
    it(name, () => { expect(layoutProblems(ui)).toEqual([]); });
  }

  it("the review of every row kind fits, with the longest values, at both levels", async () => {
    const other = "0x5555555555555555555555555555555555555555", b = getAddress(B.toLowerCase());
    for (const level of ["mldsa65", "mldsa87"] as const) {
      const key = directKey(vectorSeed(level), level), account = directAddress(level, key.publicKey);
      const calls = [
        { to: b, value: 123456789n * 10n ** 18n, data: "0x" as Hex },
        { to: TOKENS[0]!.address, value: 0n, data: encodeTransfer(b, 123456789n * 10n ** 18n + 1n) },
        { to: other as Addr, value: 0n, data: encodeApprove(b, 2n ** 255n) },
        { to: ROUTER, value: 0n, data: encodeApprove(ROUTER, 1n) },
        { to: b, value: 5n, data: "0xdeadbeef" as Hex },
        { to: ROUTER, value: 1n, data: "0xdeadbeef" as Hex },
      ].map((c) => ({ ...c, gas: 100_000n }));
      const tx = unsignedSend({ level, publicKey: key.publicKey, nonce: 0n, baseFee: 7n, tip: 100n * 10n ** 9n, calls });
      const fake = createFakeChain();
      expect(layoutProblems(await review(makeRpc({ request: ({ method, params }) => fake.request(method, params) }), { account, level, tx }))).toEqual([]);
    }
  });

  it("shows each full address in a wrapping, copyable component, and the others shortened", () => {
    const card = <MoveCard p={plan()} />;
    expect(find(card as never, (e) => e.type === "Copyable").map((e) => e.props.value)).toEqual([A]);
    expect(find(<AccountHome v={home()} /> as never, (e) => e.type === "Address").every((e) => e.props.truncate !== false)).toBe(true);
  });
});

describe("the home page", () => {
  it("links to the last send on the explorer with a full web address", () => {
    const links = find(<AccountHome v={home()} /> as never, (e) => e.type === "Link").map((e) => String(e.props.href));
    expect(links).toContain(txUrl(TX));
    for (const l of links) expect(l).toMatch(/^https:\/\//);
  });
  it("offers one button for each level the Snap lists, the chosen one disabled", () => {
    const levels = find(<AccountHome v={home({ level: "mldsa87" })} /> as never, (e) => e.type === "Button" && String(e.props.name).startsWith("level-"));
    expect(levels.map((b) => [b.props.name, b.props.disabled])).toEqual([["level-mldsa65", false], ["level-mldsa87", true]]);
  });
});
