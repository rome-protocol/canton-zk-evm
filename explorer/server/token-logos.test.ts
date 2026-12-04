import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, writeFileSync, rmSync, readdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import type { Pool } from "pg";
import { contentSecurityPolicy } from "./csp.ts";
import { loadConfig } from "./config.ts";
import { createAccountRest } from "./rest/account-rest.ts";
import { accountRoutes } from "./rest/account-routes.ts";
import type { Answer } from "./api.ts";
import { REST_FIELDS as F, FIELDS } from "./rest/fields.ts";
import { listLogoIds, logoPath, parseTokenLogos } from "./token-logos.ts";

const IDS = ["cc", "eth", "ostia", "sol"];

const CC = "0x3a684295a13f3da05659e490c8d73acc8b0be6d0", WETH = "0x62274f867c1342fa1b66d79e126c2885d18ebdc3", FAKE = "0xdbcdf63c98062eb5cd866d48c20b92ef25147bb5", PLAIN = "0x" + "11".repeat(20);
const quiet = () => { const said: string[] = []; return { said, log: (m: string) => void said.push(m) }; };

describe("the logo files", () => {
  const SUMS: Record<string, string> = {
    "cc.png": "d92b5ed0a18fb4b1935959dc95d7de320d417fe117686e89fbe3dde1c31375b8",
    "eth.png": "2ac70e552f096927b8d5758abc58b810df6d86a243605f9f97c49c18cb472959",
    "sol.png": "943c48e760ec717f55363835067d501ff4bd6825a29732a18955e141ba536602",
    "ostia.png": "60210e988bcaf5a20cf81f62bd3b07ba6342c357e62c509621836b4f170a9550",
  };
  const BLOBS: Record<string, string> = {
    "cc.png": "a8a926f0195d6c39e3e348513c479d80114b54d2",
    "eth.png": "8ab888431c9ac47d907ce93f23e303238b1ae88f",
    "sol.png": "7e2a75efa2c11f4fc3922252a59cdaa8dc57910b",
    "ostia.png": "d79e021cfd68b0116a5808f99e16cff577910a8c",
  };
  it("are the registry's bytes, pinned by sha256 and by git blob id", () => {
    for (const [file, sum] of Object.entries(SUMS)) {
      const bytes = readFileSync(new URL(`../public/logos/${file}`, import.meta.url));
      expect(createHash("sha256").update(bytes).digest("hex"), file).toBe(sum);
      expect(createHash("sha1").update(`blob ${bytes.length}\0`).update(bytes).digest("hex"), file).toBe(BLOBS[file]);
    }
  });
  it("are the ids the setting may name, and SOURCE.md lists each file with its sha256", () => {
    const dir = new URL("../public/logos/", import.meta.url);
    const files = readdirSync(dir).filter((f) => f.endsWith(".png")).sort();
    expect(listLogoIds(dir.pathname)).toEqual(files.map((f) => f.replace(/\.png$/, "")));
    const note = readFileSync(new URL("SOURCE.md", dir), "utf8");
    for (const file of files) {
      expect(note, file).toContain(file);
      expect(note, file).toContain(createHash("sha256").update(readFileSync(new URL(file, dir))).digest("hex"));
    }
    for (const file of Object.keys(SUMS)) expect(files).toContain(file);
  });
  it("load from this site: the page policy limits scripts only, so an image from /logos is not refused", () => {
    expect(contentSecurityPolicy()).not.toMatch(/img-src|default-src/);
  });
});

