import { readFileSync, statSync } from "node:fs";
import { basename } from "node:path";
import { gunzipSync } from "node:zlib";
import { ConfigError } from "./config.ts";

/**
 * Which network (autonomous system, by its AS number) an address belongs to, read from a file on the host: no call goes out per request.
 * The file is the IP to ASN Lite data of DB-IP (https://db-ip.com, CC BY 4.0), a CSV of `first,last,AS number,name` lines, plain or gzipped.
 * Only the first three fields are read. It is loaded once at start into sorted ranges, for IPv4 in typed arrays and for IPv6 as 128-bit
 * numbers, and an address is found by binary search.
 */

/** One parsed address: IPv4 as a 32-bit number, IPv6 as a 128-bit one. */
export type ParsedIp = { v: 4; n: number } | { v: 6; n: bigint };

/** Four decimal numbers of at most three digits, 0 to 255, with no leading zero (a leading zero is read as octal by some tools, so it is not an address here). */
function parseV4(s: string): number | null {
  const m = /^(0|[1-9]\d{0,2})\.(0|[1-9]\d{0,2})\.(0|[1-9]\d{0,2})\.(0|[1-9]\d{0,2})$/.exec(s);
  if (!m) return null;
  const b = [m[1]!, m[2]!, m[3]!, m[4]!].map(Number);
  if (b.some((x) => x > 255)) return null;
  return ((b[0]! * 256 + b[1]!) * 256 + b[2]!) * 256 + b[3]!;
}

/** IPv6 text (with `::`, and with an IPv4 tail) as a 128-bit number, or null when it is not an address. */
function parseV6(s: string): bigint | null {
  let text = s;
  const dot = text.lastIndexOf(".");
  if (dot >= 0) {
    const cut = text.lastIndexOf(":");
    const tail = parseV4(text.slice(cut + 1));
    if (tail === null) return null;
    text = `${text.slice(0, cut + 1)}${(tail >>> 16).toString(16)}:${(tail & 0xffff).toString(16)}`;
  }
  const halves = text.split("::");
  if (halves.length > 2) return null;
  const head = halves[0] ? halves[0].split(":") : [], tail = halves.length === 2 && halves[1] ? halves[1].split(":") : [];
  if (halves.length === 1 ? head.length !== 8 : head.length + tail.length > 7) return null;
  const groups = [...head, ...(halves.length === 2 ? Array(8 - head.length - tail.length).fill("0") : []), ...tail];
  if (groups.length !== 8 || !groups.every((g) => /^[0-9a-f]{1,4}$/.test(g))) return null;
  let n = 0n;
  for (const g of groups) n = (n << 16n) | BigInt(parseInt(g, 16));
  return n;
}

/** An address as the faucet gets it from the connection: IPv4, IPv6, IPv6 with a zone (`%eth0`), or in brackets. An IPv4 address written as IPv6 is that IPv4 address. Null when it is not an address. */
export function parseIp(text: string | undefined): ParsedIp | null {
  if (text === undefined) return null;
  let a = text.trim().toLowerCase().replace(/%.*$/, "");
  if (a.startsWith("[") && a.endsWith("]")) a = a.slice(1, -1);
  if (!a.includes(":")) {
    const n = parseV4(a);
    return n === null ? null : { v: 4, n };
  }
  const n = parseV6(a);
  if (n === null) return null;
  // ::ffff:a.b.c.d (the first 80 bits zero, then 16 ones)
  if (n >> 32n === 0xffffn) return { v: 4, n: Number(n & 0xffffffffn) };
  return { v: 6, n };
}

export interface AsnTable {
  /** When the data is from: the year and month in the file's name (the first of that month), else the file's modified time. As `YYYY-MM-DD`. */
  date: string;
  /** The same moment, in milliseconds since the epoch. */
  dateMs: number;
  /** How many ranges were read, IPv4 and IPv6 together. */
  ranges: number;
  /** The AS number of an address, or null when it is not in the data or is not an address. */
  lookup(ip: string | undefined): number | null;
}

const MAX_ASN = 4294967295;

interface V4 { starts: Uint32Array; ends: Uint32Array; asns: Uint32Array }
interface V6 { starts: bigint[]; ends: bigint[]; asns: Uint32Array }

/** Sorts ranges by their first address. A table that is in order already (the data is) is left as it is. */
function ordered<T extends number | bigint>(starts: T[], ends: T[], asns: number[]): { starts: T[]; ends: T[]; asns: number[] } {
  let sorted = true;
  for (let i = 1; i < starts.length; i++) if (starts[i]! < starts[i - 1]!) { sorted = false; break; }
  if (sorted) return { starts, ends, asns };
  const at = starts.map((_, i) => i).sort((a, b) => (starts[a]! < starts[b]! ? -1 : starts[a]! > starts[b]! ? 1 : 0));
  return { starts: at.map((i) => starts[i]!), ends: at.map((i) => ends[i]!), asns: at.map((i) => asns[i]!) };
}

