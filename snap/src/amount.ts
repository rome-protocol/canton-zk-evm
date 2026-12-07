// Amounts: what a person types, and what the Snap shows.
import { formatUnits, parseUnits } from "viem";

export type ParsedAmount = { ok: true; value: bigint } | { ok: false; error: string };

/** A positive decimal amount with at most `decimals` places. */
export function parseAmount(text: string, decimals: number): ParsedAmount {
  const t = text.trim();
  if (t === "") return { ok: false, error: "Enter an amount." };
  if (t.includes(",")) return { ok: false, error: "Use a point for the decimals, for example 1.5." };
  if (!/^(\d+(\.\d*)?|\.\d+)$/.test(t)) return { ok: false, error: "The amount must be a number, for example 1.5." };
  const places = (t.split(".")[1] ?? "").length;
  if (places > decimals) return { ok: false, error: `This token has ${decimals} decimals. Use at most ${decimals} after the point.` };
  const value = parseUnits(t.startsWith(".") ? `0${t}` : t, decimals);
  if (value <= 0n) return { ok: false, error: "The amount must be more than 0." };
  return { ok: true, value };
}

/** An amount for a screen: at most 6 decimals, no trailing zeros; a nonzero amount below that shows as "<0.000001". */
export function formatAmount(value: bigint, decimals: number): string {
  if (value === 0n) return "0";
  const [whole = "0", frac = ""] = formatUnits(value, decimals).split(".");
  const cut = frac.slice(0, 6).replace(/0+$/, "");
  if (whole === "0" && cut === "") return "<0.000001";
  return cut ? `${whole}.${cut}` : whole;
}
