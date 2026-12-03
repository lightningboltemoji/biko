// Themes: six colours as text both ways, the contrast warnings, and the mixes
// in styles.css, which must still give the original dark palette.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import {
  contrast,
  DEFAULT_THEME,
  isDark,
  normalizeHex,
  PRESETS,
  parseTheme,
  SEEDS,
  type Seeds,
  themeCode,
  themeVars,
  themeWarnings,
} from "../src/ui/theme";

/** The original look, before themes, which the mixes in styles.css were fitted to. */
const CONSOLE = "#0F1012,#ECEDEE,#8B9099,#F5B544,#3DD68C,#FF7B72";
const CONSOLE_SEEDS: Seeds = {
  page: "#0F1012",
  ink: "#ECEDEE",
  muted: "#8B9099",
  accent: "#F5B544",
  ok: "#3DD68C",
  danger: "#FF7B72",
};

/** Six random colours, the same each run. */
function randomSeeds(seed: number): Seeds {
  let x = seed;
  const next = () => {
    x = (Math.imul(x, 1103515245) + 12345) >>> 0;
    return `#${(x >>> 8).toString(16).toUpperCase().padStart(6, "0")}`;
  };
  return { page: next(), ink: next(), muted: next(), accent: next(), ok: next(), danger: next() };
}

describe("theme codes", () => {
  it("are 25 letters and digits, and read back", () => {
    for (let i = 0; i < 200; i++) {
      const s = randomSeeds(i);
      const code = themeCode(s);
      expect(code).toMatch(/^[0-9A-Za-z]{25}$/);
      expect(parseTheme(code)).toEqual(s);
      expect(parseTheme(`  here: ${code}.\n`)).toEqual(s);
    }
    // The extremes fit.
    const black = parseTheme("000000 000000 000000 000000 000000 000000") as Seeds;
    const white = parseTheme("FFFFFF FFFFFF FFFFFF FFFFFF FFFFFF FFFFFF") as Seeds;
    expect(parseTheme(themeCode(black))).toEqual(black);
    expect(parseTheme(themeCode(white))).toEqual(white);
  });

  it("start with any letter, not always the same few", () => {
    const firsts = new Set(Array.from({ length: 400 }, (_, i) => themeCode(randomSeeds(i))[0]));
    expect(firsts.size).toBeGreaterThan(40);
  });

  it("refuse a code with a letter changed", () => {
    const code = themeCode(DEFAULT_THEME.seeds);
    let caught = 0;
    let tried = 0;
    for (let i = 0; i < code.length; i++) {
      for (const c of "0aZ") {
        if (code[i] === c) continue;
        tried += 1;
        if (parseTheme(code.slice(0, i) + c + code.slice(i + 1)) === null) caught += 1;
      }
    }
    // A check from 0 to 27 lets about 1 in 28 through.
    expect(caught / tried).toBeGreaterThan(0.9);
  });
});

describe("hex lists", () => {
  it("read as a theme", () => {
    expect(parseTheme(CONSOLE)).toEqual(CONSOLE_SEEDS);
  });

  it("take six colours from whatever is around them", () => {
    const want = parseTheme(CONSOLE);
    expect(parseTheme(CONSOLE.toLowerCase().replaceAll("#", ""))).toEqual(want);
    expect(parseTheme(CONSOLE.replaceAll(",", "\n"))).toEqual(want);
    expect(parseTheme(`theme: ${CONSOLE.replaceAll(",", ", ")} (mine)`)).toEqual(want);
    // A seventh is ignored.
    expect(parseTheme(`${CONSOLE},#123456`)).toEqual(want);
  });

  it("refuses fewer than six, and runs of hex that aren't colours", () => {
    expect(parseTheme("#0F1012,#ECEDEE,#8B9099,#F5B544,#3DD68C")).toBeNull();
    expect(parseTheme("0F10120ECEDEE")).toBeNull();
    expect(parseTheme("")).toBeNull();
  });

  it("normalizes one colour", () => {
    expect(normalizeHex("#abc")).toBe("#AABBCC");
    expect(normalizeHex(" f5b544 ")).toBe("#F5B544");
    expect(normalizeHex("#f5b54")).toBeNull();
    expect(normalizeHex("orange")).toBeNull();
  });
});

describe("contrast", () => {
  it("measures as WCAG does", () => {
    expect(contrast("#000000", "#FFFFFF")).toBeCloseTo(21, 5);
    expect(contrast("#777777", "#FFFFFF")).toBeCloseTo(4.48, 2);
  });

  it("passes every preset", () => {
    for (const p of PRESETS) expect(themeWarnings(p.seeds), p.name).toEqual([]);
  });

  it("warns about colours too close to the page", () => {
    const s = { ...CONSOLE_SEEDS, muted: "#3A3C41", accent: "#202020" };
    expect(themeWarnings(s).map((w) => w.seed)).toEqual(["muted", "accent"]);
  });

  it("tells light pages from dark", () => {
    const light = PRESETS.filter((p) => !isDark(p.seeds)).map((p) => p.id);
    expect(light).toEqual(["matsuyama", "nara", "arita"]);
    for (const p of PRESETS) {
      const vars = themeVars(p.seeds);
      expect(vars["--hi"], p.id).toBe(light.includes(p.id) ? "#000" : "#fff");
      expect(vars["color-scheme"], p.id).toBe(light.includes(p.id) ? "light" : "dark");
    }
  });
});

