// Serves the built Snap (the manifest, the bundle, the icon) the way `mm-snap serve` does, for `local:http://localhost:<port>`.
import { createServer } from "node:http";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const FILES = ["/snap.manifest.json", "/dist/bundle.js", "/images/icon.svg", "/package.json"];

export function serveSnap(root: string, port: number): Promise<{ id: string; close(): Promise<void> }> {
  const base = resolve(root);
  // The request string only selects an entry here; the read uses the fixed path in the map, never the request.
  const files = new Map(FILES.map((name) => [name, resolve(base, "." + name)]));
  const server = createServer((req, res) => {
    const path = (req.url ?? "/").split("?")[0]!;
    const file = files.get(path);
    res.setHeader("access-control-allow-origin", "*");
    let body: Buffer | undefined;
    try { body = file === undefined ? undefined : readFileSync(file); } catch { body = undefined; }
    if (body === undefined) { res.statusCode = 404; return res.end(); }
    res.setHeader("content-type", path.endsWith(".json") ? "application/json" : path.endsWith(".svg") ? "image/svg+xml" : "application/javascript");
    res.end(body);
  });
  return new Promise((r) => server.listen(port, "127.0.0.1", () => r({ id: `local:http://localhost:${port}`, close: () => new Promise<void>((c) => server.close(() => c())) })));
}
