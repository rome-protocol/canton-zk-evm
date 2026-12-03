// @vitest-environment jsdom
import { fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it } from "vitest";
import type { Label, TokenMove } from "./api.ts";
import { AddressCell } from "./components/AddressCell.tsx";
import { Amount, TokenChip } from "./components/Amount.tsx";
import { CoinSymbol, TokenMark } from "./components/TokenMark.tsx";
import { Avatar } from "./pages/TokenParts.tsx";
import { addr, addressDetail, fakeApi, holding, labelsOf, page, renderApp, reply, route, status, tokenDetail, tokenItem } from "./test-utils.tsx";

const CC = "/logos/cc.png", OSTIA = "/logos/ostia.png";
const usd: Label = { address: addr(0xcb), name: "Test USD", symbol: "tUSD", kind: "token", standard: "ERC-20", decimals: 6, verified: true, warning: null, logo: CC };
const NFT_ID = "tokenId";
const move = (over: Partial<TokenMove> = {}): TokenMove => { const { address: token } = usd; return { token, [NFT_ID]: null, amount: "100000000", standard: "ERC-20", decimals: 6, ...over } as TokenMove; };
const imgs = (c: ParentNode) => [...c.querySelectorAll("img")];

describe("a token mark", () => {
  it("draws the image at its size, and nothing for a token with no logo", () => {
    const { container, unmount } = render(<TokenMark logo={CC} size={16} />);
    const img = imgs(container)[0]!;
    expect(img).toHaveAttribute("src", CC);
    expect(img).toHaveAttribute("width", "16");
    expect(img).toHaveAttribute("height", "16");
    expect(img).toHaveAttribute("alt", "");
    unmount();
    for (const logo of [null, undefined, ""]) { const r = render(<TokenMark logo={logo} fallback={<b>fallback</b>} />); expect(imgs(r.container)).toHaveLength(0); expect(r.container).toHaveTextContent("fallback"); r.unmount(); }
  });
  it("leaves an empty slot of the same size where asked, so the names of a list line up", () => {
    const { container } = render(<TokenMark logo={null} size={20} reserve />);
    const slot = container.querySelector(".tmark-slot") as HTMLElement;
    expect(slot).not.toBeNull();
    expect(slot.style.width).toBe("20px");
    expect(render(<TokenMark logo={null} size={20} />).container.querySelector(".tmark-slot")).toBeNull();
  });
  it("falls back when the image does not load, and tries the next logo it is given", () => {
    const { container, rerender } = render(<TokenMark logo={CC} fallback={<b>fallback</b>} />);
    fireEvent.error(imgs(container)[0]!);
    expect(imgs(container)).toHaveLength(0);
    expect(container).toHaveTextContent("fallback");
    rerender(<TokenMark logo="/logos/eth.png" fallback={<b>fallback</b>} />);
    expect(imgs(container)[0]).toHaveAttribute("src", "/logos/eth.png");
  });
});

describe("the avatar", () => {
  const t = { address: addr(0xcb), name: "Test USD", symbol: "tUSD" };
  it("shows the logo when the token has one, and its letters when it has none", () => {
    const { container, unmount } = render(<Avatar t={{ ...t, logo: CC }} />);
    expect(imgs(container)[0]).toHaveAttribute("src", CC);
    expect(container).not.toHaveTextContent("TU");
    unmount();
    render(<Avatar t={{ ...t, logo: null }} />);
    expect(screen.getByTestId("avatar")).toHaveTextContent("TU");
  });
  it("shows the letters when the image fails", () => {
    const { container } = render(<Avatar t={{ ...t, logo: CC }} />);
    fireEvent.error(imgs(container)[0]!);
    expect(screen.getByTestId("avatar")).toHaveTextContent("TU");
  });
});

describe("an address cell", () => {
  const cell = (label: Label) => render(<MemoryRouter><AddressCell address={label.address} label={label} /></MemoryRouter>);
  it("draws a token's logo where the document icon was, and the icon again when the image fails", () => {
    const { container } = cell({ ...usd, verified: false });
    expect(imgs(container)[0]).toHaveAttribute("src", CC);
    expect(container.querySelector("svg")).toBeNull();
    fireEvent.error(imgs(container)[0]!);
    expect(container.querySelector("svg")).not.toBeNull();
  });
  it("is what it was for a token with no logo, and a contract never draws one", () => {
    const a = cell({ ...usd, logo: null });
    expect(imgs(a.container)).toHaveLength(0);
    expect(a.container.querySelector("svg")).not.toBeNull();
    a.unmount();
    const b = cell({ ...usd, kind: "contract", standard: null });
    expect(imgs(b.container)).toHaveLength(0);
  });
});

