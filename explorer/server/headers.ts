/**
 * node server/headers.ts
 * Prints the pages' Content-Security-Policy and security headers as nginx lines, from the function the server uses (csp.ts). CAPTCHA_SCRIPT_URL is the faucet's human-check script,
 * set as for the server: its origin is then part of the policy. Run it as `explorer/run.sh headers`.
 */
import { nginxHeaderLines } from "./csp.ts";

function main(env: NodeJS.ProcessEnv): string {
  const raw = env.CAPTCHA_SCRIPT_URL || null;
  if (raw) {
    let ok = false;
    try { const u = new URL(raw); ok = u.protocol === "http:" || u.protocol === "https:"; } catch { /* not an address */ }
    if (!ok) throw new Error(`CAPTCHA_SCRIPT_URL must be an http or https address, not "${raw}"`);
  }
  return nginxHeaderLines(raw).join("\n") + "\n";
}

try {
  process.stdout.write(main(process.env));
} catch (e) {
  process.stderr.write(`headers: ${e instanceof Error ? e.message : String(e)}\n`);
  process.exit(1);
}
