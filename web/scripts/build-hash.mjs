// The web build's hash (spec/reproducible-builds.md): SHA-256 of a manifest
// listing every file under dist/ as `<sha256>  <path>`, one per line, sorted
// by path. biko-server computes the same over what it embeds and reports it
// at /v1/info as `web_build`; scripts/pages.mjs puts it in config.json.
//
//   node scripts/build-hash.mjs            # prints the hash
//   node scripts/build-hash.mjs --manifest # prints the manifest, then the hash

import { createHash } from "node:crypto";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const here = fileURLToPath(import.meta.url);

function walk(dir) {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name);
    return statSync(p).isDirectory() ? walk(p) : [p];
  });
}

export const sha256 = (b) => createHash("sha256").update(b).digest("hex");

/** The manifest of `paths` (relative, `/`-separated) under `dir`, and its hash. */
export function manifestOf(
  dir,
  paths = walk(dir).map((p) => relative(dir, p).split(sep).join("/")),
) {
  const sorted = [...paths].sort((a, b) => Buffer.compare(Buffer.from(a), Buffer.from(b)));
  const manifest = sorted.map((f) => `${sha256(readFileSync(join(dir, f)))}  ${f}\n`).join("");
  return { manifest, hash: sha256(manifest) };
}

if (process.argv[1] && resolve(process.argv[1]) === here) {
  const { manifest, hash } = manifestOf(resolve(dirname(here), "../dist"));
  if (process.argv.includes("--manifest")) process.stdout.write(manifest);
  console.log(`web build sha256: ${hash}`);
}
