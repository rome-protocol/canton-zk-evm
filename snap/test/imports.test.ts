// The Snap's interim paths (design 2C: I4 the move card, I5 the ERC-4337 sends and the gas key, I6 the home page's send and swap screens) sit in modules of their own, so that a later version deletes them in one step.
// The frame-send, review and handler modules must not reach any of them, directly or through another module: this follows every import and re-export, type-only ones included, and fails when a listed file is missing.
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, normalize, relative, resolve } from "node:path";
import { describe, expect, it } from "vitest";

const ROOT = resolve(import.meta.dirname, "../..");
const START = ["snap/src/frame-send.ts", "snap/src/review.tsx", "snap/src/handler.ts"];
const FORBIDDEN = [
  "snap/src/submit.ts", "snap/src/funding.ts", "snap/src/userop.ts", "snap/src/move.tsx", "snap/src/send.tsx", "snap/src/swap.tsx",
  "shared/pq/account.ts", "shared/pq/bundler.ts", "shared/pq/operation.ts", "shared/pq/send.ts", "shared/pq/userop.ts",
];

/** The relative paths a source file imports or re-exports: `import ... from`, `import type ... from`, `export ... from`, and `import "x"`. A statement may span lines. */
export function importsOf(source: string): string[] {
  const out: string[] = [];
  for (const m of source.matchAll(/^[ \t]*(?:import|export)\b(?:[^;"']|"[^"]*"|'[^']*')*?\bfrom\s*["']([^"']+)["']|^[ \t]*import\s*["']([^"']+)["']/gm)) out.push((m[1] ?? m[2])!);
  return out.filter((p) => p.startsWith("."));
}

/** The files reached from `start`, each with the file that first led to it. `read` gives a file's source, or undefined when it is missing. */
export function reach(start: string[], read: (file: string) => string | undefined): Map<string, string> {
  const seen = new Map<string, string>(start.map((f) => [f, "(start)"]));
  const todo = [...start];
  while (todo.length) {
    const file = todo.pop()!, source = read(file);
    if (source === undefined) throw new Error(`${file} is missing`);
    for (const rel of importsOf(source)) {
      const target = normalize(join(dirname(file), rel.endsWith(".json") ? "" : rel));
      if (rel.endsWith(".json") || seen.has(target)) continue;
      seen.set(target, file);
      todo.push(target);
    }
  }
  return seen;
}

const disk = (file: string): string | undefined => (existsSync(join(ROOT, file)) ? readFileSync(join(ROOT, file), "utf8") : undefined);
const leaks = (start: string[], read: (file: string) => string | undefined) => { const seen = reach(start, read); return FORBIDDEN.filter((f) => seen.has(f)).map((f) => `${f} (from ${seen.get(f)})`); };

describe("the frame-send, review and handler modules reach none of the interim modules", () => {
  it("every listed file exists", () => {
    for (const f of [...START, ...FORBIDDEN]) expect(existsSync(join(ROOT, f)), f).toBe(true);
  });
  it("follows the imports through the Snap and the shared code, and finds none of them", () => {
    const seen = reach(START, disk);
    for (const f of ["shared/pq/frame.ts", "snap/src/config.ts", "snap/src/plain.ts", "snap/src/rpc.ts", "snap/src/seed.ts", "snap/src/tokens.ts", "snap/src/ui.tsx"]) expect(seen.has(f), f).toBe(true);
    expect(leaks(START, disk)).toEqual([]);
    expect([...seen.keys()].map((f) => relative(".", f)).every((f) => existsSync(join(ROOT, f)))).toBe(true);
  });
  it("the check can see them: the home page reaches every interim module", () => {
    expect(leaks(["snap/src/app.tsx"], disk).map((l) => l.split(" ")[0]).sort()).toEqual(
      ["shared/pq/account.ts", "shared/pq/bundler.ts", "shared/pq/operation.ts", "shared/pq/send.ts", "shared/pq/userop.ts", "snap/src/funding.ts", "snap/src/move.tsx", "snap/src/send.tsx", "snap/src/submit.ts", "snap/src/swap.tsx", "snap/src/userop.ts"].sort());
  });
});

describe("the check itself", () => {
  const files: Record<string, string> = {
    "a/start.ts": 'import { x } from "./mid.ts";\n',
    "a/mid.ts": 'import type { T } from "./deep.ts";\nexport * from "./other.ts";\n',
    "a/deep.ts": 'export { y } from\n  "../snap/src/submit.ts";\n',
    "a/other.ts": "export const z = 1;\n",
    "snap/src/submit.ts": 'import "./side.ts";\nimport { v } from "pkg";\nimport w from "../x.json" with { type: "json" };\n',
    "snap/src/side.ts": "",
  };
  const read = (f: string) => files[f];
  it("follows import, import type, export ... from (on one line or several) and a bare import, through other files", () => {
    expect([...reach(["a/start.ts"], read).keys()].sort()).toEqual(["a/deep.ts", "a/mid.ts", "a/other.ts", "a/start.ts", "snap/src/side.ts", "snap/src/submit.ts"]);
    expect(leaks(["a/start.ts"], read)).toEqual(["snap/src/submit.ts (from a/deep.ts)"]);
  });
  it("fails when a file it must read is missing", () => {
    expect(() => reach(["a/missing.ts"], read)).toThrow(/missing/);
    expect(() => reach(["a/start.ts"], (f) => (f === "a/other.ts" ? undefined : files[f]))).toThrow(/a\/other.ts is missing/);
  });
});
