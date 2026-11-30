import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { gzipSync } from "node:zlib";
import { afterEach, describe, expect, it } from "vitest";
import { ConfigError } from "./config.ts";
import { loadAsnTable, parseAsnCsv, parseIp } from "./asn.ts";

const when = { ms: Date.UTC(2026, 10, 1) };
const DATA = [
  '1.0.0.0,1.0.0.255,64500,"Example One, Inc."',
  "1.0.4.0,1.0.7.255,64501,Example-Two",
  '10.0.0.0,10.0.0.0,64502,"A ""quoted"" name"',
  "255.255.255.0,255.255.255.255,64503,Top",
  "2001:db8::,2001:db8:ffff:ffff:ffff:ffff:ffff:ffff,64510,Example V6",
  "2001:db9:1::,2001:db9:1:ffff:ffff:ffff:ffff:ffff,64511,Example V6 Two",
  "ffff::,ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff,64512,Top V6",
].join("\n");
const table = (text = DATA) => parseAsnCsv(text, "FAUCET_ASN_DATA x", when);

describe("an address", () => {
  it("reads IPv4, IPv6 and IPv4 written as IPv6, and nothing else", () => {
    expect(parseIp("1.2.3.4")).toEqual({ v: 4, n: 0x01020304 });
    expect(parseIp(" 1.2.3.4 ")).toEqual({ v: 4, n: 0x01020304 });
    expect(parseIp("::ffff:1.2.3.4")).toEqual({ v: 4, n: 0x01020304 });
    expect(parseIp("::FFFF:102:304")).toEqual({ v: 4, n: 0x01020304 });
    expect(parseIp("[::ffff:1.2.3.4]")).toEqual({ v: 4, n: 0x01020304 });
    expect(parseIp("0:0:0:0:0:ffff:1.2.3.4")).toEqual({ v: 4, n: 0x01020304 });
    expect(parseIp("2001:db8::1")).toEqual({ v: 6, n: (0x20010db8n << 96n) | 1n });
    expect(parseIp("2001:DB8::1%eth0")).toEqual({ v: 6, n: (0x20010db8n << 96n) | 1n });
    expect(parseIp("::")).toEqual({ v: 6, n: 0n });
    expect(parseIp("::1")).toEqual({ v: 6, n: 1n });
    expect(parseIp("1:2:3:4:5:6:7:8")).toEqual({ v: 6, n: 0x00010002000300040005000600070008n });
    for (const bad of [undefined, "", "unknown", "1.2.3", "1.2.3.4.5", "256.1.1.1", "01.2.3.4", "1.2.3.4:80", "2001:db8::1::2", "2001:db8:::1", "12345::", "1:2:3:4:5:6:7:8:9", "1:2:3:4:5:6:7", "::ffff:1.2.3.256", "g::1"]) expect(parseIp(bad), String(bad)).toBeNull();
  });
});

describe("the network of an address", () => {
  it("finds an IPv4 address inside a range, and at both ends of it", () => {
    const t = table();
    expect(t.lookup("1.0.0.0")).toBe(64500);
    expect(t.lookup("1.0.0.77")).toBe(64500);
    expect(t.lookup("1.0.0.255")).toBe(64500);
    expect(t.lookup("1.0.4.0")).toBe(64501);
    expect(t.lookup("1.0.7.255")).toBe(64501);
    expect(t.lookup("10.0.0.0")).toBe(64502);
    expect(t.lookup("255.255.255.255")).toBe(64503);
  });

  it("finds nothing just outside a range, in a gap, or before the first or after the last", () => {
    const t = table();
    expect(t.lookup("0.255.255.255")).toBeNull();
    expect(t.lookup("1.0.1.0")).toBeNull();
    expect(t.lookup("1.0.3.255")).toBeNull();
    expect(t.lookup("1.0.8.0")).toBeNull();
    expect(t.lookup("10.0.0.1")).toBeNull();
    expect(t.lookup("9.255.255.255")).toBeNull();
    expect(t.lookup("0.0.0.0")).toBeNull();
    expect(t.lookup("254.255.255.255")).toBeNull();
  });

  it("finds an IPv6 address inside a range, and at both ends of it", () => {
    const t = table();
    expect(t.lookup("2001:db8::")).toBe(64510);
    expect(t.lookup("2001:db8:1234::abcd")).toBe(64510);
    expect(t.lookup("2001:db8:ffff:ffff:ffff:ffff:ffff:ffff")).toBe(64510);
    expect(t.lookup("2001:db9:1::")).toBe(64511);
    expect(t.lookup("2001:db9:1:ffff:ffff:ffff:ffff:ffff")).toBe(64511);
    expect(t.lookup("ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff")).toBe(64512);
  });

  it("finds nothing outside an IPv6 range", () => {
    const t = table();
    expect(t.lookup("2001:db7:ffff:ffff:ffff:ffff:ffff:ffff")).toBeNull();
    expect(t.lookup("2001:db9::")).toBeNull();
    expect(t.lookup("2001:db9:2::")).toBeNull();
    expect(t.lookup("2001:db9:1:ffff:ffff:ffff:ffff:ffff".replace("1:ffff", "2:0"))).toBeNull();
    expect(t.lookup("::1")).toBeNull();
  });

  it("reads an IPv4 address written as IPv6 as that IPv4 address, and keeps the two families apart", () => {
    const t = table();
    expect(t.lookup("::ffff:1.0.0.77")).toBe(64500);
    expect(t.lookup("::ffff:100:4d")).toBe(64500);
    expect(t.lookup("::ffff:9.9.9.9")).toBeNull();
    // A table of IPv4 only has nothing for an IPv6 address whose low bits happen to match.
    expect(table("1.0.0.0,1.0.0.255,64500,x").lookup("::100:0")).toBeNull();
  });

  it("finds nothing for what is not an address, or no address", () => {
    const t = table();
    expect(t.lookup(undefined)).toBeNull();
    expect(t.lookup("")).toBeNull();
    expect(t.lookup("unknown")).toBeNull();
  });

  it("sorts ranges that come out of order, and reads blank lines and CRLF", () => {
    const t = table("2.0.0.0,2.0.0.255,2,b\r\n\r\n1.0.0.0,1.0.0.255,1,a\r\n");
    expect(t.ranges).toBe(2);
    expect(t.lookup("1.0.0.9")).toBe(1);
    expect(t.lookup("2.0.0.9")).toBe(2);
  });

  it("counts the ranges, and dates the data", () => {
    const t = table();
    expect(t.ranges).toBe(7);
    expect(t.date).toBe("2026-11-01");
    expect(t.dateMs).toBe(when.ms);
  });
});

