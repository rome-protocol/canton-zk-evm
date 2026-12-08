// The Snap's screens fit the popup of MetaMask (360 px wide): no label runs into a value, no address is wider than the line, no button name is too long for a footer. And a finished send has one button.
import { describe, expect, it } from "vitest";
import { Address, Box, Button, Container, Footer, Row, Text } from "@metamask/snaps-sdk/jsx";
import type { Address as Addr, Hex } from "viem";
import { txUrl } from "../src/config.ts";
import { AccountHome, Busy, CheckWords, ConfirmSend, Done, ImportWords, KeyChoice, RemoveKey, SendScreen, ShowWords, Words, type AccountView, type ConfirmView, type DoneView } from "../src/ui.tsx";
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

const confirm = (over: Partial<ConfirmView> = {}): ConfirmView => ({ from: A, to: B, amount: "123456789.123456789012345678", symbol: "WtROME", contract: A, feeText: "0.123456789012345678 tROME", paidByText: "Gas address", topUpText: "The Snap first moves 0.2 tROME from the gas address into the account's fee deposit, a second small transaction.", ...over });
const home = (over: Partial<AccountView> = {}): AccountView => ({
  network: "ok", account: A, gasAddress: B, deployed: true,
  balances: [{ symbol: "tROME", text: "123456789.123456789012345678" }, { symbol: "WtROME", text: LONG }, { symbol: "CC", text: "5" }],
  feeDepositText: "123456789.123456789012345678 tROME", gasBalanceText: "123456789.123456789012345678 tROME",
  gasLine: { enough: false, text: "Your next send needs about 0.2 tROME on the gas address, and it holds 0. Send it at least 0.2 tROME more." },
  last: { status: "ok", summary: "Sent 0.000001 tROME to 0x000000...00dEaD.", txHash: TX }, ...over,
});
const done = (over: Partial<DoneView> = {}): DoneView => ({ ok: true, title: "Sent", text: "0.000001 tROME is on its way to 0x000000...00dEaD and in a block.", txHash: TX, amount: LONG, to: A, feeUsed: "0.092833123456789 tROME", ...over });

describe("every screen fits 360 px, with the longest values", () => {
  const screens: Record<string, unknown> = {
    "key choice": <KeyChoice notice={{ severity: "danger", title: "Something went wrong", text: "MetaMask did not answer. Check your connection and try again in a moment." }} />,
    "words shown": <ShowWords words={words} />,
    "words again": <Words words={words} />,
    "check words": <CheckWords positions={[3, 12, 24]} errors={{ "word-3": "That is not the third word." }} />,
    "import": <ImportWords error="These are not 24 words of the list." />,
    "home": <AccountHome v={home()} />,
    "home, ready": <AccountHome v={home({ gasLine: { enough: true, text: "The gas address holds enough." }, last: { status: "failed", summary: "A send failed.", reason: "The network refused it for a reason that is long enough to wrap onto several lines of the screen." } })} />,
    "home, wrong network": <AccountHome v={home({ network: "wrong", chainText: "chain 56" })} />,
    "home, unreadable": <AccountHome v={home({ network: "unreadable" })} />,
    "home, no tokens": <AccountHome v={home({ balances: undefined, feeDepositText: undefined, last: undefined, deployed: false })} />,
    "send": <SendScreen options={[{ value: "native", label: `tROME (${LONG})` }]} form={{ asset: "native", custom: "", to: A, amount: LONG }} errors={{ to: "Not an address.", amount: "More than the account holds." }} />,
    "confirm, dialog": <ConfirmSend c={confirm()} interactive />,
    "confirm, plain": <ConfirmSend c={confirm()} />,
    "confirm, short": <ConfirmSend c={confirm({ amount: "0.25", symbol: "tROME", contract: undefined, topUpText: undefined, paidByText: "Fee deposit" })} interactive />,
    "busy": <Busy steps={["Moving the fee into the account", "Signing with ML-DSA-65", "Sending and waiting for the block"]} current={1} />,
    "done": <Done d={done()} />,
    "done, pending": <Done d={done({ ok: false, pending: true, title: "Sent, waiting for the network" })} />,
    "not sent": <Done d={{ ok: false, title: "Not sent", text: "The network refused the send: the gas address holds too little tROME." }} />,
    "remove key": <RemoveKey account={A} />,
  };
  for (const [name, ui] of Object.entries(screens)) {
    it(name, () => { expect(layoutProblems(ui)).toEqual([]); });
  }
  it("shows each full address in a wrapping, copyable component, and the others shortened", () => {
    const c = <ConfirmSend c={confirm()} interactive />;
    const copyable = find(c as never, (e) => e.type === "Copyable").map((e) => e.props.value);
    expect(copyable).toEqual([B, A]); // the receiver and the token contract: what a person must read in full
    expect(find(c as never, (e) => e.type === "Address").every((e) => e.props.truncate !== false)).toBe(true);
  });
});

describe("the result of a send", () => {
  const variants: [string, DoneView][] = [["sent", done()], ["pending", done({ ok: false, pending: true })], ["not sent", { ok: false, title: "Not sent", text: "Nothing was sent." }]];
  for (const [name, d] of variants) {
    it(`has one button and no footer: ${name}`, () => {
      const ui = <Done d={d} />;
      expect(find(ui as never, (e) => e.type === "Button")).toHaveLength(1);
      expect(find(ui as never, (e) => e.type === "Footer")).toHaveLength(0); // a Footer with a single button makes MetaMask add a Cancel
      expect(find(ui as never, (e) => e.type === "Button")[0]!.props.name).toBe("close-dialog");
    });
  }
  it("the confirmation keeps its two buttons, Reject and Approve", () => {
    const ui = <ConfirmSend c={confirm()} interactive />;
    expect(find(ui as never, (e) => e.type === "Button").map((e) => e.props.name)).toEqual(["reject-send", "approve-send"]);
  });
  it("links to the transaction on the explorer with a full web address, and shows that address to copy", () => {
    const ui = <Done d={done()} />;
    const links = find(ui as never, (e) => e.type === "Link");
    expect(links).toHaveLength(1);
    expect(String(links[0]!.props.href)).toMatch(/^https:\/\/[a-z0-9.-]+\/tx\/0x[0-9a-f]{64}$/);
    expect(links[0]!.props.href).toBe(txUrl(TX));
    expect(find(ui as never, (e) => e.type === "Copyable").map((e) => e.props.value)).toContain(txUrl(TX));
  });
  it("the last send of the home page links the same way", () => {
    const links = find(<AccountHome v={home()} /> as never, (e) => e.type === "Link").map((e) => String(e.props.href));
    expect(links).toContain(txUrl(TX));
    for (const l of links) expect(l).toMatch(/^https:\/\//);
  });
});
