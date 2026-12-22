// A static file server for a web build (the web demo or planner), on 127.0.0.1 only:
//   node e2e/serve.mjs <folder> <port>
// The folder is a build's output (dist-demo, dist-web) or a release's unpacked zip. Started by
// playwright.config.ts for the web projects; never serves outside the folder.
import { createReadStream, existsSync, statSync } from "node:fs";
import { createServer } from "node:http";
import path from "node:path";

const [dir, port] = [path.resolve(process.argv[2] ?? ""), Number(process.argv[3])];
if (!existsSync(path.join(dir, "index.html")) || !port) {
  console.error(`serve: no web build in ${dir} (build it first: npm run build:demo / npm run build:web)`);
  process.exit(1);
}

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript",
  ".mjs": "text/javascript",
  ".css": "text/css",
  ".json": "application/json",
  ".wasm": "application/wasm",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".webp": "image/webp",
  ".ico": "image/x-icon",
  ".woff2": "font/woff2",
  ".txt": "text/plain; charset=utf-8",
  ".po": "text/plain; charset=utf-8",
};

createServer((req, res) => {
  let rel;
  try {
    rel = decodeURIComponent(new URL(req.url ?? "/", "http://x").pathname);
  } catch {
    return res.writeHead(400).end();
  }
  let file = path.join(dir, rel);
  const inside = path.relative(dir, file);
  if (inside === ".." || inside.startsWith(`..${path.sep}`) || path.isAbsolute(inside)) return res.writeHead(403).end();
  if (existsSync(file) && statSync(file).isDirectory()) file = path.join(file, "index.html");
  if (!existsSync(file)) return res.writeHead(404).end();
  res.writeHead(200, { "content-type": TYPES[path.extname(file)] ?? "application/octet-stream", "cache-control": "no-store" });
  createReadStream(file).pipe(res);
}).listen(port, "127.0.0.1", () => console.log(`serve: ${dir} on http://127.0.0.1:${port}/`));
