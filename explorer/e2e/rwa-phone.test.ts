import { createReadStream, existsSync, statSync } from "node:fs";
import { createServer, type Server } from "node:http";
import { createRequire } from "node:module";
import { extname, join, resolve } from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { addr, rwaBacking, rwaView } from "../src/test-utils.tsx";

/**
 * The ERC-3643 page in a real browser, at the width of a phone: the built pages (EXPLORER_E2E_DIST) against the answers of the view and of the backing card and nothing else (a token with a registry change, a frozen
 * wallet, a forced transfer, a recovery and a chain that could not be read, so that every table of the page has rows). The page must not scroll sideways: each table is wrapped the way the explorer's other
 * wide tables are (a `.scroll` that scrolls inside the card), so it is the table that scrolls and the card stays in the width. Runs when EXPLORER_E2E_DIST is set (the `browser` job of
 * .github/workflows/explorer.yml does), with PLAYWRIGHT_CORE naming the playwright-core of explorer/test/l4.
 */
const dist = process.env.EXPLORER_E2E_DIST;
const TYPES: Record<string, string> = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".woff2": "font/woff2", ".json": "application/json", ".wasm": "application/wasm" };
const STATUS = {
  chainId: 770101, chainName: "Ostia", networkName: "DevNet", coin: { symbol: "tROME", decimals: 18 }, pins: { programVK: "0x" + "cd".repeat(32), rootC: "0x" + "cd".repeat(32), file: "session.txt" },
  ok: true, starting: false, problems: [], evm: true, canton: true, final: null, proving: null, latest: [], signers: null, faucet: { on: true }, publicRpc: true, indexHead: 1, indexLag: 0, deriveCursor: 1, chainInstance: "i1",
};
const TOKEN = addr(0xcb);
const view = rwaView();
const backing = rwaBacking();
backing.chains.push({ name: "Ethereum Sepolia testnet", ostia: false, decimals: null, supply: null, net: null, cap: null, error: "the chain's RPC did not answer: request timed out after 8000 ms (eth_call to the token)" });
const json = (body: unknown, status = 200) => ({ status, body });
const answer = (path: string) => {
  if (path === "/api/status") return json(STATUS);
  if (path === `/api/rwa/${TOKEN}`) return json(view);
  if (path === `/api/rwa/${TOKEN}/backing`) return json(backing);
  return json({ error: "Not found." }, 404);
};

describe.skipIf(!dist)("the ERC-3643 page, in a browser on a phone", () => {
  let server: Server, browser: any, base = "";
  beforeAll(async () => {
    server = createServer((req, res) => {
      const path = new URL(req.url!, "http://127.0.0.1").pathname;
      if (path.startsWith("/api/")) {
        const a = answer(path);
        res.writeHead(a.status, { "content-type": "application/json" }).end(JSON.stringify(a.body));
        return;
      }
      let file = join(resolve(dist!), path);
      if (!existsSync(file) || !statSync(file).isFile()) file = join(resolve(dist!), "index.html");
      res.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream" });
      createReadStream(file).pipe(res);
    });
    await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
    base = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
    const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT_CORE ?? "playwright-core");
    browser = await chromium.launch({ args: ["--no-sandbox"] });
  }, 60_000);
  afterAll(async () => { await browser?.close(); await new Promise((done) => server?.close(done)); });

  it.each([360, 390])("keeps the page inside the width, with every table scrolling inside its own card, at %i px", async (width) => {
    const page = await browser.newPage({ viewport: { width, height: 900 } });
    await page.goto(`${base}/rwa/${TOKEN}`, { waitUntil: "load" });
    await page.evaluate(() => document.fonts.ready);
    await page.waitForSelector('table[aria-label="Backing by chain"]');
    await page.waitForSelector('table[aria-label="Recoveries list"]');
    const r = await page.evaluate(() => {
      const w = document.documentElement.clientWidth;
      const tables = [...document.querySelectorAll("table.tbl")].map((t) => {
        const wrap = t.closest(".scroll") as HTMLElement | null, card = t.closest(".card") as HTMLElement;
        return { name: t.getAttribute("aria-label"), wrapped: wrap !== null && wrap.parentElement === card, wrapRight: wrap ? Math.round(wrap.getBoundingClientRect().right) : null, cardRight: Math.round(card.getBoundingClientRect().right), tableWidth: Math.round(t.getBoundingClientRect().width), scrolls: wrap ? wrap.scrollWidth > wrap.clientWidth : null };
      });
      // what reaches past the width, to name it if the page scrolls
      const past = [...document.querySelectorAll("body *")].filter((e) => e.getBoundingClientRect().right > w + 1 && !e.closest(".scroll")).slice(0, 8).map((e) => `${e.tagName.toLowerCase()}.${e.className} ${Math.round(e.getBoundingClientRect().right)}`);
      return { w, scrollWidth: document.documentElement.scrollWidth, tables, past };
    });
    await page.close();
    expect(r.tables.length).toBeGreaterThanOrEqual(7);
    expect(r.scrollWidth, `the page scrolls sideways at ${width}: ${JSON.stringify(r.past)}`).toBeLessThanOrEqual(r.w);
    for (const t of r.tables) {
      expect(t.wrapped, `${t.name} is in a .scroll of its card`).toBe(true);
      expect(t.wrapRight, `${t.name} stays in its card`).toBeLessThanOrEqual(t.cardRight);
      expect(t.cardRight, `${t.name}'s card stays in the width`).toBeLessThanOrEqual(r.w);
    }
    // the table of chains is wider than a phone, and it is the table that scrolls
    const chains = r.tables.find((t: { name: string }) => t.name === "Backing by chain");
    expect(chains.tableWidth).toBeGreaterThan(r.w - 64);
    expect(chains.scrolls).toBe(true);
  });
});
