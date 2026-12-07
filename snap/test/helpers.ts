import { RootJSXElementStruct } from "@metamask/snaps-sdk/jsx";

/** Throws unless MetaMask would accept this as the content of an interface or a window: the same full check of every component and its children that snap_createInterface and snap_dialog make. */
export function assertInterface(el: unknown): void { RootJSXElementStruct.assert(el); }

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
