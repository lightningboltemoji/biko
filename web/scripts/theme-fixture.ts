// Writes spec/fixtures/themes.json (spec/themes.md §6) from the presets, the
// theme code and the colour mixes in styles.css, for both apps' tests to check
// against. Run after changing any of them: `bun run themes`.

import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  normalizeHex,
  PRESETS,
  parseTheme,
  SEEDS,
  type Seeds,
  themeCode,
  themeVars,
} from "../src/ui/theme";

const root = join(import.meta.dirname, "..");
const css = readFileSync(join(root, "src/styles.css"), "utf8");
const mix =
  /--([\w-]+): color-mix\(in srgb, var\(--([\w-]+)\)(?: (\d+(?:\.\d+)?)%)?, var\(--([\w-]+)\)(?: (\d+(?:\.\d+)?)%)?\);/g;

function rgb(h: string): number[] {
  const n = Number.parseInt(h.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function hex(c: number[]): string {
  return `#${c
    .map((x) => Math.round(x).toString(16).padStart(2, "0"))
    .join("")
    .toUpperCase()}`;
}

/** Every mix in styles.css for these colours, as the browser works it out. */
function tokens(s: Seeds): Record<string, string> {
  const vars: Record<string, number[]> = {};
  for (const [k, v] of Object.entries(themeVars(s))) {
    const h = normalizeHex(v);
    if (h) vars[k.slice(2)] = rgb(h);
  }
  const out: Record<string, string> = {};
  for (const m of css.matchAll(mix)) {
    const [, name, a, pa, b, pb] = m;
    const wb = pb ? Number(pb) / 100 : pa ? 1 - Number(pa) / 100 : 0.5;
    const ca = a ? vars[a] : undefined;
    const cb = b ? vars[b] : undefined;
    if (!ca || !cb || !name) continue;
    const c = ca.map((x, i) => x * (1 - wb) + (cb[i] ?? 0) * wb);
    vars[name] = c;
    out[name] = hex(c);
  }
  return out;
}

/** Codes for colours other than the presets', the extremes among them. */
const vectors = [
  "#000000,#000000,#000000,#000000,#000000,#000000",
  "#FFFFFF,#FFFFFF,#FFFFFF,#FFFFFF,#FFFFFF,#FFFFFF",
  "#0F1012,#ECEDEE,#8B9099,#F5B544,#3DD68C,#FF7B72",
  "#123456,#ABCDEF,#00FF00,#FF00FF,#010203,#FEDCBA",
];

const fixture = {
  presets: PRESETS.map((p) => {
    const v = themeVars(p.seeds);
    return {
      id: p.id,
      name: p.name,
      colors: SEEDS.map((k) => p.seeds[k]),
      code: themeCode(p.seeds),
      dark: v["color-scheme"] === "dark",
      tokens: tokens(p.seeds),
      people: Array.from({ length: 7 }, (_, i) => v[`--person-${i}`]),
    };
  }),
  codes: vectors.map((list) => {
    const seeds = parseTheme(list);
    if (!seeds) throw new Error(`not a theme: ${list}`);
    return { colors: list.split(","), code: themeCode(seeds) };
  }),
};

// Lists of colours on one line each.
const text = JSON.stringify(fixture, null, 2).replace(
  /\[\n\s+("[^"\n]*",?\n\s+)*"[^"\n]*"\n\s+\]/g,
  (m) => `[${(m.match(/"[^"]*"/g) ?? []).join(", ")}]`,
);
writeFileSync(join(root, "../spec/fixtures/themes.json"), `${text}\n`);
console.log(`${fixture.presets.length} presets, ${fixture.codes.length} codes`);