describe("the logo ids", () => {
  const folder = (files: string[]) => {
    const dir = mkdtempSync(join(tmpdir(), "logos-"));
    for (const f of files) writeFileSync(join(dir, f), "x");
    return dir;
  };
  it("are the png files in the folder, by name, sorted", () => {
    const dir = folder(["sol.png", "acme-bond.png", "SOURCE.md", "notes.txt"]);
    try { expect(listLogoIds(dir)).toEqual(["acme-bond", "sol"]); } finally { rmSync(dir, { recursive: true }); }
  });
  it("leave out a file whose name is not a plain lowercase id, and a folder that is not there is no ids", () => {
    const dir = folder(["Upper.png", "a b.png", ".hidden.png", "ok1.png", "x".repeat(40) + ".png"]);
    try { expect(listLogoIds(dir)).toEqual(["ok1"]); } finally { rmSync(dir, { recursive: true }); }
    expect(listLogoIds(join(tmpdir(), "no-such-logos-folder"))).toEqual([]);
  });
  it("let the setting name a logo whose file was added, with no code change", () => {
    const { log, said } = quiet();
    const out = parseTokenLogos(JSON.stringify({ [CC]: "acme-bond", [WETH]: "cc" }), log, ["acme-bond", "cc"]);
    expect(out.tokens).toEqual({ [CC]: "/logos/acme-bond.png", [WETH]: "/logos/cc.png" });
    expect(said).toEqual([]);
  });
});

describe("EXPLORER_TOKEN_LOGOS", () => {
  it("is empty when not set, blank or {}", () => {
    for (const v of [undefined, "", "  ", "{}"]) expect(parseTokenLogos(v, quiet().log, IDS)).toEqual({ tokens: {}, coin: null });
  });
  it("maps lowercase addresses to the logo files, and the gas coin by the word native", () => {
    const { log, said } = quiet();
    const raw = JSON.stringify({ [CC.toUpperCase().replace("0X", "0x")]: "cc", [WETH]: "eth", native: "ostia" });
    expect(parseTokenLogos(raw, log, IDS)).toEqual({ tokens: { [CC]: logoPath("cc"), [WETH]: logoPath("eth") }, coin: logoPath("ostia") });
    expect(said).toEqual([]);
  });
  it("logs and ignores bad JSON, a value that is not an object, an unknown logo id and a key that is not an address, and never throws", () => {
    for (const bad of ["{not json", "[]", "null", "7", '"cc"']) {
      const { log, said } = quiet();
      expect(parseTokenLogos(bad, log, IDS)).toEqual({ tokens: {}, coin: null });
      expect(said.length).toBe(1);
      expect(said[0]).toMatch(/EXPLORER_TOKEN_LOGOS/);
    }
    const { log, said } = quiet();
    const out = parseTokenLogos(JSON.stringify({ [CC]: "cc", [WETH]: "doge", "0x12": "eth", [PLAIN]: 5, native: "nope" }), log, IDS);
    expect(out).toEqual({ tokens: { [CC]: logoPath("cc") }, coin: null });
    expect(said.length).toBe(4);
  });
  it("is read by the server's settings, and a bad one does not stop the server", () => {
    const base = { PINS_FILE: "/p", READER_PARTY: "reader::1220ab" };
    const file = () => `programVK=0x${"ab".repeat(32)}\nrootC=0x${"cd".repeat(32)}\n`;
    expect(loadConfig(base, file).logos).toEqual({ tokens: {}, coin: null });
    expect(loadConfig({ ...base, EXPLORER_TOKEN_LOGOS: JSON.stringify({ [CC]: "cc" }) }, file).logos.tokens).toEqual({ [CC]: "/logos/cc.png" });
    const err = console.error; console.error = () => undefined;
    try { expect(loadConfig({ ...base, EXPLORER_TOKEN_LOGOS: "{oops" }, file).logos).toEqual({ tokens: {}, coin: null }); } finally { console.error = err; }
  });
});