/** The palette before themes (decisions/biko.md §2.1). */
const ORIGINAL: Record<string, string> = {
  well: "#121315",
  wash: "#141517",
  pop: "#161719",
  raise: "#18191C",
  track: "#1A1B1E",
  press: "#1C1D20",
  menu: "#1E1F22",
  hover: "#1E2023",
  chrome: "#1F2023",
  sel: "#222428",
  rule: "#26282C",
  ctl: "#2A2C30",
  "menu-line": "#2E3034",
  "ctl-hover": "#3A3C41",
  sep: "#4A4D53",
  faint: "#7D828B",
  ink2: "#B4B7BD",
  body: "#C5C8CE",
  head: "#F2F3F4",
  "accent-hover": "#F7C160",
};

function rgb(hex: string): number[] {
  const n = Number.parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function hex(c: number[]): string {
  return `#${c
    .map((x) => Math.round(x).toString(16).padStart(2, "0"))
    .join("")
    .toUpperCase()}`;
}

const css = readFileSync(join(process.cwd(), "src/styles.css"), "utf8");

/** Every token styles.css mixes for these colours, worked out as the browser does. */
function mixed(s: Seeds): Record<string, number[]> {
  const vars: Record<string, number[]> = {};
  for (const [k, v] of Object.entries(themeVars(s))) {
    const h = normalizeHex(v);
    if (h) vars[k.slice(2)] = rgb(h);
  }
  const mix =
    /--([\w-]+): color-mix\(in srgb, var\(--([\w-]+)\)(?: (\d+(?:\.\d+)?)%)?, var\(--([\w-]+)\)(?: (\d+(?:\.\d+)?)%)?\);/g;
  const out: Record<string, number[]> = {};
  for (const m of css.matchAll(mix)) {
    const [, name, a, pa, b, pb] = m as unknown as string[];
    const wb = pb ? Number(pb) / 100 : pa ? 1 - Number(pa) / 100 : 0.5;
    const ca = vars[a as string];
    const cb = vars[b as string];
    if (!ca || !cb || !name) continue;
    vars[name] = ca.map((x, i) => x * (1 - wb) + (cb[i] as number) * wb);
    out[name] = vars[name];
  }
  return out;
}

describe("styles.css", () => {
  it("paints the first frame in the default theme", () => {
    const root = css.slice(css.indexOf(":root {"));
    for (const k of SEEDS) {
      const m = root.match(new RegExp(`--${k}: (#[0-9a-f]{6});`, "i"));
      expect(m?.[1]?.toUpperCase(), k).toBe(DEFAULT_THEME.seeds[k]);
    }
  });

  it("mixes the original palette from Console's six colours", () => {
    const got = mixed(CONSOLE_SEEDS);
    for (const [name, want] of Object.entries(ORIGINAL)) {
      const c = got[name];
      expect(c, name).toBeDefined();
      rgb(want).forEach((w, i) => {
        expect(Math.abs(Math.round(c?.[i] as number) - w), `${name} ${want}`).toBeLessThanOrEqual(
          2,
        );
      });
    }
  });
});

/** spec/fixtures/themes.json: what the Mac app checks its themes against. */
interface Fixture {
  presets: {
    id: string;
    name: string;
    colors: string[];
    code: string;
    dark: boolean;
    tokens: Record<string, string>;
    people: string[];
  }[];
  codes: { colors: string[]; code: string }[];
}

describe("spec/fixtures/themes.json", () => {
  const fixture: Fixture = JSON.parse(
    readFileSync(join(process.cwd(), "../spec/fixtures/themes.json"), "utf8"),
  );

  it("lists the presets as they are, with their codes", () => {
    expect(fixture.presets.map((p) => [p.id, p.name])).toEqual(PRESETS.map((p) => [p.id, p.name]));
    for (const [i, p] of PRESETS.entries()) {
      const f = fixture.presets[i];
      expect(f?.colors, p.id).toEqual(SEEDS.map((k) => p.seeds[k]));
      expect(f?.code, p.id).toBe(themeCode(p.seeds));
      expect(f?.dark, p.id).toBe(isDark(p.seeds));
    }
  });

  it("has the tokens and people styles.css and theme.ts give each preset", () => {
    for (const [i, p] of PRESETS.entries()) {
      const f = fixture.presets[i];
      const got = Object.fromEntries(Object.entries(mixed(p.seeds)).map(([k, c]) => [k, hex(c)]));
      expect(f?.tokens, p.id).toEqual(got);
      const vars = themeVars(p.seeds);
      expect(f?.people, p.id).toEqual(Array.from({ length: 7 }, (_, j) => vars[`--person-${j}`]));
    }
  });

  it("has codes that read back to their colours", () => {
    for (const v of fixture.codes) {
      const s = parseTheme(v.colors.join(",")) as Seeds;
      expect(themeCode(s)).toBe(v.code);
      expect(parseTheme(v.code)).toEqual(s);
    }
  });
});
