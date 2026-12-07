// Serves the built Snap (the manifest, the bundle, the icon) the way `mm-snap serve` does, for `local:http://localhost:<port>`.
import { createServer } from "node:http";
import { readFileSync, existsSync } from "node:fs";
import { join, resolve } from "node:path";

const FILES = new Set(["/snap.manifest.json", "/dist/bundle.js", "/images/icon.svg", "/package.json"]);

export function serveSnap(root: string, port: number): Promise<{ id: string; close(): Promise<void> }> {
  const base = resolve(root);
  const server = createServer((req, res) => {
    const path = (req.url ?? "/").split("?")[0]!;
    const file = join(base, path);
    res.setHeader("access-control-allow-origin", "*");
    if (!FILES.has(path) || !existsSync(file)) { res.statusCode = 404; return res.end(); }
    res.setHeader("content-type", path.endsWith(".json") ? "application/json" : path.endsWith(".svg") ? "image/svg+xml" : "application/javascript");
    res.end(readFileSync(file));
  });
  return new Promise((r) => server.listen(port, "127.0.0.1", () => r({ id: `local:http://localhost:${port}`, close: () => new Promise<void>((c) => server.close(() => c())) })));
}