/** A pool that answers the few reads these routes make from rows, by the table each read names, so the answers' shape is read without a database. */
const buf = (a: string) => Buffer.from(a.slice(2), "hex");
const LOGOS = { [CC]: "/logos/cc.png", [WETH]: "/logos/eth.png", [FAKE]: "/logos/ostia.png" };
const LOOK = { [FAKE]: "Not Rome's WtROME twin" };
const tokenRow = (address: string) => ({ address: buf(address), standard: "ERC-20", name: "T", symbol: "T", decimals: 18, total_supply: "1", total_supply_block: 1, holder_count: 1, transfer_count: 1, first_transfer_block: 1, metadata_status: "read", gateway_wrapped: false, balance_mode: "x", creator: null, creation_block: null, verified: false, created_ts: null });
const labelRow = (address: string, over: Record<string, unknown> = {}) => ({ address: buf(address), token_name: "T", symbol: "T", standard: "ERC-20", decimals: 18, contract_name: null, verified: false, is_token: true, is_contract: true, is_seen: true, seen_contract: true, is_created: false, ...over });
const nameRow = (address: string) => ({ address: buf(address), name: "T", symbol: "T" });
function pool(listed: string[]): Pool {
  const rows = (sql: string): Record<string, unknown>[] => {
    if (/from blocks order by number/.test(sql)) return [{ number: 5 }];
    if (/from cursors/.test(sql)) return [{ position: 5 }];
    if (/unnest/.test(sql)) return listed.map((a) => labelRow(a));
    if (/tk\.name ilike/.test(sql)) return listed.map(nameRow);
    if (/from tokens tk join contracts/.test(sql)) return listed.map(tokenRow);
    return [];
  };
  return { query: async (sql: string) => ({ rows: rows(sql) }) } as unknown as Pool;
}
const call = async (listed: string[], path: string, lookalikes: Record<string, string> = LOOK, logos: Record<string, string> = LOGOS): Promise<Record<string, any>> => { // eslint-disable-line @typescript-eslint/no-explicit-any
  const accounts = createAccountRest(pool(listed), {}, lookalikes, logos);
  const [p, q] = path.split("?");
  const routes = accountRoutes({ accounts, reth: {} as never, search: async (): Promise<Answer> => ({ status: 404, body: { error: "no" } }) });
  const answer = await routes(p!.split("/").slice(1), new URLSearchParams(q))!();
  expect(answer.status).toBe(200);
  return answer.body as Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
};
const logos = (items: { logo?: unknown }[]) => items.map((i) => i.logo);

describe("the logo in each answer", () => {
  it("labels: a mapped token has its logo, an unmapped one null, and a lookalike never has one even when mapped", async () => {
    const b = await call([CC, PLAIN, FAKE], `/api/labels?addresses=${CC},${PLAIN},${FAKE}`);
    expect(logos(b.items)).toEqual(["/logos/cc.png", null, null]);
    expect(b.items[2].warning).toBe("Not Rome's WtROME twin");
  });
  it("labels: a mapped address that is not a token has no logo", async () => {
    const accounts = createAccountRest({ query: async () => ({ rows: [labelRow(WETH, { is_token: false, token_name: null, symbol: null })] }) } as unknown as Pool, {}, {}, LOGOS);
    expect((await accounts.labels([WETH]))[0]!.logo).toBeNull();
  });
  it("the token list and the token page", async () => {
    expect(logos((await call([CC, PLAIN, FAKE], "/api/tokens")).items)).toEqual(["/logos/cc.png", null, null]);
    expect((await call([CC], `/api/tokens/${CC}`)).logo).toBe("/logos/cc.png");
    expect((await call([FAKE], `/api/tokens/${FAKE}`)).logo).toBeNull();
    expect((await call([CC], `/api/tokens/${CC}`, LOOK, {})).logo).toBeNull();
  });
  it("the search matches", async () => {
    const answer = await call([CC, FAKE, PLAIN], "/api/search?q=ca");
    expect(logos(answer.matches)).toEqual(["/logos/cc.png", null, null]);
  });
  it("with no setting, no token has a logo, and every answer still carries the field", async () => {
    const b = await call([CC], `/api/labels?addresses=${CC}`, LOOK, {});
    expect(b.items[0]).toHaveProperty("logo", null);
    expect(Object.keys(b.items[0]).sort()).toEqual([...F.label].sort());
  });
  it("the field lists that serve it name logo", () => {
    for (const f of [F.label, F.tokenItem, F.tokenDetail, F.searchMatch, FIELDS.coin]) expect(f).toContain("logo");
  });
});