describe("a token chip", () => {
  it("draws the logo in place of the coin icon, and the coin icon when there is none or the image fails", () => {
    const a = render(<TokenChip move={move()} label={usd} />);
    expect(imgs(a.container)[0]).toHaveAttribute("src", CC);
    expect(a.container.querySelector("svg")).toBeNull();
    fireEvent.error(imgs(a.container)[0]!);
    expect(a.container.querySelector("svg")).not.toBeNull();
    a.unmount();
    const b = render(<TokenChip move={move()} label={{ ...usd, logo: null }} />);
    expect(imgs(b.container)).toHaveLength(0);
    expect(b.container.querySelector("svg")).not.toBeNull();
  });
  it("shows a warning, and no logo, for a token that has one", () => {
    const { container } = render(<TokenChip move={move()} label={{ ...usd, logo: null, warning: "Not Rome's WtROME twin" }} />);
    expect(imgs(container)).toHaveLength(0);
    expect(screen.getByRole("img", { name: /Warning/ })).toBeInTheDocument();
  });
});

describe("the gas coin's mark", () => {
  it("is drawn beside the symbol of an amount only when the server names a logo for the coin", () => {
    const a = render(<Amount raw="1000000000000000000" decimals={18} symbol="tROME" logo={OSTIA} />);
    expect(a.container.querySelector(".cmark svg")).not.toBeNull();
    expect(a.container).toHaveTextContent("1 tROME");
    a.unmount();
    const b = render(<Amount raw="1000000000000000000" decimals={18} symbol="tROME" />);
    expect(b.container.querySelector(".cmark")).toBeNull();
    expect(b.container).toHaveTextContent("1 tROME");
  });
  it("is a plain symbol with no logo, and a mark with one", () => {
    const a = render(<CoinSymbol coin={{ symbol: "tROME", logo: null }} />);
    expect(a.container.querySelector(".cmark")).toBeNull();
    a.unmount();
    const b = render(<CoinSymbol coin={{ symbol: "tROME", logo: OSTIA }} />);
    expect(b.container.querySelector(".cmark")).not.toBeNull();
    expect(b.container).toHaveTextContent("tROME");
  });
});

describe("the pages", () => {
  it("the token list shows each token's logo in its row, and the letters for one with none", async () => {
    const items = [tokenItem(0xb1, { logo: CC }), tokenItem(0xb2, { name: "Ostia Pass", symbol: "OPASS" })];
    fakeApi(Object.assign(route({ tokenPages: () => reply({ ...page(items), derived: true, total: 2, counts: { "ERC-20": 2, "ERC-721": 0, "ERC-1155": 0 }, gatewayCount: 0, erc3643Count: 0 }) }), { routed: true }));
    renderApp("/tokens");
    const rows = within(await screen.findByRole("table", { name: "Tokens" })).getAllByRole("row").slice(1);
    expect(imgs(rows[0]!)[0]).toHaveAttribute("src", CC);
    expect(imgs(rows[1]!)).toHaveLength(0);
    expect(within(rows[1]!).getByTestId("avatar")).toHaveTextContent("OP");
  });

  it("the token page shows the logo in its title", async () => {
    fakeApi(route({ tokenPages: (_a, sub) => (sub === "" ? reply(tokenDetail(0xcb, { logo: CC })) : reply({ ...page([]), derived: true })) }));
    renderApp(`/token/${addr(0xcb)}`);
    const title = (await screen.findByRole("heading", { level: 1 })).parentElement!;
    expect(imgs(title)[0]).toHaveAttribute("src", CC);
  });

  it("the search list shows a match's logo", async () => {
    const m = (n: number, logo: string | null) => ({ kind: "token", name: "Canton Coin", symbol: "CC", address: addr(n), warning: null, logo, path: `/token/${addr(n)}` });
    fakeApi(route({ search: () => reply({ path: m(0xcb, CC).path, matches: [m(0xcb, CC), m(0xcc, null)] }) }));
    renderApp("/search?q=cc");
    const items = within(await screen.findByRole("list")).getAllByRole("listitem");
    expect(imgs(items[0]!)[0]).toHaveAttribute("src", CC);
    expect(imgs(items[1]!)).toHaveLength(0);
  });

  it("a holding row shows the token's logo once, beside its name", async () => {
    const labels = labelsOf([{ ...usd, address: addr(0xcb) }]);
    fakeApi(route({
      tokens: (a) => reply({ address: a, standard: "ERC-20", name: "Test USD", symbol: "tUSD", decimals: 6, derived: true }),
      addresses: (a, sub) => (sub === "" ? reply(addressDetail({ address: a })) : sub === "tokens" ? reply({ ...page([holding({ logo: CC })]), derived: true }) : reply({ ...page([]), derived: true })),
      labels,
    }));
    renderApp(`/address/${addr(0x5b)}`);
    const card = await screen.findByRole("region", { name: "Token holdings" });
    await within(card).findByText("Test USD");
    expect(imgs(card)).toHaveLength(1);
    expect(imgs(card)[0]).toHaveAttribute("src", CC);
  });

  it("an address shows the coin's mark beside its balance when the server names one", async () => {
    fakeApi(route({ status: () => reply(status({ coin: { symbol: "tROME", decimals: 18, logo: OSTIA } })), addresses: (a, sub) => (sub === "" ? reply(addressDetail({ address: a, balance: "2000000000000000000" })) : reply({ ...page([]), derived: true })) }));
    const { container } = renderApp(`/address/${addr(0x5b)}`);
    await screen.findByText("tROME balance");
    await screen.findByText("2");
    expect(container.querySelector(".addr-bal .cmark svg")).not.toBeNull();
  });
});
