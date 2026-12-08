import { createReadStream, existsSync, statSync } from "node:fs";
import { createServer, type Server } from "node:http";
import { createRequire } from "node:module";
import { extname, join, resolve } from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";

/**
 * The header in a real browser: the built pages (EXPLORER_E2E_DIST) against a status answer and nothing else, so only the shell is drawn. At 1280, 1440 and 1920 px, on the home page and on a block page,
 * the links sit on one row or are folded into the menu button, never on two; the header's search box is a compact field that opens on focus without moving a link, and Escape or leaving it closes it again;
 * and at 360 px the menu works as before. Runs when EXPLORER_E2E_DIST is set (the `browser` job of .github/workflows/explorer.yml does), with PLAYWRIGHT_CORE naming the playwright-core of explorer/test/l4.
 */
const dist = process.env.EXPLORER_E2E_DIST;
const TYPES: Record<string, string> = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".woff2": "font/woff2", ".json": "application/json", ".wasm": "application/wasm" };
const STATUS = {
  chainId: 770101, chainName: "Ostia", networkName: "DevNet", coin: { symbol: "tROME", decimals: 18 }, pins: { programVK: "0x" + "cd".repeat(32), rootC: "0x" + "cd".repeat(32), file: "session.txt" },
  ok: true, starting: false, problems: [], evm: true, canton: true, final: null, proving: null, latest: [], signers: null, faucet: { on: true }, publicRpc: true, indexHead: 1, indexLag: 0, deriveCursor: 1, chainInstance: "i1",
};
const PAGES = ["/", "/block/5"];
const APPS = { swapUrl: "https://swap.ostia.testnet.romeprotocol.xyz/", bridgeUrl: "https://bridge.ostia.testnet.romeprotocol.xyz/" };

