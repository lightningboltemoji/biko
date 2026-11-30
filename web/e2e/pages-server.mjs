// Serves a Pages upload (scripts/pages.mjs) the way Cloudflare Pages does, for
// the split-deployment e2e run: files as they are, the rules in _headers
// applied, and index.html for any path without a file (Pages' single-page-app
// fallback). Only what bikō's upload uses is supported: `/*`-style rules.
//
//   node e2e/pages-server.mjs <dir> <port>

import { existsSync, readFileSync, statSync } from "node:fs";
import { createServer } from "node:http";
import { extname, join, normalize } from "node:path";

const [dir, port] = process.argv.slice(2);
const types = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript",
  ".css": "text/css",
  ".wasm": "application/wasm",
  ".svg": "image/svg+xml",
  ".json": "application/json",
};

/** _headers: a path pattern, then indented `Name: value` lines. */
const rules = [];
for (const line of readFileSync(join(dir, "_headers"), "utf8").split("\n")) {
  if (!line.trim()) continue;
  if (!/^\s/.test(line)) rules.push({ pattern: line.trim(), headers: [] });
  else {
    const i = line.indexOf(":");
    rules.at(-1).headers.push([line.slice(0, i).trim(), line.slice(i + 1).trim()]);
  }
}
const matches = (pattern, path) =>
  pattern.endsWith("*") ? path.startsWith(pattern.slice(0, -1)) : path === pattern;

createServer((req, res) => {
  const path = decodeURIComponent(new URL(req.url, "http://x").pathname);
  let file = join(dir, normalize(path));
  const servable =
    file.startsWith(join(dir, "/")) &&
    !path.startsWith("/_") &&
    existsSync(file) &&
    statSync(file).isFile();
  if (!servable) file = join(dir, "index.html");
  for (const rule of rules)
    if (matches(rule.pattern, path)) for (const [k, v] of rule.headers) res.setHeader(k, v);
  res.setHeader("Content-Type", types[extname(file)] ?? "application/octet-stream");
  res.end(readFileSync(file));
}).listen(Number(port), "127.0.0.1");
