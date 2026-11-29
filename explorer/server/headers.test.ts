import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { nginxHeaderLines, nginxLine } from "./csp.ts";
import { createHttpServer } from "./http.ts";

const CLI = resolve(import.meta.dirname, "headers.ts");
const CHECK = "https://check.example/api.js?render=explicit";

let dir: string;
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "headers-"));
  mkdirSync(join(dir, "dist"));
  writeFileSync(join(dir, "dist", "index.html"), "<html>home</html>");
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

/** The headers the real server puts on its home page (an HTML file answer), which is the answer that carries every one of them. */
async function sent(captchaScriptUrl: string | null): Promise<Record<string, string>> {
  const s = createHttpServer(async () => ({ status: 200, body: {} }), join(dir, "dist"), undefined, null, undefined, undefined, captchaScriptUrl);
  await new Promise<void>((ok) => s.listen(0, "127.0.0.1", ok));
  try {
    const res = await fetch(`http://127.0.0.1:${(s.address() as AddressInfo).port}/`);
    const wanted = ["content-security-policy", "x-frame-options", "referrer-policy", "strict-transport-security", "x-content-type-options"];
    return Object.fromEntries(wanted.map((name) => [name, res.headers.get(name) ?? ""]));
  } finally {
    await new Promise((ok) => s.close(ok));
  }
}

/** `add_header <name> "<value>" always;` lines, read back into name and value. */
function parse(lines: readonly string[]): Record<string, string> {
  return Object.fromEntries(lines.map((l) => {
    const m = /^add_header (\S+) "([^"]*)" always;$/.exec(l);
    expect(m, l).not.toBeNull();
    return [m![1]!.toLowerCase(), m![2]!];
  }));
}

describe("the headers as nginx lines", () => {
  it("say exactly what the server sends on its pages: the policy, the security headers and nosniff, each with always", async () => {
    expect(parse(nginxHeaderLines(null))).toEqual(await sent(null));
  });

  it("carry the human check's origin in the policy, as the server's does, and nothing else of the address", async () => {
    const lines = nginxHeaderLines(CHECK);
    expect(parse(lines)).toEqual(await sent(CHECK));
    expect(lines.join("\n")).toContain("https://check.example;");
    expect(lines.join("\n")).not.toContain("render=explicit");
  });

  it("are five lines, one for each header", () => {
    expect(nginxHeaderLines(null).length).toBe(5);
  });

  it("refuse a value that nginx would read as something else: a quote, a backslash, a $ or a line break", () => {
    expect(nginxLine("x-a", "script-src 'self'; object-src 'none'")).toBe(`add_header x-a "script-src 'self'; object-src 'none'" always;`);
    for (const bad of ['a"b', "a\\b", "a$b", "a\nb", "a\rb"]) expect(() => nginxLine("x-a", bad), bad).toThrow();
  });
});

describe("node server/headers.ts", () => {
  const run = (env: Record<string, string>) =>
    spawnSync(process.execPath, [CLI], { encoding: "utf8", env: { PATH: process.env.PATH ?? "", ...env } });

  it("prints the lines of the function the server uses, one per line, and nothing else", () => {
    const r = run({});
    expect(r.status, r.stderr).toBe(0);
    expect(r.stdout).toBe(nginxHeaderLines(null).join("\n") + "\n");
  });

  it("takes the human check's script from CAPTCHA_SCRIPT_URL", () => {
    const r = run({ CAPTCHA_SCRIPT_URL: CHECK });
    expect(r.status, r.stderr).toBe(0);
    expect(r.stdout).toBe(nginxHeaderLines(CHECK).join("\n") + "\n");
  });

  it("stops with a plain message for a CAPTCHA_SCRIPT_URL that is not an http or https address, and prints no line", () => {
    const r = run({ CAPTCHA_SCRIPT_URL: "not an address" });
    expect(r.status).toBe(1);
    expect(r.stderr).toContain("CAPTCHA_SCRIPT_URL");
    expect(r.stdout).toBe("");
  });
});