describe.skipIf(!dist)("the header's links, in a browser", () => {
  let server: Server, browser: any, base = "";
  // The status answer names the Swap and Bridge sites only while a test sets `apps`, and says the chain is Quantum Safe only while a test sets `quantum`.
  let apps = false, quantum = false;
  beforeAll(async () => {
    server = createServer((req, res) => {
      const path = new URL(req.url!, "http://127.0.0.1").pathname;
      if (path === "/api/status") { res.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify({ ...STATUS, ...(apps ? APPS : {}), ...(quantum ? { quantumSafe: true } : {}) })); return; }
      if (path.startsWith("/api/")) { res.writeHead(404, { "content-type": "application/json" }).end(JSON.stringify({ error: "Not found." })); return; }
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

  async function open(path: string, width: number) {
    const page = await browser.newPage({ viewport: { width, height: 700 } });
    await page.goto(base + path, { waitUntil: "load" });
    await page.evaluate(() => document.fonts.ready);
    await page.waitForSelector(".top .name");
    await page.waitForTimeout(150);   // the header measures itself once the fonts are in
    return page;
  }

  /** Where the header's parts are: the tops of the links (and whether the nav is drawn), the menu button, the box. */
  const read = (page: any) => page.evaluate(() => {
    const nav = document.querySelector<HTMLElement>(".nav")!, menu = document.querySelector<HTMLElement>(".menu")!;
    const links = [...nav.querySelectorAll<HTMLElement>(".navlink")];
    const drawn = getComputedStyle(nav).visibility !== "hidden" && getComputedStyle(nav).display !== "none" && nav.getBoundingClientRect().width > 0;
    const box = document.querySelector<HTMLElement>(".top .search")?.getBoundingClientRect();
    return {
      drawn, tops: [...new Set(links.map((a) => Math.round(a.getBoundingClientRect().top)))], lefts: links.map((a) => Math.round(a.getBoundingClientRect().left)),
      menuShown: getComputedStyle(menu).display !== "none", expanded: menu.getAttribute("aria-expanded"), boxWidth: box ? Math.round(box.width) : null,
      pageScrolls: document.documentElement.scrollWidth > document.documentElement.clientWidth, headerH: Math.round(document.querySelector(".top")!.getBoundingClientRect().height),
    };
  });

  for (const width of [1280, 1440, 1920]) for (const path of PAGES) {
    it(`keeps every link on one row at ${width} px on ${path}, or folds them into the menu button`, async () => {
      const page = await open(path, width);
      const r = await read(page);
      await page.close();
      if (r.drawn) expect(r.tops, "the links are drawn: one row").toHaveLength(1); else expect(r.menuShown, "the links are folded: the menu button shows").toBe(true);
      // the links fit in the row from 1366 px on, with the search box too (the page's column is 1280 px at most)
      if (width >= 1366) expect(r.drawn).toBe(true);
      expect(r.pageScrolls).toBe(false);
    });
  }

  for (const width of [1280, 1440, 1920]) {
    it(`opens the search box on focus at ${width} px without moving a link, and closes it on Escape and on blur`, async () => {
      const page = await open("/block/5", width);
      const before = await read(page);
      expect(before.boxWidth).toBe(160);   // the compact box above a phone, so that twelve links share the row
      await page.focus(".top .search input");
      await page.waitForTimeout(400);   // the box opens over 150 ms
      const open_ = await read(page);
      expect(open_.boxWidth).toBe(380);
      expect(open_.lefts).toEqual(before.lefts);
      expect(open_.tops).toEqual(before.tops);
      expect(open_.headerH).toBe(before.headerH);
      expect(open_.drawn).toBe(before.drawn);
      await page.keyboard.press("Escape");
      await page.waitForTimeout(400);
      expect((await read(page)).boxWidth).toBe(before.boxWidth);
      expect(await page.evaluate(() => document.activeElement?.tagName)).not.toBe("INPUT");
      // the "/" key opens it again, and a click elsewhere closes it
      await page.keyboard.press("/");
      await page.waitForTimeout(400);
      expect((await read(page)).boxWidth).toBe(380);
      await page.mouse.click(5, 400);
      await page.waitForTimeout(400);
      expect((await read(page)).boxWidth).toBe(before.boxWidth);
      await page.close();
    });
  }

  for (const scheme of ["light", "dark"]) for (const width of [390, 1280]) {
    it(`draws the Ostia tile at the header's mark height, lime with the purple mark, at ${width} px in the ${scheme} theme`, async () => {
      const page = await browser.newPage({ viewport: { width, height: 700 }, colorScheme: scheme });
      await page.goto(base + "/block/5", { waitUntil: "load" });
      await page.waitForSelector(".top .name");
      const m = await page.evaluate(() => {
        const svg = document.querySelector<SVGSVGElement>(".top .brand svg.mark")!;
        const box = svg.getBoundingClientRect(), name = document.querySelector<HTMLElement>(".top .name")!.getBoundingClientRect();
        return {
          label: svg.getAttribute("aria-label"), role: svg.getAttribute("role"), w: box.width, h: box.height, sameRow: Math.abs((box.top + box.bottom) / 2 - (name.top + name.bottom) / 2) < 3,
          tile: getComputedStyle(svg.querySelector("rect")!).fill, ink: getComputedStyle(svg.querySelector("g")!).fill, masked: getComputedStyle(svg).maskImage,
        };
      });
      await page.close();
      expect(m.label).toBe("Rome");
      expect(m.role).toBe("img");
      expect([m.w, m.h]).toEqual([28, 28]);
      expect(m.sameRow).toBe(true);
      expect(m.tile).toBe("rgb(243, 255, 151)");   // #F3FF97 in both themes
      expect(m.ink).toBe("rgb(94, 10, 96)");        // #5E0A60 in both themes
      expect(m.masked).toBe("none");
    });
  }

  it("folds the links into the menu button where the search box and the links do not both fit (1000 px), still in one row, and the menu shows them", async () => {
    const page = await open("/block/5", 1000);
    const r = await read(page);
    expect(r.drawn).toBe(false);
    expect(r.menuShown).toBe(true);
    const row = r.headerH;
    await page.click(".menu");
    const o = await read(page);
    expect(o.drawn).toBe(true);
    expect(o.expanded).toBe("true");
    expect(o.tops.length).toBe(10);   // a column in the open menu
    await page.keyboard.press("Tab");
    await page.click(".menu");
    expect((await read(page)).drawn).toBe(false);
    expect(row).toBe(r.headerH);
    await page.close();
  });

  it("lets the home page's links stay in the row down to a narrower screen than a page with the search box (no box in the header there)", async () => {
    const home = await open("/", 1000);
    const block = await open("/block/5", 1000);
    const [h, b] = [await read(home), await read(block)];
    await home.close(); await block.close();
    expect(h.drawn).toBe(true);
    expect(h.tops).toHaveLength(1);
    expect(b.drawn).toBe(false);
  });

  for (const path of PAGES) {
    it(`keeps the menu as before at 360 px on ${path}: closed, opened by the button with its aria state, closed by choosing a page`, async () => {
      const page = await open(path, 360);
      const r = await read(page);
      expect(r.menuShown).toBe(true);
      expect(r.drawn).toBe(false);
      expect(r.expanded).toBe("false");
      expect(r.pageScrolls).toBe(false);
      expect(await page.getAttribute(".menu", "aria-controls")).toBe("pages");
      await page.click(".menu");
      const o = await read(page);
      expect(o.drawn).toBe(true);
      expect(o.expanded).toBe("true");
      await page.click('.nav a[href="/stats"]');
      await page.waitForURL(/\/stats$/);
      await page.waitForFunction(() => document.querySelector(".menu")!.getAttribute("aria-expanded") === "false");
      const c = await read(page);
      expect(c.drawn).toBe(false);
      expect(c.expanded).toBe("false");
      await page.close();
    });
  }

  describe("with the Swap and Bridge sites named", () => {
    beforeAll(() => { apps = true; });
    afterAll(() => { apps = false; });
    const links = (page: any) => page.evaluate(() => [...document.querySelectorAll<HTMLAnchorElement>(".nav .navlink")].map((a) => [a.textContent, a.getAttribute("href"), a.getAttribute("target")]));
    const external = [["Swap", APPS.swapUrl, "_blank"], ["Bridge", APPS.bridgeUrl, "_blank"]];

    for (const width of [1280, 1440, 1920]) for (const path of PAGES) {
      it(`keeps every link on one row at ${width} px on ${path}, or folds them into the menu button, with the page not scrolling sideways`, async () => {
        const page = await open(path, width);
        await page.waitForSelector('.nav a[target="_blank"]', { state: "attached" });
        const r = await read(page);
        const all = await links(page);
        await page.close();
        for (const e of external) expect(all).toContainEqual(e);
        if (r.drawn) expect(r.tops, "the links are drawn: one row").toHaveLength(1); else expect(r.menuShown, "the links are folded: the menu button shows").toBe(true);
        expect(r.pageScrolls).toBe(false);
      });
    }

    it("shows both links in the opened menu at 360 px, and the page does not scroll sideways", async () => {
      const page = await open("/block/5", 360);
      await page.waitForSelector('.nav a[target="_blank"]', { state: "attached" });
      await page.click(".menu");
      const o = await read(page);
      const all = await links(page);
      await page.close();
      expect(o.drawn).toBe(true);
      expect(o.tops.length).toBe(11);   // a column in the open menu
      for (const e of external) expect(all).toContainEqual(e);
      expect(o.pageScrolls).toBe(false);
    });
  });

  describe("on a Quantum Safe chain with the Swap and Bridge sites named: all twelve links", () => {
    beforeAll(() => { apps = true; quantum = true; });
    afterAll(() => { apps = false; quantum = false; });
    for (const width of [1280, 1440, 1920]) {
      it(`draws the twelve links on one row, not folded, with the page not scrolling sideways, at ${width} px on /block/5`, async () => {
        const page = await open("/block/5", width);
        await page.waitForSelector('.nav a[target="_blank"]', { state: "attached" });
        const r = await read(page);
        const count = await page.evaluate(() => document.querySelectorAll(".nav .navlink").length);
        const folded = await page.evaluate(() => document.querySelector(".top")!.classList.contains("folded"));
        await page.close();
        expect(count).toBe(12);
        expect(folded, "the header is not folded").toBe(false);
        expect(r.menuShown, "the menu button is not shown").toBe(false);
        expect(r.drawn, "the links are drawn").toBe(true);
        expect(r.tops, "one row").toHaveLength(1);
        expect(r.pageScrolls).toBe(false);
      });
    }
  });
});