describe("a data file that is not the data", () => {
  const bad = (text: string, words: RegExp) => expect(() => table(text), text).toThrow(words);
  it("is refused, naming the setting and the line and never quoting it", () => {
    bad("not a range", /FAUCET_ASN_DATA x line 1/);
    bad("1.0.0.0,1.0.0.255,64500,ok\nsecret-looking,1.0.0.255,64500,x", /line 2 is not a range/);
    bad("1.0.0.0,1.0.0.255", /line 1/);
    bad("1.0.0.0,1.0.0.255,0,x", /line 1/);
    bad("1.0.0.0,1.0.0.255,4294967296,x", /line 1/);
    bad("1.0.0.0,1.0.0.255,-5,x", /line 1/);
    bad("1.0.0.0,1.0.0.255,abc,x", /line 1/);
    bad("1.0.0.255,1.0.0.0,64500,x", /line 1/);
    bad("1.0.0.0,2001:db8::,64500,x", /line 1/);
    bad("1.0.0.0,1.0.0.255,64500,x\n1.0.0.200,1.0.1.0,64501,y", /overlap/);
    bad("2001:db8::,2001:db8::ff,1,x\n2001:db8::80,2001:db8::1ff,2,y", /overlap/);
    bad("", /no ranges/);
    bad("\n\n", /no ranges/);
  });
  it("never puts the line's text in the message", () => {
    try { table("leaked-text-here,1.0.0.0,1,x"); } catch (e) { expect(e).toBeInstanceOf(ConfigError); expect((e as Error).message).not.toContain("leaked-text-here"); }
  });
});

describe("the data file", () => {
  const dirs: string[] = [];
  afterEach(() => { for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true }); });
  const write = (name: string, bytes: string | Buffer): string => {
    const d = mkdtempSync(join(tmpdir(), "asn-"));
    dirs.push(d);
    const f = join(d, name);
    writeFileSync(f, bytes);
    return f;
  };

  it("is read plain or gzipped, and dated by the month in its name", () => {
    for (const bytes of [DATA, gzipSync(DATA)]) {
      const t = loadAsnTable(write("dbip-asn-lite-2026-09.csv.gz", bytes));
      expect(t.lookup("1.0.0.1")).toBe(64500);
      expect(t.date).toBe("2026-09-01");
    }
  });

  it("is dated by its modified time when its name has no month", () => {
    const t = loadAsnTable(write("asn.csv", DATA), (p) => Buffer.from(DATA), () => Date.UTC(2026, 4, 20, 13, 0));
    expect(t.date).toBe("2026-05-20");
  });

  it("stops the server, naming the setting, when it is missing, cannot be unzipped or is not the data", () => {
    expect(() => loadAsnTable("/nonexistent/asn.csv")).toThrow(/FAUCET_ASN_DATA \/nonexistent\/asn.csv cannot be read/);
    expect(() => loadAsnTable(write("a.csv.gz", Buffer.concat([Buffer.from([0x1f, 0x8b]), Buffer.from("junk")])))).toThrow(/not a gzip file/);
    expect(() => loadAsnTable(write("b.csv", "<html>nope</html>"))).toThrow(/FAUCET_ASN_DATA .* line 1/);
  });
});
