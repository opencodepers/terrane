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

export function createStaticServer(root = DIST, options = {}) {
  const isolated = options.coopCoep === true || process.env.TERRANE_COOP_COEP === "1";
  return http.createServer((req, res) => {
    try {
      if (isolated) {
        res.setHeader("Cross-Origin-Opener-Policy", "same-origin");
        res.setHeader("Cross-Origin-Embedder-Policy", "require-corp");
        res.setHeader("Cross-Origin-Resource-Policy", "same-origin");
      }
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

export function startServer(port = 0, root = DIST, options = {}) {
  const server = createStaticServer(root, options);
  return new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(port, "127.0.0.1", () => resolve({ server, port: server.address().port }));
  });
}

const invoked = process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (invoked) {
  const args = process.argv.slice(2);
  let port = 4173;
  let root = DIST;
  let coopCoep = false;
  for (let i = 0; i < args.length; i++) {
    if (args[i] === "--coop-coep") coopCoep = true;
    else if (args[i] === "--root") root = path.resolve(args[++i]);
    else if (/^\d+$/.test(args[i])) port = Number(args[i]);
  }
  if (!fs.existsSync(path.join(root, "index.html"))) {
    console.error(`web dist missing at ${root}. Run: node web/scripts/build-web.mjs (or build-threaded.mjs for the preview)`);
    process.exit(1);
  }
  startServer(port, root, { coopCoep }).then(({ server }) => {
    console.log(`Terrane Web: http://127.0.0.1:${server.address().port}/ (serving ${root}${coopCoep ? ", COOP/COEP isolated" : ""})`);
  });
}
