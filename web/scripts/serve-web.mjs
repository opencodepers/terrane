// Tiny static server for web/dist. No dependency.
// Usage: node web/scripts/serve-web.mjs [port]

import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const DIST = path.resolve(here, "..", "dist");

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".wasm": "application/wasm",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".ttf": "font/ttf",
  ".ember": "application/json; charset=utf-8",
  ".txt": "text/plain; charset=utf-8",
  ".md": "text/plain; charset=utf-8",
};

export function createStaticServer(root = DIST) {
  return http.createServer((req, res) => {
    try {
      const url = new URL(req.url, "http://localhost");
      let rel = decodeURIComponent(url.pathname);
      if (rel.endsWith("/")) rel += "index.html";
      const file = path.normalize(path.join(root, rel));
      if (!file.startsWith(root)) { res.writeHead(403); res.end("forbidden"); return; }
      if (!fs.existsSync(file) || !fs.statSync(file).isFile()) {
        // Project-style fallback: a directory without the trailing slash.
        res.writeHead(404, { "content-type": "text/plain" });
        res.end("not found: " + rel);
        return;
      }
      const type = MIME[path.extname(file).toLowerCase()] || "application/octet-stream";
      const stat = fs.statSync(file);
      res.writeHead(200, { "content-type": type, "content-length": stat.size, "cache-control": "no-store" });
      fs.createReadStream(file).pipe(res);
    } catch (err) {
      res.writeHead(500, { "content-type": "text/plain" });
      res.end("server error: " + err.message);
    }
  });
}

export function startServer(port = 0, root = DIST) {
  const server = createStaticServer(root);
  return new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(port, "127.0.0.1", () => resolve({ server, port: server.address().port }));
  });
}

const invoked = process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (invoked) {
  const port = Number(process.argv[2]) || 4173;
  if (!fs.existsSync(path.join(DIST, "index.html"))) {
    console.error("web/dist is missing. Run: node web/scripts/build-web.mjs");
    process.exit(1);
  }
  startServer(port).then(({ server }) => {
    console.log(`Terrane Web: http://127.0.0.1:${server.address().port}/ (serving ${DIST})`);
  });
}