/** The ranges must not overlap, or a binary search could land on the wrong one. */
function checkApart<T extends number | bigint>(starts: ArrayLike<T>, ends: ArrayLike<T>, label: string): void {
  for (let i = 1; i < starts.length; i++) if (starts[i]! <= ends[i - 1]!) throw new ConfigError(`${label} has ranges that overlap`);
}

/**
 * Reads the CSV text. `label` names the setting and the file in each error. A line that is not `first,last,AS number,...` (the name may hold commas and quotes, and is never read), a range
 * whose ends are not of one family or are in the wrong order, an AS number outside 1 to 4294967295, ranges that overlap, or no ranges at all stop the server at start.
 */
export function parseAsnCsv(text: string, label: string, date: { ms: number }): AsnTable {
  const s4: number[] = [], e4: number[] = [], a4: number[] = [];
  const s6: bigint[] = [], e6: bigint[] = [], a6: number[] = [];
  const lines = text.split("\n");
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]!.trim();
    if (line === "") continue;
    const c1 = line.indexOf(","), c2 = c1 < 0 ? -1 : line.indexOf(",", c1 + 1), c3 = c2 < 0 ? -1 : line.indexOf(",", c2 + 1);
    const asnText = c2 < 0 ? "" : line.slice(c2 + 1, c3 < 0 ? undefined : c3).trim();
    const first = c1 < 0 ? null : parseIp(line.slice(0, c1)), last = c2 < 0 ? null : parseIp(line.slice(c1 + 1, c2));
    const asn = /^\d{1,10}$/.test(asnText) ? Number(asnText) : NaN;
    if (first === null || last === null || first.v !== last.v || !(asn >= 1 && asn <= MAX_ASN) || first.n > last.n) {
      throw new ConfigError(`${label} line ${i + 1} is not a range of "first address,last address,AS number"`);
    }
    if (first.v === 4) { s4.push(first.n); e4.push((last as { n: number }).n); a4.push(asn); }
    else { s6.push(first.n); e6.push((last as { n: bigint }).n); a6.push(asn); }
  }
  const ranges = s4.length + s6.length;
  if (ranges === 0) throw new ConfigError(`${label} has no ranges`);
  const o4 = ordered(s4, e4, a4), o6 = ordered(s6, e6, a6);
  checkApart(o4.starts, o4.ends, label);
  checkApart(o6.starts, o6.ends, label);
  const v4: V4 = { starts: Uint32Array.from(o4.starts), ends: Uint32Array.from(o4.ends), asns: Uint32Array.from(o4.asns) };
  const v6: V6 = { starts: o6.starts, ends: o6.ends, asns: Uint32Array.from(o6.asns) };

  /** The last range whose first address is at or before `n`, if it reaches `n`. */
  function find4(n: number): number | null {
    let lo = 0, hi = v4.starts.length - 1, at = -1;
    while (lo <= hi) {
      const mid = (lo + hi) >>> 1;
      if (v4.starts[mid]! <= n) { at = mid; lo = mid + 1; } else hi = mid - 1;
    }
    return at >= 0 && v4.ends[at]! >= n ? v4.asns[at]! : null;
  }
  function find6(n: bigint): number | null {
    let lo = 0, hi = v6.starts.length - 1, at = -1;
    while (lo <= hi) {
      const mid = (lo + hi) >>> 1;
      if (v6.starts[mid]! <= n) { at = mid; lo = mid + 1; } else hi = mid - 1;
    }
    return at >= 0 && v6.ends[at]! >= n ? v6.asns[at]! : null;
  }
  return {
    date: new Date(date.ms).toISOString().slice(0, 10), dateMs: date.ms, ranges,
    lookup(ip) {
      const p = parseIp(ip);
      return p === null ? null : p.v === 4 ? find4(p.n) : find6(p.n);
    },
  };
}

/** The data's date: the `YYYY-MM` in the file's name (DB-IP names a file for its month), else the time the file was last changed. */
function dateOf(file: string, modified: number): number {
  const m = /(?:^|[^0-9])(20\d\d)-(0[1-9]|1[0-2])(?:[^0-9]|$)/.exec(basename(file));
  return m ? Date.UTC(Number(m[1]), Number(m[2]) - 1, 1) : modified;
}

/** Reads the data file `FAUCET_ASN_DATA` names. A file that is missing, not readable, or not the data stops the server at start. The message names the setting and never quotes the file's contents. */
export function loadAsnTable(file: string, read: (path: string) => Buffer = (p) => readFileSync(p), modified: (path: string) => number = (p) => statSync(p).mtimeMs): AsnTable {
  let bytes: Buffer, when: number;
  try {
    bytes = read(file);
    when = modified(file);
  } catch {
    throw new ConfigError(`FAUCET_ASN_DATA ${file} cannot be read`);
  }
  if (bytes.length >= 2 && bytes[0] === 0x1f && bytes[1] === 0x8b) {
    try {
      bytes = gunzipSync(bytes);
    } catch {
      throw new ConfigError(`FAUCET_ASN_DATA ${file} is not a gzip file that can be read`);
    }
  }
  return parseAsnCsv(bytes.toString("utf8"), `FAUCET_ASN_DATA ${file}`, { ms: dateOf(file, when) });
}
