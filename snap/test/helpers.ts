import { RootJSXElementStruct } from "@metamask/snaps-sdk/jsx";

import { ROW_LABEL_MAX, ROW_VALUE_MAX } from "../src/ui.tsx";

/** Throws unless MetaMask would accept this as the content of an interface or a window: the same full check of every component and its children that snap_createInterface and snap_dialog make, and the 360 px layout check of every screen. */
export function assertInterface(el: unknown): void {
  RootJSXElementStruct.assert(el);
  const bad = layoutProblems(el);
  if (bad.length) throw new Error(`The layout does not fit 360 px:\n${bad.join("\n")}`);
}

/** The longest run of characters with no space a Text may hold: about 28 characters is 250 px of the 328 px a line has. */
export const WORD_MAX = 28;
/** The widest a button of a footer may be: two sit side by side. */
export const FOOTER_BUTTON_MAX = 14;

const childrenOf = (e: unknown): unknown[] => {
  const c = (e as { props?: { children?: unknown } })?.props?.children;
  return (Array.isArray(c) ? c.flat(Infinity) : [c]).filter((x) => x !== null && x !== undefined && x !== false && x !== true);
};
const plain = (e: unknown): string => (typeof e === "string" || typeof e === "number" ? String(e) : childrenOf(e).map(plain).join(""));

/**
 * What would not fit the popup of MetaMask (360 px wide): a Row whose label or value is too long (the value runs into the label), an address in a Text or a Row that is not shortened (an unbreakable run of 42 characters),
 * any word longer than WORD_MAX, and footer buttons whose names are too long to sit two side by side. A long value belongs under its label, a full address in a Copyable (it wraps).
 */
export function layoutProblems(el: unknown): string[] {
  const out: string[] = [];
  const walk = (e: unknown, inCopyable: boolean): void => {
    if (e === null || e === undefined || typeof e !== "object") return;
    if (Array.isArray(e)) { e.forEach((x) => walk(x, inCopyable)); return; }
    const x = e as { type?: string; props?: Record<string, unknown> };
    const p = x.props ?? {};
    if (x.type === "Row") {
      const label = String(p.label ?? "");
      if (label.length > ROW_LABEL_MAX) out.push(`Row label too long (${label.length}): ${label}`);
      for (const c of childrenOf(x)) {
        const t = (c as { type?: string }).type;
        if (t === "Text") { const v = plain(c); if (v.length > ROW_VALUE_MAX) out.push(`Row value too long (${v.length}) for "${label}": ${v}`); }
        else if (t === "Address") continue; // a shortened one fits; one that is not is reported below, wherever it is
        else out.push(`Row "${label}" holds a ${t}: only a short Text or a shortened Address`);
      }
    }
    if (x.type === "Address" && p.truncate === false) out.push(`An address that is not shortened: ${String(p.address)}`);
    if (x.type === "Text" || x.type === "Heading" || x.type === "Bold") {
      for (const w of plain(x).split(/\s+/)) if (w.length > WORD_MAX) out.push(`A word of ${w.length} characters in a ${x.type}, which does not wrap: ${w}`);
    }
    if (x.type === "Footer") for (const c of childrenOf(x)) { const n = plain(c); if (n.length > FOOTER_BUTTON_MAX) out.push(`Footer button too long (${n.length}): ${n}`); }
    for (const c of childrenOf(x)) walk(c, inCopyable || x.type === "Copyable");
  };
  walk(el, false);
  return out;
}

// Reads a Snap interface the way a person would: its words, and the controls it offers.
type El = { type?: string; props?: Record<string, unknown> } | string | number | boolean | null | undefined | El[];

export function allText(el: El): string {
  const out: string[] = [];
  const walk = (e: El): void => {
    if (e === null || e === undefined || e === false || e === true) return;
    if (typeof e === "string" || typeof e === "number") { out.push(String(e)); return; }
    if (Array.isArray(e)) { e.forEach(walk); return; }
    const p = e.props ?? {};
    for (const k of ["title", "label", "error", "value", "address"]) if (typeof p[k] === "string") out.push(p[k] as string);
    walk(p.children as El);
  };
  walk(el);
  return out.join("\n");
}

export function find(el: El, pred: (e: { type?: string; props: Record<string, unknown> }) => boolean): { type?: string; props: Record<string, unknown> }[] {
  const out: { type?: string; props: Record<string, unknown> }[] = [];
  const walk = (e: El): void => {
    if (e === null || e === undefined || typeof e !== "object") return;
    if (Array.isArray(e)) { e.forEach(walk); return; }
    const x = { type: e.type, props: e.props ?? {} };
    if (pred(x)) out.push(x);
    walk(x.props.children as El);
  };
  walk(el);
  return out;
}

export const named = (el: El, name: string) => find(el, (e) => e.props.name === name);
export const hasButton = (el: El, name: string): boolean => find(el, (e) => e.type === "Button" && e.props.name === name).length > 0;
