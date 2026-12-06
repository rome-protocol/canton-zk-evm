// The controlled rate: a file holds a decimal transactions-a-second figure (for example 17.3) or the word "stop".
// The driver reads it again every 2 seconds. A file that is missing, unreadable or says something else keeps the last rate.
import { readFileSync } from "node:fs";

export const RATE_FILE_POLL_MS = 2000;

/** What a file's text says: a number of tx/s (0 or more), "stop", or null when it says neither. */
export function parseRate(text) {
  const t = String(text ?? "").trim();
  if (t.toLowerCase() === "stop") return "stop";
  if (!/^[0-9]+(\.[0-9]+)?$/.test(t)) return null;
  const n = Number(t);
  return Number.isFinite(n) ? n : null;
}

/** The next state from the file's text (undefined when the file could not be read) and the last rate: { rate } or { stop: true }. */
export function nextRate(text, last) {
  const r = parseRate(text);
  if (r === "stop") return { rate: last, stop: true };
  return { rate: r === null ? last : r, stop: false };
}

/** Reads the file and applies nextRate; a read error keeps the last rate. */
export function readRateFile(path, last, read = (p) => readFileSync(p, "utf8")) {
  let text;
  try { text = read(path); } catch { text = undefined; }
  return nextRate(text, last);
}
