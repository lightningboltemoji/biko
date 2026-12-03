// Assembles a Cloudflare Pages upload from a web build
// (.agents/docs/deploy.md).
//
//   node scripts/pages.mjs --api https://biko-api.example.com [--dist dist] [--out pages]
//
// It copies only the files a build consists of (index.html, favicon.svg and
// assets/*.{js,css,wasm,…}) and refuses anything else. A build that carried
// _worker.js, functions/, _redirects, _routes.json or its own _headers would
// otherwise have Pages run code or rewrite responses, CSP included. Then it
// writes _headers, the CSP that lets the page connect only to itself and the
// API, and config.json, the API's origin and the build's hash.
//
// The deploy job runs this from the repository, never from the build artifact,
// so code from the build's dependencies never decides the headers. It needs
// nothing but Node: no packages.

import { copyFileSync, lstatSync, mkdirSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { manifestOf } from "./build-hash.mjs";

const web = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const arg = (name, fallback) => {
  const i = process.argv.indexOf(`--${name}`);
  return i > 0 ? process.argv[i + 1] : fallback;
};
const fail = (msg) => {
  console.error(msg);
  process.exit(1);
};

const dist = resolve(arg("dist", join(web, "dist")));
const out = resolve(arg("out", join(web, "pages")));
const apiArg = arg("api", process.env.BIKO_API_ORIGIN);
if (!apiArg) fail("Give the API's origin: --api https://biko-api.example.com");

let api;
try {
  api = new URL(apiArg);
} catch {
  fail(`Not a URL: ${apiArg}`);
}
if (
  !["https:", "http:"].includes(api.protocol) ||
  api.origin !== apiArg.replace(/\/$/, "").toLowerCase()
)
  fail(`--api takes an origin like https://biko-api.example.com, without a path: ${apiArg}`);
const origin = api.origin;
const socket = origin.replace(/^http/, "ws");

// ------------------------------------------------------------ the files

/** Paths a build is made of; everything else is refused. */
const expected = (p) =>
  p === "index.html" ||
  p === "favicon.svg" ||
  /^assets\/[A-Za-z0-9._-]+\.(js|css|wasm|svg|png|webp|woff2)$/.test(p);

function walk(dir) {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name);
    const st = lstatSync(p);
    if (st.isSymbolicLink()) fail(`Refusing a symbolic link in the build: ${relative(dist, p)}`);
    return st.isDirectory() ? walk(p) : [relative(dist, p).split(sep).join("/")];
  });
}

const files = walk(dist);
const unexpected = files.filter((p) => !expected(p));
if (unexpected.length)
  fail(`The build has files a web build shouldn't:\n  ${unexpected.join("\n  ")}`);
if (!files.includes("index.html")) fail(`No index.html in ${dist}`);

rmSync(out, { recursive: true, force: true });
for (const p of files) {
  mkdirSync(dirname(join(out, p)), { recursive: true });
  copyFileSync(join(dist, p), join(out, p));
}
const { hash } = manifestOf(out, files);

// ------------------------------------------------------------ headers and config

// The embedded app's policy (rust/biko-server/src/web.rs), with two changes:
// connect-src names the API, and style elements are allowed inline instead of
// by nonce. CodeMirror injects a <style> element for its themes; a static host
// can't make a nonce per page, and a fixed one would be public. Styles still
// can't send anything out: img-src, font-src and @import stay on this origin.
const csp = [
  "default-src 'self'",
  "script-src 'self' 'wasm-unsafe-eval'",
  "style-src 'self' 'unsafe-inline'",
  "img-src 'self' blob: data:",
  "media-src 'self' blob:",
  `connect-src 'self' ${origin} ${socket}`,
  "worker-src 'self'",
  "font-src 'self'",
  "frame-src 'none'",
  "object-src 'none'",
  "base-uri 'none'",
  "form-action 'self'",
  "frame-ancestors 'none'",
].join("; ");

writeFileSync(
  join(out, "_headers"),
  `/*
  Content-Security-Policy: ${csp}
  X-Content-Type-Options: nosniff
  Referrer-Policy: no-referrer
  Cross-Origin-Opener-Policy: same-origin
  X-Frame-Options: DENY
  X-DNS-Prefetch-Control: off

/assets/*
  Cache-Control: public, max-age=31536000, immutable
`,
);
writeFileSync(join(out, "config.json"), `${JSON.stringify({ api: origin, build: hash })}\n`);

console.log(`Assembled ${files.length} files into ${out} for the API at ${origin}.`);
console.log(`web build sha256: ${hash}`);
