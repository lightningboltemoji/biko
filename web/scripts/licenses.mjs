// Fails if any JS dependency's licence is outside the policy in rust/deny.toml.
// Walks the installed dependency graph from package.json the way Node resolves
// modules, so it reads every package that's installed, dev dependencies too.
import { existsSync, readFileSync, realpathSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ALLOWED = new Set([
  "MIT",
  "ISC",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "Apache-2.0",
  "Zlib",
  "Unicode-3.0",
  "CC0-1.0",
  "Unlicense",
  "0BSD",
  "BSL-1.0",
  "BlueOak-1.0.0",
  "MPL-2.0",
]);

/** An SPDX expression passes if every AND-term has an allowed OR-option. */
function allowed(expr) {
  const clean = expr.replace(/[()]/g, " ");
  return clean
    .split(/\s+AND\s+/)
    .every((term) => term.split(/\s+OR\s+/).some((l) => ALLOWED.has(l.trim())));
}

/** The licence a package.json declares, including the old object and array forms. */
function license(pkg) {
  const l = pkg.license ?? pkg.licenses;
  if (typeof l === "string") return l;
  if (Array.isArray(l)) return l.map((x) => x.type ?? x).join(" OR ");
  return l?.type ?? "UNKNOWN";
}

const web = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const read = (dir) => JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));

/** Where `name` resolves from `from`: Node's lookup, up through node_modules folders. */
function find(name, from) {
  for (let dir = from; !relative(web, dir).startsWith(".."); dir = dirname(dir)) {
    const p = join(dir, "node_modules", name);
    if (existsSync(join(p, "package.json"))) return realpathSync(p);
    if (dir === web) break;
  }
  return null;
}

const root = read(web);
const seen = new Map(); // real path -> package.json
const missing = [];
const queue = [[web, { ...root.dependencies, ...root.devDependencies }, {}]];
while (queue.length) {
  const [from, required, optional] = queue.pop();
  for (const [name, isOptional] of [
    ...Object.keys(required).map((n) => [n, false]),
    ...Object.keys(optional).map((n) => [n, true]),
  ]) {
    const dir = find(name, from);
    if (!dir) {
      // Optional dependencies (other platforms' binaries) and peers may be absent.
      if (!isOptional) missing.push(`${name} (from ${relative(web, from) || "package.json"})`);
      continue;
    }
    if (seen.has(dir)) continue;
    const pkg = read(dir);
    seen.set(dir, pkg);
    queue.push([
      dir,
      pkg.dependencies ?? {},
      { ...pkg.optionalDependencies, ...pkg.peerDependencies },
    ]);
  }
}

if (missing.length) {
  console.error(`Not installed (run bun install):\n  ${missing.join("\n  ")}`);
  process.exit(1);
}
const bad = [...seen.values()]
  .filter((p) => !allowed(license(p)))
  .map((p) => `${p.name}@${p.version}: ${license(p)}`);
if (bad.length) {
  console.error(`Licences outside the allowlist (rust/deny.toml):\n  ${bad.join("\n  ")}`);
  process.exit(1);
}
console.log(`licenses ok (${seen.size} packages)`);
if (process.argv.includes("--list"))
  for (const p of seen.values()) console.log(`${p.name}@${p.version} ${license(p)}`);
